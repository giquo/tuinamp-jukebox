//! Correcting a song's lyrics (`Space L`): look on LRCLIB with other
//! words, or bring them from the clipboard or a file, see how they start
//! and keep the right ones. What's kept wins over every other source.

use std::sync::mpsc::{Receiver, TryRecvError};

use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::{Constraint, Flex, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::Clear,
};

use crate::app::Hit;
use crate::lyrics::{Found, Lyrics, Song, parse};
use crate::ui::theme::Theme;
use crate::ui::widgets::*;
use crate::util::{fit, mmss};

/// Where the keys go.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Artist,
    Title,
    List,
    /// Typing a file's path.
    File,
}

pub(crate) struct LyricsDialog {
    pub(crate) song: Song,
    artist: Field,
    title: Field,
    file: Field,
    place: Place,
    found: Vec<Found>,
    selected: usize,
    /// The first line of the lyrics shown.
    top: usize,
    pub(crate) job: Option<Receiver<Result<Vec<Found>, ()>>>,
    pub(crate) error: Option<String>,
}

/// What a key asks of the app.
#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Nothing,
    Close,
    /// Paste the clipboard.
    Paste,
    /// Keep these lyrics.
    Keep(String),
    /// The song has none.
    NoLyrics,
    /// Forget what was picked.
    Automatic,
}

impl LyricsDialog {
    /// Opens with the song's own names already being looked for.
    pub(crate) fn new(song: Song) -> Self {
        let (artist, title) = crate::lyrics::search_names(&song);
        let mut d = Self {
            song,
            artist: Field::new(&artist),
            title: Field::new(&title),
            file: Field::default(),
            place: Place::Title,
            found: Vec::new(),
            selected: 0,
            top: 0,
            job: None,
            error: None,
        };
        d.search();
        d
    }

    fn search(&mut self) {
        let (artist, title) = (self.artist.text.trim(), self.title.text.trim());
        if artist.is_empty() && title.is_empty() {
            return;
        }
        self.job = Some(crate::lyrics::search(artist.into(), title.into(), self.song.secs));
        self.found.clear();
        self.go_to(0);
        self.place = Place::List;
    }

