//! Albums with their tracks (Library, an artist's albums, an album opened
//! from the covers; see `album_grid`), like Windows Media Player's: every album
//! as a block, its details on the left and its tracks on the right, one
//! album under the other.
//!
//! ```text
//!   Discovery                │  1  One More Time            5:20
//!   Daft Punk                │  2  Aerodynamic              3:27
//!   2001 · Electronic        │  3  Digital Love             4:58
//!   14 tracks · 61:00        │  …
//!   ─────────────────────────┼──────────────────────────────────
//!   Homework                 │  1  Daftendirekt             2:45
//! ```
//!
//! Narrow (a phone), the details go over the tracks, in two rows:
//!
//! ```text
//!   Discovery
//!   Daft Punk · 2001 · 14 tracks · 61:00
//!     1  One More Time            5:20
//! ```
//!
//! The cursor is the Tracks pane's (`browser.sel[2]` over
//! `browser.tracks`), so playing, queueing, tags and VISUAL work as they
//! do there. `Browser::sort_tracks` keeps the tracks grouped by album.
use std::rc::Rc;

use crate::app::*;
use crate::ui::widgets::*;
use crate::util::*;

use crate::ui::art::Cover;
use crate::ui::theme::Theme;
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent},
    layout::{Constraint, Layout, Margin, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::Paragraph,
};

/// Rows an album's details take; a shorter album still takes them.
const INFO_ROWS: usize = 6;
/// The cover: 12 × 6 cells look square (cells are twice as tall as
/// wide). An album is at least this tall when covers show.
const ART_COLS: u16 = 12;
const ART_ROWS: usize = 6;
/// The view's width from which covers show.
const ART_MIN_WIDTH: u16 = 70;
/// Below this width the details go over the tracks.
const STACK_BELOW: u16 = 56;
/// Rows the details take over the tracks, narrow.
const STACKED_HEAD: usize = 2;

/// One album's block: its first track (index into `browser.tracks`), how
/// many, its first row in the whole view, the fewest rows it takes, and
/// the rows over its tracks (the details, narrow; else none).
/// An album on more than one disc has a "Disc n" row over each disc's
/// tracks: `discs` holds where each starts (a track's place in the album)
/// and its number.
struct Group {
    start: usize,
    len: usize,
    top: usize,
    min: usize,
    head: usize,
    discs: Vec<(usize, u32)>,
}

impl Group {
    fn height(&self) -> usize {
        self.head + (self.len + self.discs.len()).max(self.min)
    }

    /// The row (from the block's top) of its `r`th track: the details
    /// (narrow) and the disc rows above it push it down.
    fn row_of(&self, r: usize) -> usize {
        self.head + r + self.discs.iter().filter(|(at, _)| *at <= r).count()
    }
}

/// The albums' blocks and their sums. Going through every track is too
/// much to do for each frame, so they're kept until the tracks change.
pub(crate) struct Groups {
    /// The tracks (`Browser::generation`) and layout they were made for.
    made_for: (u64, usize, usize),
    groups: Vec<Group>,
    /// Rows of the whole view.
    rows: usize,
    /// All the tracks' length.
    ms: u64,
}

impl App {
    /// The albums' blocks, in order. A separator row goes under each.
    /// `min`: the rows the details beside the tracks take (narrow, they
    /// go over them instead).
    fn album_groups(&self, min: usize) -> Rc<Groups> {
        let (min, head) = if self.album_stacked { (0, STACKED_HEAD) } else { (min, 0) };
        let b = &self.browser;
        let made_for = (b.generation, min, head);
        if let Some(kept) = self.album_groups.borrow().as_ref().filter(|g| g.made_for == made_for) {
            return kept.clone();
        }
        let mut groups: Vec<Group> = Vec::new();
        let mut top = 0;
        for (n, &i) in b.tracks.iter().enumerate() {
            let it = &self.lib.items[i];
            let same = groups.last().is_some_and(|g| {
                let first = &self.lib.items[b.tracks[g.start]];
                first.album_artist == it.album_artist && first.album == it.album
            });
            match groups.last_mut() {
                Some(g) if same => g.len += 1,
                _ => {
                    groups.push(Group { start: n, len: 1, top: 0, min, head, discs: Vec::new() });
                }
            }
        }
        // Disc rows, in play order only (sorted by a column, discs mix),
        // then each block's place.
        let by_disc = b.track_sort == crate::library::browse::TrackSort::Order;
        for g in &mut groups {
            if by_disc {
                let disc = |r: usize| self.lib.items[b.tracks[g.start + r]].track.disc.unwrap_or(1);
                let mut discs: Vec<(usize, u32)> = Vec::new();
                for r in 0..g.len {
                    if discs.last().is_none_or(|&(_, d)| d != disc(r)) {
                        discs.push((r, disc(r)));
                    }
                }
                if discs.len() > 1 {
                    g.discs = discs;
                }
            }
            g.top = top;
            top += g.height() + 1;
        }
        let rows = groups.last().map_or(0, |g| g.top + g.height());
        let ms = b.tracks.iter().map(|&i| self.lib.items[i].track.duration_ms as u64).sum();
        let made = Rc::new(Groups { made_for, groups, rows, ms });
        *self.album_groups.borrow_mut() = Some(made.clone());
        made
    }

