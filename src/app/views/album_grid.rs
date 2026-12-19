//! The Album view: every album's cover in a grid, its title and artist
//! under it, like Windows Media Player's.
//!
//! ```text
//!   ▀▀▀▀▀▀▀▀▀▀▀▀   ▀▀▀▀▀▀▀▀▀▀▀▀   ▀▀▀▀▀▀▀▀▀▀▀▀
//!   ▀▀▀▀▀▀▀▀▀▀▀▀   ▀▀▀▀▀▀▀▀▀▀▀▀   ▀▀▀▀▀▀▀▀▀▀▀▀
//!   Discovery      Homework       Ninja Tuna
//!   Daft Punk      Daft Punk      Mr. Scruff
//! ```
//!
//! The cursor is the browser's album pane's (`browser.sel[1]`, 1 the first
//! album), so `browser.tracks` are the selected album's: adding, playing
//! next and tags work on all of it. Enter opens the album
//! (`browser.album_open`): its block alone, drawn by `album_view`.
use crate::app::*;
use crate::ui::widgets::*;
use crate::util::*;

use crate::app::views::album_view::{album_quality, draw_album_cover, plays_span, short_path};
use crate::ui::glyphs::Glyphs;
use ratatui::{
    Frame,
    crossterm::event::KeyCode,
    layout::Rect,
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::Paragraph,
};

/// The covers' sizes, in cells (twice as tall as wide, so these look
/// square): the big one where two rows of them fit, and the small one.
const BIG: (u16, u16) = (16, 8);
const SMALL: (u16, u16) = (12, 6);
/// The view's width from which covers may be big.
const BIG_MIN_WIDTH: u16 = 80;
/// Under the cover: the title, the artist and an empty row.
const TEXT_ROWS: u16 = 3;
/// Columns a tile takes besides its cover, at least.
const GAP: u16 = 3;

/// The grid as last drawn: moving by rows and pages depends on it.
#[derive(Default)]
pub struct AlbumGrid {
    cols: usize,
    /// Rows of albums that show whole.
    rows: usize,
    /// The row of albums at the top.
    offset: usize,
}

impl AlbumGrid {
    /// Where the cursor goes from album `at` of `len`, `delta` as in
    /// `App::scroll`: a line (or a wheel step) is a row of albums, more is
    /// a page, and past any list's length the first or last album.
    fn moved(&self, at: usize, len: usize, delta: isize) -> usize {
        let (cols, last) = (self.cols.max(1), len.saturating_sub(1));
        let n = delta.unsigned_abs();
        if n > isize::MAX as usize / 4 {
            return if delta < 0 { 0 } else { last };
        }
        let rows = if n <= WHEEL_ROWS as usize { 1 } else { self.rows.max(1) };
        let row = (at / cols).saturating_add_signed(rows as isize * delta.signum()).min(last / cols);
        // The last row may be shorter.
        (row * cols + at % cols).min(last)
    }
}

impl App {
    /// j/k, pages and ends, in the grid.
    pub(crate) fn scroll_albums(&mut self, delta: isize) {
        let at = self.browser.sel[1].saturating_sub(1);
        let to = self.album_grid.moved(at, self.browser.albums.len(), delta);
        self.browser.select(&self.lib, 1, to + 1);
    }

    /// The grid's own keys: left and right. Returns whether it took the key.
    pub(crate) fn on_album_grid_key(&mut self, code: KeyCode) -> bool {
        let delta = match code {
            KeyCode::Char('h') | KeyCode::Left => -1,
            KeyCode::Char('l') | KeyCode::Right => 1,
            _ => return false,
        };
        self.browser.move_selection(&self.lib, 1, delta);
        true
    }

    /// Enter on an album: its tracks.
    pub(crate) fn open_album(&mut self) {
        if self.browser.albums.is_empty() {
            return;
        }
        self.browser.album_open = true;
        self.browser.sel[2] = 0;
        self.album_offset = 0;
        self.last_lib_pane = 2;
        self.focus = Focus::Library(2);
    }

    /// Back to the grid, where it was.
    pub(crate) fn close_album(&mut self) {
        self.browser.album_open = false;
        self.last_lib_pane = 1;
        self.focus = Focus::Library(1);
    }

    /// A tap on album `i`: select it; on the selected one, open it.
    pub(crate) fn tap_album(&mut self, i: usize) {
        self.focus = Focus::Library(1);
        if i >= self.browser.albums.len() {
            return;
        }
        if self.browser.sel[1] == i + 1 {
            self.open_album();
        } else {
            self.browser.select(&self.lib, 1, i + 1);
        }
    }