    /// Pick up a finished search. Returns whether one has just finished.
    pub(crate) fn poll(&mut self) -> bool {
        let Some(rx) = &self.job else { return false };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            // Lyrics brought meanwhile stay first.
            Ok(Ok(found)) => self.found.extend(found),
            Ok(Err(())) | Err(TryRecvError::Disconnected) => self.error = Some(t!("Couldn't reach lrclib.net").into()),
        }
        self.job = None;
        true
    }

    /// Lyrics pasted or from a file: first in the list, to look at before
    /// keeping them.
    fn bring(&mut self, from: String, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if parse(&text) == Lyrics::NotFound {
            self.error = Some(t!("There's no text in it").into());
            return;
        }
        self.error = None;
        let song = &self.song;
        let one = Found { title: from, artist: String::new(), album: String::new(), secs: song.secs, text };
        self.found.insert(0, one);
        self.go_to(0);
        self.place = Place::List;
    }

    /// A paste: into the field being typed in, else it's the lyrics.
    pub(crate) fn on_paste(&mut self, text: &str) {
        match self.field() {
            Some(f) => f.insert(text.trim()),
            None => self.bring(t!("Pasted text").into(), text),
        }
    }

    fn field(&mut self) -> Option<&mut Field> {
        match self.place {
            Place::Artist => Some(&mut self.artist),
            Place::Title => Some(&mut self.title),
            Place::File => Some(&mut self.file),
            Place::List => None,
        }
    }

    /// Select a result, its lyrics from the start.
    pub(crate) fn go_to(&mut self, i: usize) {
        self.selected = i.min(self.found.len().saturating_sub(1));
        self.top = 0;
    }

    pub(crate) fn step(&mut self, delta: isize) {
        self.go_to(self.selected.saturating_add_signed(delta));
    }

    /// A tap on a result.
    pub(crate) fn on_tap(&mut self, i: usize) {
        self.place = Place::List;
        self.go_to(i);
    }

    pub(crate) fn on_key(&mut self, key: KeyEvent) -> Outcome {
        self.error = None;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == KeyCode::Char('v') {
            return Outcome::Paste;
        }
        match (self.place, key.code) {
            (Place::File, KeyCode::Esc) => self.place = Place::List,
            (Place::File, KeyCode::Enter) => self.read_file(),
            (_, KeyCode::Esc) => return Outcome::Close,
            (Place::File, KeyCode::Tab | KeyCode::BackTab) => {}
            (place, KeyCode::Tab) => {
                self.place = match place {
                    Place::Artist => Place::Title,
                    Place::Title => Place::List,
                    _ => Place::Artist,
                }
            }
            (place, KeyCode::BackTab) => {
                self.place = match place {
                    Place::Artist => Place::List,
                    Place::Title => Place::Artist,
                    _ => Place::Title,
                }
            }
            (Place::Artist | Place::Title, KeyCode::Enter) => self.search(),
            (Place::List, code) => return self.on_list_key(code, ctrl),
            _ => {
                if let Some(f) = self.field() {
                    f.edit(key);
                }
            }
        }
        Outcome::Nothing
    }

    fn on_list_key(&mut self, code: KeyCode, ctrl: bool) -> Outcome {
        match code {
            KeyCode::Char('d') if ctrl => self.top += 5,
            KeyCode::Char('u') if ctrl => self.top = self.top.saturating_sub(5),
            _ if ctrl => {}
            KeyCode::Char('j') | KeyCode::Down => self.step(1),
            KeyCode::Char('k') | KeyCode::Up => self.step(-1),
            KeyCode::PageDown => self.top += 5,
            KeyCode::PageUp => self.top = self.top.saturating_sub(5),
            KeyCode::Char('/') => self.place = Place::Title,
            KeyCode::Char('p') => return Outcome::Paste,
            KeyCode::Char('f') => self.place = Place::File,
            KeyCode::Char('n') => return Outcome::NoLyrics,
            KeyCode::Char('a') => return Outcome::Automatic,
            KeyCode::Char('q') => return Outcome::Close,
            KeyCode::Enter => {
                if let Some(f) = self.found.get(self.selected) {
                    return Outcome::Keep(f.text.clone());
                }
            }
            _ => {}
        }
        Outcome::Nothing
    }

    fn read_file(&mut self) {
        let path = crate::ui::settings_dialog::expand(&self.file.text);
        // A song by mistake would be read whole.
        let small = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() < 1 << 20);
        match small.then(|| crate::lyrics::read_text(&path)).flatten() {
            Some(text) => self.bring(crate::util::file_name(&path), &text),
            None => self.error = Some(t!("Can't read lyrics from that file").into()),
        }
    }
}

pub(crate) fn draw(t: &Theme, frame: &mut Frame, area: Rect, d: &mut LyricsDialog, hits: &mut Vec<(Rect, Hit)>) {
    let [row] = Layout::vertical([Constraint::Length(area.height.min(28))]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(area.width.min(104))]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    hits.push((dialog, Hit::Dialog));
    let block = dialog_box(t, t!(" Correct the lyrics "));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let [artist, title, _, middle, message, keys, more] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(2),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    let labels = [t!("Artist"), t!("Title"), t!("File")].map(|l| (l, Span::raw(l).width()));
    let label_w = labels.iter().map(|l| l.1).max().unwrap_or(0) + 2;
    let field_w = (inner.width as usize).saturating_sub(label_w + 4);
    frame.render_widget(field_line(t, labels[0].0, label_w, &d.artist, d.place == Place::Artist, field_w), artist);
    frame.render_widget(field_line(t, labels[1].0, label_w, &d.title, d.place == Place::Title, field_w), title);

    // The results, and the chosen one's lyrics beside them, or under.
    let [list, words] = if inner.width >= 76 {
        Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).spacing(2).areas(middle)
    } else {
        Layout::vertical([Constraint::Percentage(45), Constraint::Percentage(55)]).spacing(1).areas(middle)
    };
    draw_list(t, frame, list, d, hits);
    draw_words(t, frame, words, d);

    if d.place == Place::File {
        frame.render_widget(field_line(t, labels[2].0, label_w, &d.file, true, field_w), message);
    }
    if let Some(e) = &d.error {
        let at = if d.place == Place::File { keys } else { message };
        frame.render_widget(Line::from(format!("  {e}").fg(crate::radio::art::REC_RED)), at);
        if d.place == Place::File {
            return;
        }
    }
    let (one, two) = match d.place {
        Place::File => (t!("Enter read it · Esc back"), ""),
        Place::Artist | Place::Title => (t!("Enter search · Tab next · Esc close"), ""),
        Place::List => (
            t!("Enter use these · / search · p paste · f file"),
            t!("n none is right · a automatic · ^d ^u scroll · Esc close"),
        ),
    };
    frame.render_widget(Line::from(format!("  {one}").fg(t.dim)), keys);
    frame.render_widget(Line::from(format!("  {two}").fg(t.dim)), more);
}

