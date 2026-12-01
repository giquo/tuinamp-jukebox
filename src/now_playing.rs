//! Now Playing (revamp-ui): the sidebar's top entry. The big Player (art,
//! visualizer, waveform, the controls) and "Up next": what's playing, the
//! album started with Enter, the playlist or a YouTube list, with the
//! current track marked.
//!
//! Everywhere else, the Player shrinks to a transport bar at the bottom
//! (`draw_player_compact`); here it's whole, so the bar isn't drawn.
//!
//! ```text
//!   tall                              short and wide
//!   ┌ Player ─────────┐               ┌ Player ─────────┐┌ Up next ┐
//!   │ art  visualizer │               │ art  visualizer ││ 1 …     │
//!   └─────────────────┘               │ waveform        ││▶2 …     │
//!   ┌ Up next ────────┐               └─────────────────┘└─────────┘
//!   │▶2 …             │
//! ```

use super::*;

/// From this width Up next goes right of the Player rather than under it.
const SIDE_BY_SIDE_MIN_WIDTH: u16 = 120;
/// Rows Up next needs under the Player to be worth showing.
const UP_NEXT_MIN_ROWS: u16 = 6;
/// The tallest the Player gets over Up next.
const PLAYER_MAX_ROWS: u16 = 26;

impl App {
    /// The transport bar's height: the track, the seek bar and the
    /// controls, plus the borders if the theme has them.
    /// Two rows of seek bar, so the waveform shows.
    pub fn bar_height(&self) -> u16 {
        if self.t().base.is_none() { 6 } else { 4 }
    }

    /// `g n`, or a tap on the transport bar's track: Now Playing; from
    /// there, back.
    pub fn go_now_playing(&mut self) {
        if self.side.now_playing {
            return self.leave_now_playing();
        }
        self.side_show(&sidebar::Node::NowPlaying, true);
        self.side.sel = 0;
        self.focus = self.content_focus();
    }

    /// `1`: Now Playing (staying there if already in it).
    pub fn go_now_playing_view(&mut self) {
        if !self.side.now_playing {
            self.go_now_playing();
        }
    }

    /// The number keys and `g` + letter: the sidebar's `node`, focus in it,
    /// its row selected (its branch opened).
    pub fn go_view(&mut self, node: sidebar::Node) {
        self.side_show(&node, true);
        self.side_select(&node);
        self.focus = self.content_focus();
    }

    /// Esc in Now Playing (or `g n` again): back to the view before it.
    pub fn leave_now_playing(&mut self) {
        let back = self
            .side
            .before_np
            .take()
            .unwrap_or(sidebar::Node::Lib(sidebar::LibEntry::of(&self.browser)));
        self.side_show(&back, false);
        self.focus = self.content_focus();
    }

    pub fn draw_now_playing(&mut self, frame: &mut Frame, area: Rect) {
        // The Player is on top already: Up next the whole view.
        if self.player_top {
            return self.draw_up_next(frame, area);
        }
        // Up next under the Player, which takes up to about half the
        // height (a taller one only blows the cover up).
        if area.height >= PLAYER_HEIGHT + 2 * UP_NEXT_MIN_ROWS {
            let player_h = (area.height * 45 / 100).clamp(PLAYER_HEIGHT, PLAYER_MAX_ROWS);
            let [player, next] =
                Layout::vertical([Constraint::Length(player_h), Constraint::Fill(1)]).areas(area);
            self.draw_player(frame, player);
            return self.draw_up_next(frame, next);
        }
        // Short but wide: side by side.
        if area.width >= SIDE_BY_SIDE_MIN_WIDTH {
            let [player, next] =
                Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(area);
            self.draw_player(frame, player);
            return self.draw_up_next(frame, next);
        }
        self.draw_player(frame, area);
    }

    /// Where what's playing comes from, for Up next's title: while a
    /// track marked "play next" plays, where playback goes back to.
    fn playing_from(&self) -> String {
        if let Some(st) = &self.radio_resume {
            return t!("Radio · {name}", name = st.name);
        }
        let from = match (&self.play_from, &self.resume_from) {
            (PlayFrom::Queue, Some(f)) => f,
            (f, _) => f,
        };
        match from {
            PlayFrom::Playlist => match &self.playlist_name {
                Some(name) => t!("Playlist · {name}", name = name),
                None => t!("Playlist").to_string(),
            },
            PlayFrom::Library(_) => t!("Library").to_string(),
            PlayFrom::Queue => t!("Play next").to_string(),
        }
    }