    pub(crate) fn draw_album_grid(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = self.focus == Focus::Library(1);
        let icon = self.g().t_album;
        let len = self.browser.albums.len();
        let body = titled_pane(
            t,
            frame,
            area,
            self.body,
            focused,
            panel(t, "", focused),
            &Glyphs::title(icon, t!("Albums")),
            &t!("{n} albums", n = len),
        );
        self.hits.push((area, Hit::Panel(Focus::Library(1))));
        if len == 0 {
            return centered_message(t, frame, body, self.no_tracks_message());
        }
        if body.width <= SMALL.0 || body.height == 0 {
            return;
        }

        let big = body.width >= BIG_MIN_WIDTH && body.height + 1 >= 2 * (BIG.1 + TEXT_ROWS);
        let (cover_w, cover_h) = if big { BIG } else { SMALL };
        let cols = (body.width / (cover_w + GAP)).max(1);
        let (tile_w, tile_h) = (body.width / cols, cover_h + TEXT_ROWS);
        let cols = cols as usize;
        // The last row needs no empty one under it.
        let rows = ((body.height + 1) / tile_h).max(1) as usize;
        let sel = self.browser.sel[1].saturating_sub(1).min(len - 1);
        let grid = &mut self.album_grid;
        grid.cols = cols;
        grid.rows = rows;
        let row = sel / cols;
        grid.offset = grid.offset.clamp((row + 1).saturating_sub(rows), row).min(len.div_ceil(cols).saturating_sub(rows));
        let first = grid.offset * cols;
        // A row cut by the bottom shows too, as far as it goes.
        let shown = first..(first + (body.height.div_ceil(tile_h) as usize) * cols).min(len);

        // The album of the track playing.
        let playing = self
            .loaded
            .as_ref()
            .and_then(|p| self.lib.items.iter().find(|it| &it.track.path == p))
            .map(|it| (it.album_artist.clone(), it.album.clone()));
        let graphics = self.graphics.as_ref().filter(|g| g.fits(len) && !self.dialog_open());
        let scroll = self.scroll_for("album_grid", Some(sel), focused);
        let mut moving = false;
        let mut shown_albums = std::collections::HashSet::new();
        for n in shown {
            let al = &self.browser.albums[n];
            let at = n - first;
            let tile = Rect {
                x: body.x + (at % cols) as u16 * tile_w,
                y: body.y + (at / cols) as u16 * tile_h,
                width: tile_w,
                height: tile_h - 1,
            }
            .intersection(body);
            let key = (al.album_artist.clone(), al.name.clone());
            let mut title = Style::new().fg(t.fg).bold();
            let mut artist = Style::new().fg(t.dim);
            if playing.as_ref() == Some(&key) {
                title = title.fg(t.playing);
            }
            if n == sel {
                let style = selection(t, focused);
                frame.buffer_mut().set_style(tile, style);
                title = title.patch(style);
                artist = artist.patch(style);
            }
            let place = Rect { x: tile.x + 1, width: cover_w, height: cover_h.min(tile.height), ..tile };
            let cover = self.album_art.get(&key, &self.lib.items[al.first].track.path);
            draw_album_cover(t, frame, place, cover_h, 0, cover, graphics, icon);
            let room = tile.width.saturating_sub(2);
            let sc = scroll.filter(|_| n == sel);
            for (r, text, style) in [(0, &al.name, title), (1, &al.album_artist, artist)] {
                let line = Rect { x: tile.x + 1, y: tile.y + cover_h + r, width: room, height: 1 };
                if line.y < tile.bottom() {
                    let (text, m) = fit(text, room as usize, sc);
                    moving |= m;
                    frame.render_widget(Paragraph::new(Span::styled(text, style)), line);
                }
            }
            shown_albums.insert(key);
            self.hits.push((tile, Hit::Album(n)));
        }
        self.album_art.keep_only(&shown_albums);
        self.animating |= moving;
    }

    /// The panel under the grid: the selected album's title and artist in
    /// full, what its block's details say, and its folder.
    pub(crate) fn draw_album_detail(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let inner = draw_panel(t, frame, area, self.body, false, panel(t, "", false));
        let items = || self.browser.tracks.iter().map(|&i| &self.lib.items[i]);
        let Some(first) = items().next() else { return };
        let title = Line::from(vec![
            Span::from(first.album.to_string()).fg(t.fg).bold(),
            Span::from(format!("  ·  {}", first.album_artist)).fg(t.dim),
        ]);
        let ms: u64 = items().map(|it| it.track.duration_ms as u64).sum();
        let discs: std::collections::HashSet<u32> = items().map(|it| it.track.disc.unwrap_or(1)).collect();
        let facts: Vec<String> = [
            first.track.year.map(|y| y.to_string()),
            first.track.genre.clone().filter(|g| !g.is_empty()),
            Some(t!("{n} tracks · {time}", n = items().count(), time = mmss(ms as f64 / 1000.0))),
            (discs.len() > 1).then(|| t!("{n} discs", n = discs.len())),
            Some(album_quality(items().map(|it| &it.track))),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut facts = vec![Span::from(format!("{}  ·  ", facts.join("  ·  "))).fg(t.dim)];
        facts.push(plays_span(t, items().map(|it| &it.track)));
        let folder = first.track.path.parent().unwrap_or(&first.track.path);
        let folder = short_path(folder, inner.width as usize);
        let lines = vec![title, Line::from(facts), Line::from(folder.fg(t.dim))];
        frame.render_widget(Paragraph::new(lines), inner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_by_rows_pages_and_ends() {
        // 14 albums, 4 a row: the last row has two.
        let g = AlbumGrid { cols: 4, rows: 2, offset: 0 };
        assert_eq!(g.moved(1, 14, 1), 5);
        assert_eq!(g.moved(5, 14, -1), 1);
        assert_eq!(g.moved(1, 14, -1), 1);
        assert_eq!(g.moved(11, 14, 1), 13, "a shorter last row: its last album");
        assert_eq!(g.moved(12, 14, 1), 12);
        assert_eq!(g.moved(2, 14, WHEEL_ROWS), 6);
        assert_eq!(g.moved(0, 14, 20), 8);
        assert_eq!(g.moved(13, 14, isize::MIN / 2), 0);
        assert_eq!(g.moved(0, 14, isize::MAX / 2), 13);
        assert_eq!(g.moved(0, 0, 1), 0);
        // Not drawn yet.
        assert_eq!(AlbumGrid::default().moved(0, 3, 1), 1);
    }
}