fn draw_list(t: &Theme, frame: &mut Frame, area: Rect, d: &LyricsDialog, hits: &mut Vec<(Rect, Hit)>) {
    if d.found.is_empty() {
        let msg = if d.job.is_some() { t!("Looking for lyrics…") } else { t!("No lyrics found") };
        return centered_message(t, frame, area, msg);
    }
    // Two rows each: the title and length, then the artist and album.
    let fits = (area.height as usize / 2).max(1);
    let first = (d.selected + 1).saturating_sub(fits);
    let width = area.width as usize;
    for (k, (i, f)) in d.found.iter().enumerate().skip(first).take(fits).enumerate() {
        let rect = Rect { y: area.y + 2 * k as u16, height: 2, ..area }.intersection(area);
        let style = if i == d.selected { selection(t, d.place == Place::List) } else { Style::new().fg(t.fg) };
        let synced = matches!(parse(&f.text), Lyrics::Words { synced: true, .. });
        let mut right = if synced { format!("{}  ", t!("synced")) } else { String::new() };
        // Pasted ones have no length of their own.
        if !f.artist.is_empty() && f.secs > 0.0 {
            right.push_str(&mmss(f.secs));
        }
        let room = width.saturating_sub(Span::raw(&right).width() + 5);
        let name = fit(&f.title, room, None).0;
        let gap = " ".repeat(room.saturating_sub(Span::raw(&name).width()));
        let by = if f.album.is_empty() { f.artist.clone() } else { format!("{} · {}", f.artist, f.album) };
        let by = fit(&by, width.saturating_sub(4), None).0;
        frame.render_widget(ratatui::widgets::Block::new().style(style), rect);
        let lines = vec![Line::from(format!("  {name}{gap}  {right}")), Line::from(format!("  {by}")).dim()];
        frame.render_widget(ratatui::widgets::Paragraph::new(lines).style(style), rect);
        hits.push((rect, Hit::LyricsFound(i)));
    }
}

fn draw_words(t: &Theme, frame: &mut Frame, area: Rect, d: &mut LyricsDialog) {
    let Some(f) = d.found.get(d.selected) else { return };
    let lines = match parse(&f.text) {
        Lyrics::Words { lines, .. } => lines,
        Lyrics::Instrumental => return centered_message(t, frame, area, t!("Instrumental")),
        _ => return,
    };
    d.top = d.top.min(lines.len().saturating_sub(area.height as usize));
    for (k, l) in lines.iter().skip(d.top).take(area.height as usize).enumerate() {
        let row = Rect { y: area.y + k as u16, height: 1, ..area };
        frame.render_widget(Line::from(fit(&l.text, area.width as usize, None).0.fg(t.muted)), row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog() -> LyricsDialog {
        let song = Song {
            path: "/x/song.mp3".into(),
            // No names: nothing is looked for when it opens.
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            secs: 200.0,
        };
        LyricsDialog::new(song)
    }

    #[test]
    fn pasted_lyrics_are_seen_before_they_are_kept() {
        let mut d = dialog();
        // In a field, a paste is what to look for.
        d.on_paste("Agnus\nDei");
        assert_eq!(d.title.text, "AgnusDei");
        d.on_key(KeyCode::Tab.into());
        d.on_paste("one\r\ntwo\r\n");
        assert_eq!(d.found.len(), 1);
        assert_eq!(d.on_key(KeyCode::Enter.into()), Outcome::Keep("one\ntwo\n".into()));
        d.on_paste("  \n");
        assert!(d.error.is_some());
        assert_eq!(d.found.len(), 1);
    }

    #[test]
    fn letters_are_keys_only_in_the_list() {
        let mut d = dialog();
        assert_eq!(d.on_key(KeyCode::Char('n').into()), Outcome::Nothing);
        assert_eq!(d.title.text, "n");
        d.on_key(KeyCode::Tab.into());
        assert_eq!(d.on_key(KeyCode::Char('n').into()), Outcome::NoLyrics);
        d.on_key(KeyCode::Char('f').into());
        d.on_key(KeyCode::Esc.into());
        assert_eq!(d.on_key(KeyCode::Enter.into()), Outcome::Nothing);
        assert_eq!(d.on_key(KeyCode::Esc.into()), Outcome::Close);
    }
}