    /// `}`: the next album's first track; `{`: this album's first track,
    /// or the one before's if already there. The album goes to the top.
    pub fn jump_album(&mut self, forward: bool) {
        let albums = self.album_groups(INFO_ROWS);
        let groups = &albums.groups;
        let sel = self.browser.sel[2];
        // An album opened from the covers is alone: the next one opens.
        if self.browser.album_open && (forward || sel == 0) {
            self.browser.move_selection(&self.lib, 1, if forward { 1 } else { -1 });
            self.album_offset = 0;
            return;
        }
        let Some(g) = groups.iter().rposition(|g| g.start <= sel) else { return };
        let to = if forward {
            groups.get(g + 1).map(|g| g.start)
        } else if sel > groups[g].start {
            Some(groups[g].start)
        } else {
            g.checked_sub(1).map(|p| groups[p].start)
        };
        if let Some(to) = to {
            self.browser.sel[2] = to;
            self.album_snap = true;
        }
    }

    /// `f` / `F`: wait for the letter.
    pub fn start_find_letter(&mut self, forward: bool) {
        use crate::library::browse::LibView;
        let b = &self.browser;
        let artists = self.focus == Focus::Library(0);
        let albums = matches!(self.focus, Focus::Library(1 | 2)) && (b.view != LibView::Browse || b.artist_open);
        if self.main_tab != 0 || self.side.playlists || !(artists || albums) || b.view.is_list() {
            self.status = t!("f jumps by letter in the artist list and the album view").into();
            return;
        }
        self.find_letter = Some(forward);
        self.status = if forward { t!("f: type a letter").into() } else { t!("F: type a letter").into() };
    }

    /// The letter after `f` / `F`: the next (or previous) artist or album
    /// starting with it, round and round. Accents and case don't count;
    /// leading signs (¡, ", …) are skipped.
    pub fn find_letter_key(&mut self, forward: bool, key: KeyEvent) {
        use crate::library::browse::LibView;
        self.status.clear();
        let KeyCode::Char(c) = key.code else { return };
        let want = crate::library::normalize(&c.to_string());
        let starts = |name: &str| {
            crate::library::normalize(name)
                .chars()
                .find(|c| c.is_alphanumeric())
                .is_some_and(|f| want.starts_with(f))
        };
        // The names in order, the one the cursor is on, and (albums) each
        // one's first track.
        let mut firsts = Vec::new();
        let (names, at): (Vec<std::sync::Arc<str>>, usize) = if self.focus == Focus::Library(0) {
            // Row 0 is "All".
            (self.browser.artists.clone(), self.browser.sel[0].saturating_sub(1))
        } else if self.browser.view == LibView::Album {
            // The covers, or one of them opened.
            (self.browser.albums.iter().map(|a| a.name.clone()).collect(), self.browser.sel[1].saturating_sub(1))
        } else {
            let albums = self.album_groups(INFO_ROWS);
            let groups = &albums.groups;
            let b = &self.browser;
            let at = groups.iter().rposition(|g| g.start <= b.sel[2]).unwrap_or(0);
            firsts = groups.iter().map(|g| g.start).collect();
            (groups.iter().map(|g| self.lib.items[b.tracks[g.start]].album.clone()).collect(), at)
        };
        let n = names.len();
        if n == 0 {
            return;
        }
        let order: Vec<usize> = if forward {
            (1..=n).map(|d| (at + d) % n).collect()
        } else {
            (1..=n).map(|d| (at + n - d) % n).collect()
        };
        let Some(hit) = order.into_iter().find(|&i| starts(&names[i])) else {
            self.status = t!("Nothing starts with “{c}”", c = c);
            return;
        };
        if self.focus == Focus::Library(0) {
            self.browser.select(&self.lib, 0, hit + 1);
        } else if self.browser.view == LibView::Album {
            self.browser.select(&self.lib, 1, hit + 1);
            self.album_offset = 0;
        } else {
            self.browser.sel[2] = firsts[hit];
            self.album_snap = true;
        }
    }

