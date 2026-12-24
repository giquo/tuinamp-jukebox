//! Lyrics in Now Playing, in Up next's place (`L`, or the toggle by EQ).
//! Synced ones follow the song, the line being sung lit and a third of
//! the way down; scrolling looks around, and a few seconds later it goes
//! back to following. Plain ones stay where they're scrolled to.

use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use ratatui::{
    Frame,
    crossterm::event::KeyEvent,
    layout::{Margin, Rect},
    style::Style,
    text::{Line, Span},
};

use crate::app::*;
use crate::lyrics::{Lyrics, Song};
use crate::ui::lyrics_dialog::{LyricsDialog, Outcome};
use crate::ui::widgets::*;

/// How long after scrolling synced lyrics follow the song again.
const FOLLOW_AGAIN: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct LyricsView {
    /// Shown in Now Playing.
    pub(crate) on: bool,
    /// What was found, and for which track.
    found: Option<(PathBuf, Lyrics)>,
    pub(crate) job: Option<(PathBuf, Receiver<Lyrics>)>,
    /// The first row shown, and when it was last scrolled by hand.
    top: usize,
    scrolled: Option<Instant>,
}

impl LyricsView {
    pub(crate) fn new(on: bool) -> Self {
        Self { on, ..Default::default() }
    }
}

impl App {
    /// `L`, or a tap on "Lyrics": show or hide them. Elsewhere than Now
    /// Playing, `L` goes there to show them.
    pub(crate) fn toggle_lyrics(&mut self) {
        if !self.side.now_playing {
            self.lyrics.on = true;
            return self.go_now_playing_view();
        }
        self.lyrics.on = !self.lyrics.on;
        self.lyrics.scrolled = None;
        // A server that couldn't be reached is asked again.
        if matches!(self.lyrics.found, Some((_, Lyrics::Offline))) {
            self.lyrics.found = None;
        }
    }

