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
    pub fn bar_height(&self) -> u16 {
        if self.t().base.is_none() { 5 } else { 3 }
    }

    pub fn draw_now_playing(&mut self, frame: &mut Frame, area: Rect) {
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

    /// Where what's playing comes from, for Up next's title.
    fn playing_from(&self) -> String {
        if let Some(st) = &self.radio_resume {
            return t!("Radio · {name}", name = st.name);
        }
        match &self.play_from {
            PlayFrom::Playlist => match &self.playlist_name {
                Some(name) => t!("Playlist · {name}", name = name),
                None => t!("Playlist").to_string(),
            },
            PlayFrom::Library(_) => t!("Library").to_string(),
            PlayFrom::Queue => t!("Queue").to_string(),
        }
    }

    fn draw_up_next(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let q = self.queue();
        let current = q.current;
        let len = q.len();
        let right = current.map_or(String::new(), |c| position(c + 1, len));
        let title = format!("{} · {}", t!("Up next"), self.playing_from());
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
        if let Some(c) = current {
            let want = c.saturating_sub(2);
            if c < self.np_offset || c >= self.np_offset + h {
                self.np_offset = want;
            }
        }
        let shown = visible_rows(&mut self.np_offset, None, len, h);
        let q = self.queue();
        let rows = q.entries[shown.clone()].iter().zip(shown.clone()).map(|(e, i)| {
            let mark = if Some(i) == current { "▶" } else { "" };
            let row = Row::new(vec![
                Cell::from(mark),
                Cell::from(format!("{:>3}", i + 1)),
                Cell::from(e.title.clone()),
                Cell::from(e.artist.clone()),
                Cell::from(mmss(e.secs())),
            ]);
            match current {
                Some(c) if i == c => row.fg(t.playing).bold(),
                // Already played: dimmer.
                Some(c) if i < c => row.fg(t.dim),
                _ => row.style(stripe(t, i)),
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