    /// Enter on an artist: its albums.
    pub fn open_artist(&mut self) {
        self.browser.artist_open = true;
        self.browser.sel[2] = 0;
        self.album_offset = 0;
        self.last_lib_pane = 2;
        self.focus = Focus::Library(2);
    }

    /// Back from an artist's albums to the artist list.
    pub fn close_artist(&mut self) {
        self.browser.artist_open = false;
        self.last_lib_pane = 0;
        self.focus = Focus::Library(0);
    }

    /// The artist list's and the album view's own keys, before the
    /// keymap: `l` / → opens an artist, `h` / ← / Backspace goes back (to
    /// the artists, or the covers), and the covers' left and right.
    /// Returns whether it took the key.
    pub fn on_library_key(&mut self, key: KeyEvent) -> bool {
        use crate::library::browse::LibView;
        if !key.modifiers.is_empty() || self.main_tab != 0 || self.side.playlists {
            return false;
        }
        let b = &self.browser;
        match (self.focus, key.code) {
            (Focus::Library(0), KeyCode::Char('l') | KeyCode::Right) if b.view == LibView::Browse => {
                self.open_artist()
            }
            (Focus::Library(2), KeyCode::Char('h') | KeyCode::Left | KeyCode::Backspace)
                if b.view == LibView::Browse && b.artist_open =>
            {
                self.close_artist()
            }
            (Focus::Library(2), KeyCode::Char('h') | KeyCode::Left | KeyCode::Backspace) if b.album_open => {
                self.close_album()
            }
            (Focus::Library(1), code) => return self.on_album_grid_key(code),
            _ => return false,
        }
        true
    }

    /// The panel under the tracks: the selected one's title, its file's
    /// format, size and plays, and where it is.
    pub fn draw_track_detail(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let inner = draw_panel(t, frame, area, self.body, false, panel(t, "", false));
        let b = &self.browser;
        let Some(&i) = b.tracks.get(b.sel[2]) else { return };
        let it = &self.lib.items[i];
        let tr = &it.track;
        let title = Line::from(vec![
            Span::from(tr.display_title()).fg(t.fg).bold(),
            Span::from(format!("  ·  {}  ·  {}", it.artist, it.album)).fg(t.dim),
        ]);
        let mut facts = vec![album_quality(std::iter::once(tr)), mmss(tr.duration_ms as f64 / 1000.0)];
        if tr.size > 0 {
            facts.push(format!("{:.1} MB", tr.size as f64 / 1_048_576.0));
        }
        facts.push(match tr.last_played {
            Some(when) if tr.play_count > 0 => {
                format!("▶ {}", t!("{n} · last {when}", n = tr.play_count, when = crate::ui::tag_edit::ago(when)))
            }
            _ => t!("never played").to_string(),
        });
        facts.push(t!("added {when}", when = crate::ui::tag_edit::ago(tr.date_added)));
        facts.push(t!("modified {when}", when = crate::ui::tag_edit::ago(tr.mtime)));
        let path = short_path(&tr.path, inner.width as usize);
        let lines = vec![title, Line::from(facts.join("  ·  ").fg(t.dim)), Line::from(path.fg(t.dim))];
        frame.render_widget(Paragraph::new(lines), inner);
    }