    /// While they're shown, have the current track's: pick up a finished
    /// search, or start one. Returns whether one has just finished.
    pub(crate) fn sync_lyrics(&mut self) -> bool {
        let mut came = false;
        if let Some((path, rx)) = &self.lyrics.job {
            match rx.try_recv() {
                Ok(lyrics) => {
                    self.lyrics.found = Some((path.clone(), lyrics));
                    self.lyrics.job = None;
                    came = true;
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => self.lyrics.job = None,
            }
        }
        if !self.lyrics.on || !self.side.now_playing || self.radio_resume.is_some() {
            return came;
        }
        let Some(e) = self.queue().current_entry() else { return came };
        if self.lyrics.found.as_ref().is_some_and(|(p, _)| *p == e.path) {
            return came;
        }
        let song = song_of(e);
        self.lyrics.top = 0;
        self.lyrics.scrolled = None;
        let cache = self.lyrics_dir();
        self.lyrics.job = Some((song.path.clone(), crate::lyrics::spawn(song, cache)));
        came
    }

    fn lyrics_dir(&self) -> PathBuf {
        self.session_dir().join("lyrics")
    }

    /// `Space L`: find the right lyrics for the song playing.
    pub(crate) fn open_lyrics_dialog(&mut self) {
        if self.radio_resume.is_some() {
            self.status = t!("No lyrics for live radio").into();
            return;
        }
        match self.queue().current_entry().map(song_of) {
            Some(song) => self.lyrics_dialog = Some(LyricsDialog::new(song)),
            None => self.status = t!("Nothing playing").into(),
        }
    }

    pub(crate) fn on_lyrics_dialog_key(&mut self, key: KeyEvent) {
        let dir = self.lyrics_dir();
        let Some(d) = &mut self.lyrics_dialog else { return };
        let (done, status) = match d.on_key(key) {
            Outcome::Nothing => return,
            Outcome::Close => return self.lyrics_dialog = None,
            Outcome::Paste => {
                match crate::system::clipboard::paste() {
                    Ok(text) => d.on_paste(&text),
                    Err(e) => d.error = Some(e),
                }
                return;
            }
            Outcome::Keep(text) => (crate::lyrics::pick(&d.song, &dir, Some(&text)), t!("Lyrics kept for this song")),
            Outcome::NoLyrics => (crate::lyrics::pick(&d.song, &dir, None), t!("No lyrics for this song from now on")),
            Outcome::Automatic => (crate::lyrics::unpick(&d.song, &dir), t!("Looking for its lyrics again")),
        };
        match done {
            Ok(()) => {
                self.status = status.into();
                self.lyrics_dialog = None;
                // Read again, now with what was picked.
                self.lyrics.found = None;
                self.lyrics.job = None;
            }
            Err(e) => d.error = Some(e.to_string()),
        }
    }

    /// j/k, the wheel and the like over the lyrics.
    pub(crate) fn scroll_lyrics(&mut self, delta: isize) {
        // Drawing keeps it in range.
        self.lyrics.top = self.lyrics.top.saturating_add_signed(delta);
        self.lyrics.scrolled = Some(Instant::now());
    }

    /// The lyrics in `area`, in Up next's place (see `draw_up_next` for
    /// `wide`).
    pub(crate) fn draw_lyrics(&mut self, frame: &mut Frame, area: Rect, wide: bool) {
        let t = self.t();
        let current = if self.radio_resume.is_some() { None } else { self.queue().current_entry() };
        let found = current.and_then(|e| {
            let (path, lyrics) = self.lyrics.found.as_ref()?;
            (*path == e.path).then_some(lyrics)
        });
        let message = match found {
            _ if self.radio_resume.is_some() => Some(t!("No lyrics for live radio")),
            _ if current.is_none() => Some(t!("Nothing playing")),
            None => Some(t!("Looking for lyrics…")),
            Some(Lyrics::NotFound) => Some(t!("No lyrics found")),
            Some(Lyrics::Instrumental) => Some(t!("Instrumental")),
            Some(Lyrics::Offline) => Some(t!("Couldn't reach lrclib.net")),
            Some(Lyrics::Words { .. }) => None,
        };
        let synced = matches!(found, Some(Lyrics::Words { synced: true, .. }));
        let mut title = t!("Lyrics").to_string();
        if self.side.narrow && self.player_top {
            title = format!("☰ {title}");
        }
        let right = if synced { t!("synced") } else { "" };
        let body = if wide {
            plain_title(t, frame, area.inner(Margin::new(1, 0)), &title, right)
        } else {
            titled_pane(t, frame, area, self.body, false, panel(t, "", false), &title, right)
        };
        self.hits.push((body, Hit::Lyrics));
        if let Some(msg) = message {
            return centered_message(t, frame, body, msg);
        }
        let Some(Lyrics::Words { lines, .. }) = found else { return };

        // The line being sung: the last one whose time has come.
        let sung = synced
            .then(|| lines.iter().rposition(|l| l.at.is_some_and(|at| at <= self.position + 0.2)))
            .flatten();
        let width = body.width.saturating_sub(2) as usize;
        let rows: Vec<(usize, String)> =
            lines.iter().enumerate().flat_map(|(i, l)| wrap(&l.text, width).into_iter().map(move |r| (i, r))).collect();
        let height = body.height as usize;
        let last_top = rows.len().saturating_sub(height);
        let following = synced && self.lyrics.scrolled.is_none_or(|at| at.elapsed() >= FOLLOW_AGAIN);
        if following {
            let at = sung.and_then(|s| rows.iter().position(|(i, _)| *i == s)).unwrap_or(0);
            self.lyrics.top = at.saturating_sub(height / 3);
        }
        self.lyrics.top = self.lyrics.top.min(last_top);
        // As in Up next: what's been sung is grey, and what's coming fades
        // toward the bottom, from the line being sung while following it.
        let shown = rows.len().saturating_sub(self.lyrics.top).min(height);
        let from = sung
            .filter(|_| following)
            .and_then(|s| rows.iter().skip(self.lyrics.top).take(shown).position(|(i, _)| *i == s));
        for (k, (i, text)) in rows.into_iter().skip(self.lyrics.top).take(shown).enumerate() {
            let style = if sung == Some(i) {
                Style::new().fg(t.playing).bold()
            } else if sung.is_some_and(|s| i < s) {
                Style::new().fg(t.dim)
            } else {
                // Theme colors that can't be mixed stay as they are.
                let fg = crate::ui::visualizer::fade(t.dim, t.fg, brightness(k, from, shown));
                Style::new().fg(fg.unwrap_or(t.fg))
            };
            let row = Rect { y: body.y + k as u16, height: 1, ..body };
            frame.render_widget(Line::from(Span::styled(text, style)).centered(), row);
        }
    }
}

fn song_of(e: &crate::playlist::Entry) -> Song {
    Song {
        path: e.path.clone(),
        title: e.title.clone(),
        artist: e.artist.clone(),
        album: e.album.clone(),
        secs: e.secs(),
    }
}

/// How bright row `k` of `shown` is, from 1 down to 0 at the last one:
/// from the `from` row, or with none, from the top.
fn brightness(k: usize, from: Option<usize>, shown: usize) -> f32 {
    let from = from.unwrap_or(0);
    1.0 - k.saturating_sub(from) as f32 / shown.saturating_sub(from + 1).max(1) as f32
}

/// `text` in rows of up to `width` columns, broken between words (a word
/// longer than that is cut). An empty line is one empty row.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let wide = |s: &str| Span::raw(s).width();
    let width = width.max(2);
    let mut rows = Vec::new();
    let mut row = String::new();
    for word in text.split_whitespace() {
        if !row.is_empty() && wide(&row) + 1 + wide(word) > width {
            rows.push(std::mem::take(&mut row));
        }
        if !row.is_empty() {
            row.push(' ');
        }
        for c in word.chars() {
            if wide(&row) + wide(c.encode_utf8(&mut [0; 4])) > width {
                rows.push(std::mem::take(&mut row));
            }
            row.push(c);
        }
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::{brightness, wrap};

    #[test]
    fn fades_toward_the_bottom() {
        assert_eq!(brightness(0, None, 5), 1.0);
        assert_eq!(brightness(4, None, 5), 0.0);
        assert_eq!(brightness(2, Some(2), 5), 1.0);
        assert_eq!(brightness(4, Some(2), 5), 0.0);
    }

    #[test]
    fn wraps_between_words() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(wrap("", 10), [""]);
    }
}