    /// What plays, in order: what played already, the current track, the
    /// ones marked to play next (`e`), then the rest. With each, its
    /// number in its list (none for the marked ones) and what it is.
    fn up_next(&self) -> (Vec<UpNext<'_>>, Option<usize>) {
        let mut items = Vec::new();
        // The list playback goes on with, and where in it it is.
        let (main, marked_first) = match (&self.play_from, &self.resume_from) {
            (PlayFrom::Queue, Some(PlayFrom::Library(q))) => (q, true),
            (PlayFrom::Queue, _) => (&self.playlist, true),
            _ => (self.queue(), false),
        };
        let cur = main.current;
        let split = cur.map_or(0, |c| c + 1).min(main.len());
        for (i, e) in main.entries[..split].iter().enumerate() {
            let kind = if !marked_first && Some(i) == cur { Kind::Current } else { Kind::Played };
            items.push((e, Some(i), kind));
        }
        for (i, e) in self.play_queue.entries.iter().enumerate() {
            let kind = if marked_first && i == 0 { Kind::Current } else { Kind::Next };
            items.push((e, None, kind));
        }
        for (i, e) in main.entries[split..].iter().enumerate() {
            items.push((e, Some(split + i), Kind::Later));
        }
        let at = items.iter().position(|(_, _, k)| *k == Kind::Current);
        (items, at)
    }

    fn draw_up_next(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let (len, current) = {
            let (items, at) = self.up_next();
            (items.len(), at)
        };
        let right = current.map_or(String::new(), |c| position(c + 1, len));
        let mut title = format!("{} · {}", t!("Up next"), self.playing_from());
        // Narrow, with the Player on top: this is the view's title row.
        if self.side.narrow && self.player_top {
            title = format!("☰ {title}");
        }
        let body = titled_pane(t, frame, area, self.body, false, panel(t, "", false), &title, &right);
        if self.radio_resume.is_some() || len == 0 {
            let msg = if self.radio_resume.is_some() {
                t!("Live radio: nothing comes next")
            } else {
                t!("Nothing playing: Enter on an album or a track starts it")
            };
            return centered_message(t, frame, body, msg);
        }
        // Keep the current track in view, a couple of rows from the top so
        // the one before shows too.
        let h = body.height as usize;
        if let Some(c) = current
            && (c < self.np_offset || c >= self.np_offset + h)
        {
            self.np_offset = c.saturating_sub(2);
        }
        let shown = visible_rows(&mut self.np_offset, None, len, h);
        let marked = if self.g().t_queue.is_empty() { "»" } else { self.g().t_queue };
        let (items, _) = self.up_next();
        let rows = items[shown.clone()].iter().zip(shown.clone()).map(|(&(e, n, kind), i)| {
            let (mark, number) = match kind {
                Kind::Current => ("▶", n.map(|n| format!("{:>3}", n + 1)).unwrap_or_default()),
                Kind::Next => (marked, String::new()),
                _ => ("", n.map(|n| format!("{:>3}", n + 1)).unwrap_or_default()),
            };
            let row = Row::new(vec![
                Cell::from(mark),
                Cell::from(number),
                Cell::from(e.title.clone()),
                Cell::from(e.artist.clone()),
                Cell::from(mmss(e.secs())),
            ]);
            match kind {
                Kind::Current => row.fg(t.playing).bold(),
                Kind::Played => row.fg(t.dim),
                Kind::Next => row.fg(t.accent),
                Kind::Later => row.style(stripe(t, i)),
            }
        });
        let table = Table::new(
            rows,
            [
                Constraint::Length(1),
                Constraint::Length(3),
                Constraint::Fill(3),
                Constraint::Fill(2),
                Constraint::Length(6),
            ],
        )
        .column_spacing(1);
        frame.render_widget(table, body);
    }
}

/// A track of Up next: it, its number in its list, and where it is.
type UpNext<'a> = (&'a Entry, Option<usize>, Kind);

/// Where a track is in what plays; see `App::up_next`.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Played,
    Current,
    /// Marked to play next (`e`).
    Next,
    Later,
}