    /// Why there's nothing to show.
    pub(crate) fn no_tracks_message(&self) -> &'static str {
        if self.scan_rx.is_some() && self.lib.len() == 0 {
            t!("Scanning your music for the first time…")
        } else if !self.browser.query.is_empty() {
            t!("No matches")
        } else {
            t!("No tracks found")
        }
    }

    pub fn draw_album_view(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = self.focus == Focus::Library(2);
        // `area` less the borders and title, near enough to decide.
        let art = area.width >= ART_MIN_WIDTH;
        self.album_stacked = area.width < STACK_BELOW;
        let stacked = self.album_stacked;
        let albums = self.album_groups(if art { ART_ROWS } else { INFO_ROWS });
        let (groups, total) = (&albums.groups, albums.rows);
        let n_tracks = self.browser.tracks.len();
        let body = crumbed_pane(t, frame, area, self.body, focused, panel(t, "", focused));
        self.hits.push((area, Hit::Panel(Focus::Library(2))));
        let b = &self.browser;
        let picked = self.visual.as_ref().map(|v| v.rows(b.sel[2])).unwrap_or_default();
        let [body, footer] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(body);
        bar(
            frame,
            footer,
            match &self.visual {
                Some(_) => Line::from(t!(" {n} selected", n = picked.len()).fg(t.search).bold()),
                None => Line::default(),
            },
            None,
            {
                let at = position((b.sel[2] + 1).min(n_tracks), n_tracks);
                let time = hmmss((albums.ms / 1000) as u32);
                let albums = if b.album_open { String::new() } else { format!("{} · ", t!("{n} albums", n = groups.len())) };
                Line::from(format!("{albums}{}", t!("{n} tracks · {time} ", n = at, time = time)).fg(t.dim))
            },
        );
        if n_tracks == 0 {
            return centered_message(t, frame, body, self.no_tracks_message());
        }

        // Scroll so the cursor's row shows; at an album's first track,
        // its details too.
        let sel = b.sel[2].min(n_tracks - 1);
        let height = body.height as usize;
        let g = groups.iter().rposition(|g| g.start <= sel).unwrap_or(0);
        let row = groups[g].top + groups[g].row_of(sel - groups[g].start);
        if std::mem::take(&mut self.album_snap) {
            self.album_offset = groups[g].top;
        } else if row < self.album_offset {
            self.album_offset = row;
        } else if row >= self.album_offset + height {
            self.album_offset = row + 1 - height;
        }
        self.album_offset = self.album_offset.min(total.saturating_sub(height));
        let offset = self.album_offset;

        let info_w = if art { (body.width / 3).clamp(ART_COLS + 18, ART_COLS + 34) } else { (body.width / 3).clamp(16, 32) };
        let [info_col, _, track_col] = if stacked {
            [body, Rect::default(), body]
        } else {
            Layout::horizontal([Constraint::Length(info_w), Constraint::Length(1), Constraint::Fill(1)]).areas(body)
        };
        let loaded = self.loaded.clone();
        let b = &self.browser;
        let line_at = |col: Rect, y: usize| Rect { y: col.y + (y - offset) as u16, height: 1, ..col };
        let visible = |y: usize| y >= offset && y < offset + height;
        // The text of the details, right of the cover.
        let text_col = if art {
            Rect { x: info_col.x + ART_COLS + 1, width: info_col.width.saturating_sub(ART_COLS + 1), ..info_col }
        } else {
            info_col
        };
        let graphics = self.graphics.as_ref().filter(|g| g.fits(groups.len()) && !self.dialog_open());
        let scroll = self.scroll_for("albums", Some(sel), focused);
        let mut moving = false;
        let album_icon = self.g().t_album;
        let mut shown_albums = std::collections::HashSet::new();
        for grp in groups {
            if grp.top + grp.height() < offset || grp.top >= offset + height {
                continue;
            }
            let first = &self.lib.items[b.tracks[grp.start]];
            let tracks = &b.tracks[grp.start..grp.start + grp.len];
            let ms: u64 = tracks.iter().map(|&i| self.lib.items[i].track.duration_ms as u64).sum();
            let year_genre = [
                first.track.year.map(|y| y.to_string()),
                first.track.genre.clone().filter(|g| !g.is_empty()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
            let mut tracks_line = t!("{n} tracks · {time}", n = grp.len, time = mmss(ms as f64 / 1000.0));
            if !grp.discs.is_empty() {
                tracks_line = format!("{tracks_line} · {}", t!("{n} discs", n = grp.discs.len()));
            }
            // The details' room, less their margins: a long album name
            // ends in … rather than just stopping.
            let info_room = text_col.width.saturating_sub(2) as usize;
            let info: Vec<Line> = if stacked {
                // The album, then who, when and how long, in a row.
                let year = first.track.year.map(|y| y.to_string());
                let rest: Vec<String> = [Some(first.album_artist.to_string()), year, Some(tracks_line)]
                    .into_iter()
                    .flatten()
                    .collect();
                vec![
                    Line::from(Span::from(fit(&first.album, info_room, None).0).fg(t.accent).bold()),
                    Line::from(Span::from(rest.join(" · ")).fg(t.dim)),
                ]
            } else {
                vec![
                    Line::from(Span::from(fit(&first.album, info_room, None).0).fg(t.accent).bold()),
                    Line::from(Span::from(first.album_artist.to_string()).fg(t.fg)),
                    Line::from(Span::from(year_genre).fg(t.dim)),
                    Line::from(Span::from(tracks_line).fg(t.dim)),
                    Line::from(Span::from(album_quality(tracks.iter().map(|&i| &self.lib.items[i].track))).fg(t.dim)),
                    Line::from(plays_span(t, tracks.iter().map(|&i| &self.lib.items[i].track))),
                ]
            };
            for (r, line) in info.into_iter().enumerate() {
                let y = grp.top + r;
                if visible(y) {
                    frame.render_widget(Paragraph::new(line), line_at(text_col, y).inner(Margin::new(1, 0)));
                }
            }
            if art {
                let key = (first.album_artist.clone(), first.album.clone());
                // The cover's rows on screen: all, or the bottom or top part.
                let mut rows = (grp.top..grp.top + ART_ROWS).filter(|&y| visible(y));
                if let (Some(y0), Some(y1)) = (rows.clone().next(), rows.next_back()) {
                    let place = Rect {
                        x: info_col.x + 1,
                        y: info_col.y + (y0 - offset) as u16,
                        width: ART_COLS.min(info_col.width.saturating_sub(1)),
                        height: (y1 - y0 + 1) as u16,
                    };
                    let cover = self.album_art.get(&key, &first.track.path);
                    draw_album_cover(t, frame, place, ART_ROWS as u16, y0 - grp.top, cover, graphics, album_icon);
                    shown_albums.insert(key);
                }
            }
            // Show each track's artist only where it isn't the album's.
            let various = tracks.iter().any(|&i| self.lib.items[i].artist != first.album_artist);
            for (k, &(at, disc)) in grp.discs.iter().enumerate() {
                let y = grp.top + grp.head + at + k;
                if visible(y) {
                    let label = format!("  {}", t!("Disc {n}", n = disc));
                    frame.render_widget(Paragraph::new(label).fg(t.dim).bold(), line_at(track_col, y));
                }
            }
            for (r, &i) in tracks.iter().enumerate() {
                let y = grp.top + grp.row_of(r);
                if !visible(y) {
                    continue;
                }
                let n = grp.start + r;
                let it = &self.lib.items[i];
                let area = line_at(track_col, y);
                let mut style = if picked.contains(&n) {
                    Style::new().bg(t.surface).fg(t.search).bold()
                } else {
                    Style::new().fg(t.fg)
                };
                if Some(&it.track.path) == loaded.as_ref() {
                    style = style.fg(t.playing).bold();
                }
                if n == sel {
                    style = style.patch(selection(t, focused));
                }
                frame.buffer_mut().set_style(area, style);
                let cols = if various {
                    vec![Constraint::Length(4), Constraint::Fill(3), Constraint::Fill(2), Constraint::Length(7)]
                } else {
                    vec![Constraint::Length(4), Constraint::Fill(1), Constraint::Length(7)]
                };
                let cells = Layout::horizontal(cols).spacing(1).split(area);
                let no = it.track.track_no.map(|n| format!("{n:>3}")).unwrap_or_default();
                frame.render_widget(Paragraph::new(no).fg(t.dim), cells[0]);
                let sc = scroll.filter(|_| n == sel);
                let (title, m) = fit(&it.track.display_title(), cells[1].width as usize, sc);
                moving |= m;
                frame.render_widget(Paragraph::new(title), cells[1]);
                if various {
                    let (artist, m) = fit(&it.artist, cells[2].width as usize, sc);
                    moving |= m;
                    frame.render_widget(Paragraph::new(artist).fg(t.dim), cells[2]);
                }
                let time = mmss(it.track.duration_ms as f64 / 1000.0);
                frame.render_widget(Paragraph::new(time).right_aligned().fg(t.dim), cells[cells.len() - 1]);
                self.hits.push((area, Hit::Rows { list: RowList::Tracks, first: n }));
            }
            // The separator under the album.
            let y = grp.top + grp.height();
            if visible(y) {
                let rule = "─".repeat(body.width as usize);
                frame.render_widget(Paragraph::new(rule).fg(t.border), line_at(body, y));
            }
        }
        self.album_art.keep_only(&shown_albums);
        self.animating |= moving;
    }
}

/// An album's cover, `rows` tall, in `place`: whole, or cut, `skip` of its rows being
/// above the screen's top (then in half blocks: graphics images can't be
/// cut). While it's read, an empty square; without one, the album icon.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_album_cover(
    t: &Theme,
    frame: &mut Frame,
    place: Rect,
    rows: u16,
    skip: usize,
    cover: Option<Option<&Cover>>,
    graphics: Option<&crate::ui::art::Graphics>,
    icon: &str,
) {
    let full = Rect { height: rows, ..place };
    match cover {
        Some(Some(c)) if skip == 0 && place.height == full.height => c.render(place, frame.buffer_mut(), graphics),
        Some(Some(c)) => {
            // Drawn whole off screen, then the rows that show copied over.
            let mut scratch = ratatui::buffer::Buffer::empty(Rect { x: 0, y: 0, ..full });
            c.render(scratch.area, &mut scratch, None);
            let buf = frame.buffer_mut();
            for row in 0..place.height {
                for col in 0..place.width {
                    if let (Some(src), Some(dst)) =
                        (scratch.cell((col, row + skip as u16)).cloned(), buf.cell_mut((place.x + col, place.y + row)))
                    {
                        *dst = src;
                    }
                }
            }
        }
        _ => {
            frame.buffer_mut().set_style(place, Style::new().bg(t.surface));
            // The icon in the middle of the whole square, if that row shows.
            let mid = rows as usize / 2;
            if cover.is_some() && (skip..skip + place.height as usize).contains(&mid) {
                let row = Rect { y: place.y + (mid - skip) as u16, height: 1, ..place };
                let icon = if icon.is_empty() { "♪" } else { icon };
                frame.render_widget(Paragraph::new(icon).centered().fg(t.dim).bg(t.surface), row);
            }
        }
    }
}

/// A path from home (`~/Music/…`), cut on the left if it's over `room`.
pub(crate) fn short_path(path: &std::path::Path, room: usize) -> String {
    let mut path = path.display().to_string();
    if let Some(home) = std::env::var_os("HOME").map(|h| h.to_string_lossy().into_owned())
        && !home.is_empty()
        && let Some(rest) = path.strip_prefix(&home)
    {
        path = format!("~{rest}");
    }
    let n = path.chars().count();
    if n > room && room > 1 {
        path = format!("…{}", path.chars().skip(n + 1 - room).collect::<String>());
    }
    path
}

/// The album's format and quality: `FLAC · 44.1 kHz` for lossless files,
/// `MP3 · 320 kbps` for the rest (a range if its tracks differ); formats
/// joined with + when they're mixed.
pub(crate) fn album_quality<'a>(tracks: impl Iterator<Item = &'a crate::library::model::Track>) -> String {
    const LOSSLESS: &[&str] = &["FLAC", "WAV", "AIFF", "AIF", "APE", "WV", "ALAC"];
    let mut formats: Vec<String> = Vec::new();
    let (mut rates, mut kbps) = (Vec::new(), Vec::new());
    for tr in tracks {
        let ext = tr.path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
        if !formats.contains(&ext) {
            formats.push(ext.clone());
        }
        if LOSSLESS.contains(&ext.as_str()) {
            rates.extend(tr.sample_rate);
        } else {
            kbps.extend(tr.bitrate);
        }
    }
    let range = |v: &mut Vec<u32>, show: &dyn Fn(u32) -> String| -> Option<String> {
        v.sort_unstable();
        let (lo, hi) = (*v.first()?, *v.last()?);
        Some(if lo == hi { show(lo) } else { format!("{}–{}", show(lo).split(' ').next().unwrap_or(""), show(hi)) })
    };
    let khz = |hz: u32| {
        let k = hz as f64 / 1000.0;
        if k.fract() == 0.0 { format!("{k:.0} kHz") } else { format!("{k:.1} kHz") }
    };
    let parts: Vec<String> = [
        Some(formats.join(" + ")).filter(|f| !f.is_empty()),
        range(&mut rates, &khz),
        range(&mut kbps, &|k| format!("{k} kbps")),
    ]
    .into_iter()
    .flatten()
    .collect();
    parts.join(" · ")
}

/// How much the album is played: `▶ 42 · 3 days ago`, or that it never was.
pub(crate) fn plays_span<'a>(t: &Theme, tracks: impl Iterator<Item = &'a crate::library::model::Track>) -> Span<'static> {
    let (mut plays, mut last) = (0u32, None::<i64>);
    for tr in tracks {
        plays += tr.play_count;
        last = last.max(tr.last_played);
    }
    match last {
        Some(when) if plays > 0 => Span::from(format!("▶ {plays} · {}", crate::ui::tag_edit::ago(when))).fg(t.dim),
        _ => Span::from(t!("never played")).fg(t.dim).italic(),
    }
}
