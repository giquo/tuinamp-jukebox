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
//!
//! On a wide screen the art sits left and Up next right, and under both
//! the waveform, with the track centered below it, the buttons either side
//! and a small visualizer next to the track (`draw_np_wide`):
//!
//! ```text
//!   ┌ art ──┐ ┌ Up next ───────────┐
//!   │       │ │                    │
//!   └───────┘ └────────────────────┘
//!   waveform seek
//!   ⇄ ⏮ ⏸ ⏹ ⏭ ↻      title · artist · album      ▂▅▇▃  Vol
//!                                                        EQ
//! ```
//!
//! On a phone held upright (narrow and tall), the art goes big on top,
//! like a phone's music app, with the track centered under it, the seek
//! bar and the buttons; Up next under all that if there's room:
//!
//! ```text
//!   ☰   Tuinamp Jukebox
//!     ┌──────────────┐
//!     │     art      │
//!     └──────────────┘
//!      Preciosa Gracia
//!    Danilo Montero · Eres Tú
//!   02:52 ⣠⣴⣿⣿⣿⣿⣶⣤ 03:08
//!    ⇄  ⏮  ⏸  ⏭  ↻
//!   EQ 128 kbps   70% ███░
//! ```

use crate::app::*;
use crate::ui::visualizer::{MINI_BARS, MINI_WIDTH};
use crate::ui::widgets::*;
use crate::util::*;

use crate::playlist::Entry;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Cell, Paragraph, Row, Table},
};

/// From this width Up next goes right of the Player rather than under it.
const SIDE_BY_SIDE_MIN_WIDTH: u16 = 120;
/// Rows Up next needs under the Player to be worth showing.
const UP_NEXT_MIN_ROWS: u16 = 6;
/// The tallest the Player gets over Up next.
const PLAYER_MAX_ROWS: u16 = 26;
/// Rows the phone layout needs besides the art and the panel's own: a
/// free row, the title, the artist, a free row, the seek bar, a free row,
/// the buttons, a free row and the last row (EQ, quality, volume).
const MOBILE_FIXED_ROWS: u16 = 8 + SEEK_ROWS;
/// The smallest the art gets on a phone: Larry's box.
const MOBILE_MIN_ART_ROWS: u16 = 7;
/// Wide: from this width and this many rows (the sidebar is hidden there),
/// the art and Up next sit side by side and the transport bar goes across
/// the bottom: see `draw_np_wide`.
const WIDE_MIN_WIDTH: u16 = 90;
const WIDE_MIN_ROWS: u16 = 22;
/// The waveform in the wide layout, which has room for a taller one.
const WIDE_SEEK_ROWS: u16 = 3;
/// The track's lines under the waveform: title, artist and album, details.
const WIDE_INFO_ROWS: u16 = 3;
/// The narrowest the track can be between the buttons; with less, they go
/// on a row under it.
const WIDE_INFO_MIN_WIDTH: u16 = 32;

impl App {
    /// `g n`, or a tap on the transport bar's track: Now Playing; from
    /// there, back.
    pub fn go_now_playing(&mut self) {
        if self.side.now_playing {
            return self.leave_now_playing();
        }
        self.side_show(&crate::app::views::sidebar::Node::NowPlaying, true);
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
    pub fn go_view(&mut self, node: crate::app::views::sidebar::Node) {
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
            .unwrap_or(crate::app::views::sidebar::Node::of(&self.browser));
        self.side_show(&back, false);
        self.focus = self.content_focus();
    }

    /// Whether Now Playing in `area` gets the phone layout: narrow, and
    /// taller than wide (cells are about twice as tall as wide), with
    /// room for the art at least as big as Larry's box.
    pub fn np_mobile(&self, area: Rect) -> bool {
        area.width < crate::app::views::sidebar::DRAWER_BELOW
            && area.height * 2 >= area.width + 20
            && area.height >= self.np_mobile_chrome() + MOBILE_FIXED_ROWS + MOBILE_MIN_ART_ROWS
    }

    /// The phone layout's rows around its content: a free row on top (☰
    /// goes there), the name, a free row at the bottom, and the borders
    /// if the theme has them.
    fn np_mobile_chrome(&self) -> u16 {
        3 + if self.t().base.is_none() { 2 } else { 0 }
    }

    /// Whether Now Playing in `area` (the view's, sidebar not counted) gets
    /// the wide layout: see `draw_np_wide`.
    pub fn np_wide(&self, area: Rect) -> bool {
        area.width >= WIDE_MIN_WIDTH && area.height >= WIDE_MIN_ROWS
    }

    pub fn draw_now_playing(&mut self, frame: &mut Frame, area: Rect) {
        if self.side.narrow && self.np_mobile(area) {
            return self.draw_np_mobile(frame, area);
        }
        if self.np_wide(area) {
            return self.draw_np_wide(frame, area);
        }
        // The Player is on top already: Up next the whole view.
        if self.player_top {
            return self.draw_up_next(frame, area, false);
        }
        // Up next under the Player, which takes up to about half the
        // height (a taller one only blows the cover up).
        let min_h = player_height(area.width);
        if area.height >= min_h + 2 * UP_NEXT_MIN_ROWS {
            let player_h = (area.height * 45 / 100).clamp(min_h, PLAYER_MAX_ROWS);
            let [player, next] =
                Layout::vertical([Constraint::Length(player_h), Constraint::Fill(1)]).areas(area);
            self.draw_player(frame, player);
            return self.draw_up_next(frame, next, false);
        }
        // Short but wide: side by side.
        if area.width >= SIDE_BY_SIDE_MIN_WIDTH {
            let [player, next] =
                Layout::horizontal([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(area);
            self.draw_player(frame, player);
            return self.draw_up_next(frame, next, false);
        }
        self.draw_player(frame, area);
    }

    /// Now Playing wide (the sidebar hidden, see `draw_bottom`): the album
    /// art on the left, Up next beside it, and across the bottom the waveform, the track and the controls (see
    /// `draw_np_bar`). No panel backgrounds: everything sits on the
    /// screen's own, with padding around and between the parts.
    ///
    /// ```text
    ///   ┌ art ──┐   ┌ Up next ───────────────┐
    ///   │       │   │                        │
    ///   └───────┘   └────────────────────────┘
    ///   2:22 ▁▃▅▇▆▄▂▁▃▅▇█▇▅▃▂▁▂▄▆▇▆▄▃▁▂▃▅▆▄▂▁▃▅▇▅ 4:47
    ///                          Title
    ///    ⇄ ⏮ ⏸ ⏹ ⏭ ↻      Artist — Album     ▂▅▇▃▂  Vol ███
    ///                  1988 · FLAC · 961 kbps          EQ
    /// ```
    fn draw_np_wide(&mut self, frame: &mut Frame, area: Rect) {
        // Two columns and a row of padding around everything.
        let area = area.inner(Margin::new(2, 1));
        // The buttons go either side of the track, both sides as wide so
        // it's centered on the screen; without room, on a row under it.
        let side = self.np_side_width();
        let beside = area.width >= 2 * side + WIDE_INFO_MIN_WIDTH + 4;
        let bar_rows = WIDE_SEEK_ROWS + 1 + WIDE_INFO_ROWS + u16::from(!beside);
        let [main, _, bottom] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(bar_rows),
        ])
        .areas(area);
        // The art: square, at most two fifths of the width, centered in its
        // column.
        let left_w = (main.height * 2).min(main.width * 2 / 5);
        let [left, right] = Layout::horizontal([Constraint::Length(left_w), Constraint::Fill(1)])
            .spacing(3)
            .areas(main);
        let art_rows = (left.width / 2).min(left.height);
        let [_, art, _] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(art_rows),
            Constraint::Fill(1),
        ])
        .areas(left);
        let larry = self.radio_resume.is_some() || self.cover.is_none();
        let art_w = (art_rows * 2 + u16::from(larry)).min(left.width);
        let [_, cover, _] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(art_w), Constraint::Fill(1)]).areas(art);
        self.hits.push((left, Hit::Panel(Focus::Player)));
        self.draw_art(frame, cover);

        self.draw_up_next(frame, right, true);

        self.draw_np_bar(frame, bottom, beside.then_some(side));
    }

    /// The wide layout's bottom: the waveform across, and under it the
    /// track centered, with the buttons `side` columns wide either side of
    /// it, or with `None` on a row under it.
    fn draw_np_bar(&mut self, frame: &mut Frame, area: Rect, side: Option<u16>) {
        let t = self.t();
        let [seek, _, under] = Layout::vertical([
            Constraint::Length(WIDE_SEEK_ROWS),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(area);
        self.hits.push((area, Hit::Panel(Focus::Player)));
        self.draw_seek_or_live(frame, seek);

        let (info, viz) = match side {
            Some(side) => {
                let [left, info, right] = Layout::horizontal([
                    Constraint::Length(side),
                    Constraint::Fill(1),
                    Constraint::Length(side),
                ])
                .spacing(2)
                .areas(under);
                let row = |r: Rect, y: u16| Rect { y: r.y + y, height: 1, ..r };
                // The buttons on the middle row, level with the artist.
                let buttons = self.np_buttons();
                self.draw_hit_line(frame, row(left, 1), buttons, false);
                // Right of the track: the visualizer, then the volume level
                // with the buttons and EQ under it.
                let [viz, _, controls] = Layout::horizontal([
                    Constraint::Length(MINI_WIDTH),
                    Constraint::Fill(1),
                    Constraint::Length(self.np_volume_width()),
                ])
                .areas(right);
                self.draw_volume_right(frame, row(controls, 1), 0);
                let eq = toggle(t, self.eq_label(), self.eq.on);
                let lyrics = self.lyrics_chip();
                let width = ((lyrics.width() + eq.width()) as u16).min(controls.width);
                let at = Rect { x: controls.right() - width, width, ..row(controls, 2) };
                self.draw_hit_line(frame, at, vec![(lyrics, Some(Hit::LyricsToggle)), (eq, Some(Hit::Eq))], false);
                (info, viz)
            }
            None => {
                let [upper, controls] =
                    Layout::vertical([Constraint::Length(WIDE_INFO_ROWS), Constraint::Length(1)]).areas(under);
                self.draw_controls_row(frame, controls, true);
                // As much room left of the track as the visualizer takes,
                // so it stays centered.
                let [_, info, viz] = Layout::horizontal([
                    Constraint::Length(MINI_WIDTH),
                    Constraint::Fill(1),
                    Constraint::Length(MINI_WIDTH),
                ])
                .spacing(2)
                .areas(upper);
                (info, viz)
            }
        };
        // The small visualizer: always the same look, so no tap on it.
        let bars = self.spectrum_bars(MINI_BARS);
        // The radio's grille lights up with them.
        self.viz_bars = bars.iter().map(|&v| (v * 100.0) as u64).collect();
        self.animating |= self.vis.draw_mini(t, frame.buffer_mut(), viz, &bars);

        // The track, on a box a step off the screen's background (bordered
        // themes have no such color).
        if t.base.is_some() {
            frame.buffer_mut().set_style(info, Style::new().bg(t.bg));
        }
        let [title, artist, details] = Layout::vertical([Constraint::Length(1); 3]).areas(info.inner(Margin::new(1, 0)));
        let (top, under) = self.np_track_lines(" — ");
        self.draw_centered(frame, title, top);
        self.draw_centered(frame, artist, under);
        let details_line = Line::from(self.np_details().fg(t.dim));
        self.draw_centered(frame, details, details_line);
    }

    /// The wide layout's buttons left of the track, and what each does.
    fn np_buttons(&self) -> Vec<(Span<'static>, Option<Hit>)> {
        let t = self.t();
        let g = self.g();
        let play_pause = if self.playing { g.pause } else { g.play };
        let mut row = vec![(toggle(t, g.shuffle.to_string(), self.shuffle), Some(Hit::Shuffle)), (Span::raw(" "), None)];
        for (icon, primary, hit) in [
            (g.prev, false, Hit::Prev),
            (play_pause, true, Hit::PlayPause),
            (g.stop, false, Hit::Stop),
            (g.next, false, Hit::Next),
        ] {
            row.extend([(button(t, icon, primary), Some(hit)), (Span::raw(" "), None)]);
        }
        row.push((toggle(t, self.repeat_label(), self.repeat != Repeat::Off), Some(Hit::Repeat)));
        if let Some(heart) = self.heart() {
            row.extend([(Span::raw(" "), None), (heart, None)]);
        }
        row
    }

    /// How wide the volume is at the right of the track, its bar whole.
    fn np_volume_width(&self) -> u16 {
        let (_, _, label) = self.control_widths();
        label + 14
    }

    /// How wide each side of the track has to be for its controls, with
    /// the longest repeat label, so nothing moves as it changes.
    fn np_side_width(&self) -> u16 {
        let buttons: usize = self.np_buttons().iter().map(|(s, _)| s.width()).sum();
        let longest = Span::raw(format!("{} OFF", self.g().repeat)).width();
        let buttons = buttons + longest.saturating_sub(Span::raw(self.repeat_label()).width());
        (buttons as u16).max(MINI_WIDTH + 2 + self.np_volume_width())
    }

    /// What plays, as two lines: the title, then the artist and album with
    /// `sep` between. On the radio, the station and its state.
    fn np_track_lines(&self, sep: &str) -> (Line<'static>, Line<'static>) {
        let t = self.t();
        if self.radio_resume.is_some() {
            let state = self.radio_state();
            let under = if state.is_empty() { String::new() } else { state.to_string() };
            return (self.radio_track_line(), Line::from(under.fg(t.dim)));
        }
        match self.queue().current_entry() {
            Some(e) => {
                let by: Vec<&str> =
                    [e.artist.as_str(), e.album.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
                (Line::from(e.title.clone().bold()), Line::from(by.join(sep).fg(t.muted)))
            }
            None => (Line::from(t!("Nothing loaded: add tracks from the library with p").fg(t.dim)), Line::default()),
        }
    }

    /// The rest about what plays, on one line: year, genre, format,
    /// bitrate, sample rate, tempo, and speed and A-B when they're on.
    fn np_details(&mut self) -> String {
        let radio = self.radio_resume.is_some();
        let path = if radio { None } else { self.queue().current_entry().map(|e| e.path.clone()) };
        // Looked up once a track: the library is long to go through.
        if let Some(path) = &path
            && self.np_tags.as_ref().is_none_or(|(p, _)| p != path)
        {
            let track = self.lib.items.iter().map(|i| &i.track).find(|t| t.path == *path);
            let mut tags = Vec::new();
            if let Some(track) = track {
                tags.extend(track.year.map(|y| y.to_string()));
                tags.extend(track.genre.clone());
            }
            if crate::online::track_of(path).is_none()
                && let Some(ext) = path.extension()
            {
                tags.push(ext.to_string_lossy().to_uppercase());
            }
            self.np_tags = Some((path.clone(), tags));
        }
        let mut parts = match &self.np_tags {
            Some((p, tags)) if path.as_ref() == Some(p) => tags.clone(),
            _ => Vec::new(),
        };
        let (bitrate, rate) = self.bitrate_rate();
        parts.extend([bitrate, rate, self.bpm_label()]);
        if !radio && self.speed != 1.0 {
            parts.push(format!("{}x", self.speed));
        }
        if !radio && self.ab.is_some() {
            parts.push("A-B".into());
        }
        parts.retain(|s| !s.is_empty());
        parts.join(" · ")
    }

    /// Now Playing on a phone: see the module's notes.
    fn draw_np_mobile(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let bordered = t.base.is_none();
        let chrome = self.np_mobile_chrome();
        // The art as big as the width allows (a column free each side);
        // Up next under the Player if that leaves it room, else the art
        // shrinks to what's left.
        let inner_w = area.width.saturating_sub(if bordered { 2 } else { 0 });
        let full = chrome + MOBILE_FIXED_ROWS + inner_w.saturating_sub(2) / 2;
        let (player, next) = if area.height >= full + UP_NEXT_MIN_ROWS {
            let [p, n] = Layout::vertical([Constraint::Length(full), Constraint::Fill(1)]).areas(area);
            (p, Some(n))
        } else {
            (area, None)
        };
        let focused = self.focus == Focus::Player;
        let inner = draw_panel(t, frame, player, self.body, focused, panel(t, "", focused));
        self.hits.push((player, Hit::Panel(Focus::Player)));
        let one = Constraint::Length(1);
        let [_, title_bar, art, _, title, artist, _, seek, _, controls, _, extras, _] = Layout::vertical([
            one,
            one,
            Constraint::Fill(1),
            one,
            one,
            one,
            one,
            Constraint::Length(SEEK_ROWS),
            one,
            one,
            one,
            one,
            one,
        ])
        .areas(inner);
        frame.render_widget(Line::from(t!("Tuinamp Jukebox").fg(t.accent).bold()).centered(), title_bar);
        self.hits.push((title_hit(title_bar), Hit::About));

        // The art, square (twice as wide as tall), in the middle. Larry
        // gets a column more: see `draw_placeholder`.
        let rows = art.height.min(art.width.saturating_sub(2) / 2);
        let larry = self.radio_resume.is_some() || self.cover.is_none();
        let cols = (rows * 2 + u16::from(larry)).min(art.width);
        let [_, cover, _] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(cols), Constraint::Fill(1)]).areas(art);
        let cover = Rect { y: cover.y + (art.height - rows) / 2, height: rows, ..cover };
        // No visualizer here to work out the radio's grille.
        if self.radio_resume.is_some() {
            let bars = self.spectrum_bars(MINI_BARS);
            self.viz_bars = bars.iter().map(|&v| (v * 100.0) as u64).collect();
        }
        self.draw_art(frame, cover);

        // The track, centered: the title, then the artist and album.
        let radio = self.radio_resume.is_some();
        let (top, under) = self.np_track_lines(" · ");
        self.draw_centered(frame, title, top);
        self.draw_centered(frame, artist, under);
        self.draw_seek_or_live(frame, seek);

        // The buttons in the middle, shuffle and repeat either side, if
        // they fit; else those go in the last row with EQ.
        let g = self.g();
        let play_pause = if self.playing { g.pause } else { g.play };
        let shuffle = (toggle(t, g.shuffle.to_string(), self.shuffle), Hit::Shuffle);
        let repeat = (toggle(t, self.repeat_label(), self.repeat != Repeat::Off), Hit::Repeat);
        let mut row: Vec<(Span, Option<Hit>)> = Vec::new();
        for (icon, primary, hit) in [(g.prev, false, Hit::Prev), (play_pause, true, Hit::PlayPause), (g.next, false, Hit::Next)] {
            if !row.is_empty() {
                row.push((Span::raw(" "), None));
            }
            row.push((button(t, icon, primary), Some(hit)));
        }
        if let Some(heart) = self.heart() {
            row.extend([(Span::raw(" "), None), (heart, None)]);
        }
        let buttons_w: usize = row.iter().map(|(s, _)| s.width()).sum();
        let toggles_fit = buttons_w + shuffle.0.width() + repeat.0.width() + 2 <= controls.width as usize;
        let mut last: Vec<(Span, Option<Hit>)> = Vec::new();
        if toggles_fit {
            row.insert(0, (Span::raw(" "), None));
            row.insert(0, (shuffle.0, Some(shuffle.1)));
            row.extend([(Span::raw(" "), None), (repeat.0, Some(repeat.1))]);
        } else {
            last.extend([(shuffle.0, Some(shuffle.1)), (repeat.0, Some(repeat.1))]);
        }
        self.draw_hit_line(frame, controls, row, true);

        // Last row: EQ, the quality if there's room, the volume right.
        last.push((toggle(t, self.eq_label(), self.eq.on), Some(Hit::Eq)));
        let (bitrate, rate) = self.bitrate_rate();
        let mut quality: Vec<String> = [bitrate, rate].into_iter().filter(|s| !s.is_empty()).collect();
        let bpm = self.bpm_label();
        if !radio && self.speed != 1.0 {
            quality.push(format!("{}x", self.speed));
        }
        if !radio && self.ab.is_some() {
            quality.push("A-B".into());
        }
        let vol_min = Span::raw(format!("{} ", self.volume_label())).width() + 5;
        let left_w: usize = last.iter().map(|(s, _)| s.width()).sum();
        // The tempo too, if it fits.
        let without = format!(" {}", quality.join(" · "));
        quality.push(bpm);
        let with = format!(" {}", quality.iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · "));
        let room = (extras.width as usize).saturating_sub(left_w + vol_min);
        if let Some(q) = [with, without].into_iter().find(|q| Span::raw(q.as_str()).width() <= room) {
            last.push((q.fg(t.dim), None));
        }
        let used = self.draw_hit_line(frame, extras, last, false);
        self.draw_volume_right(frame, extras, used);

        if let Some(next) = next {
            self.draw_up_next(frame, next, false);
        }
    }

    /// `line` in `area`, centered; sliding back and forth when it's too
    /// long, like the Player's track line.
    fn draw_centered(&mut self, frame: &mut Frame, area: Rect, line: Line<'static>) {
        let overflow = line.width().saturating_sub(area.width as usize);
        if overflow == 0 {
            return frame.render_widget(line.centered(), area);
        }
        let offset = marquee_offset(overflow, self.marquee_start.elapsed());
        frame.render_widget(Paragraph::new(line).scroll((0, offset)), area);
        self.animating = true;
    }

    /// Spans with what a tap on each does, in `area` (centered or from
    /// the left). Returns how wide they are.
    fn draw_hit_line(&mut self, frame: &mut Frame, area: Rect, spans: Vec<(Span<'static>, Option<Hit>)>, center: bool) -> u16 {
        let (spans, hits): (Vec<Span>, Vec<Option<Hit>>) = spans.into_iter().unzip();
        let line = Line::from(spans);
        let width = (line.width() as u16).min(area.width);
        let x = if center { area.x + (area.width - width) / 2 } else { area.x };
        let at = Rect { x, width, ..area };
        line_hits(&mut self.hits, at, &line, hits);
        frame.render_widget(line, at);
        width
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

    /// Up next in `area`. `wide`: the wide layout's, with no panel behind
    /// it, and the tracks after the current one dimmer toward the bottom.
    /// The wide layout's Up next: each track one row, in the same form as
    /// the track line under the art (title, artist, album). The playing one
    /// slides when too long; the ones after it fade toward the bottom.
    fn draw_up_next_lines(&mut self, frame: &mut Frame, body: Rect, shown: std::ops::Range<usize>, current: Option<usize>) {
        let t = self.t();
        let marked = self.g().t_queue;
        let marked = if marked.is_empty() { "»" } else { marked };
        // The visible rows, copied out so `self` is free to animate below.
        let visible: Vec<(Entry, Option<usize>, Kind)> =
            self.up_next().0[shown.clone()].iter().map(|&(e, n, k)| (e.clone(), n, k)).collect();
        let depth_of = |i: usize| (i - shown.start) as f32 / (shown.len().max(2) - 1) as f32;
        for (k, (i, (e, n, kind))) in shown.clone().zip(visible).enumerate() {
            let row = Rect { y: body.y + k as u16, height: 1, ..body };
            let number = n.map(|n| format!("{:>3}  ", n + 1)).unwrap_or_else(|| "     ".into());
            let (mark, base, meta) = match kind {
                Kind::Current => ("▶ ", Style::new().fg(t.playing).bold(), t.playing),
                Kind::Next => (marked, Style::new().fg(t.accent), t.accent),
                Kind::Played => ("  ", Style::new().fg(t.dim), t.dim),
                Kind::Later => {
                    let k = 1.0 - depth_of(i);
                    let fg = crate::ui::visualizer::fade(t.dim, t.fg, k).unwrap_or(t.fg);
                    let muted = crate::ui::visualizer::fade(t.dim, t.muted, k).unwrap_or(t.muted);
                    ("  ", Style::new().fg(fg), muted)
                }
            };
            let mut spans = vec![Span::raw(format!("{mark}{number}"))];
            spans.extend(track_title_line(&e, meta).spans);
            let line = Line::from(spans).style(base);
            // The length at the right, as in the table, a column apart.
            let [text, _, time] =
                Layout::horizontal([Constraint::Fill(1), Constraint::Length(1), Constraint::Length(6)]).areas(row);
            frame.render_widget(Line::from(mmss(e.secs())).style(base).right_aligned(), time);
            // The playing track slides when it's too long, as the track line does.
            let overflow = line.width().saturating_sub(text.width as usize);
            let scroll = if kind == Kind::Current && current == Some(i) {
                self.animating |= overflow > 0;
                marquee_offset(overflow, self.marquee_start.elapsed())
            } else {
                0
            };
            frame.render_widget(Paragraph::new(line).scroll((0, scroll)), text);
        }
    }

    fn draw_up_next(&mut self, frame: &mut Frame, area: Rect, wide: bool) {
        if self.lyrics.on {
            return self.draw_lyrics(frame, area, wide);
        }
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
        let body = if wide {
            plain_title(t, frame, area.inner(Margin::new(1, 0)), &title, &right)
        } else {
            titled_pane(t, frame, area, self.body, false, panel(t, "", false), &title, &right)
        };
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
        if wide {
            return self.draw_up_next_lines(frame, body, shown, current);
        }
        let marked = if self.g().t_queue.is_empty() { "»" } else { self.g().t_queue };
        // Narrow (a phone): the titles alone, with room to read them.
        let artist_width = if body.width < 50 { Constraint::Length(0) } else { Constraint::Fill(2) };
        // The mark, the number, each track's source (a file of yours, or
        // YouTube), title, artist, length.
        let cols = [
            Constraint::Length(1),
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Fill(3),
            artist_width,
            Constraint::Length(6),
        ];
        let w = table_widths(body.width, &cols, 1, 0);
        // Up next has no cursor: the track playing slides instead.
        let scroll = current.map(|_| self.marquee_start.elapsed());
        let mut moving = false;
        let (items, _) = self.up_next();
        let depth_of = |i: usize| (i - shown.start) as f32 / (shown.len().max(2) - 1) as f32;
        let rows: Vec<Row> = items[shown.clone()].iter().zip(shown.clone()).map(|(&(e, n, kind), i)| {
            let sc = scroll.filter(|_| kind == Kind::Current);
            let (title, m1) = fit(&e.title, w[3], sc);
            let (artist, m2) = fit(&e.artist, w[4], sc);
            moving |= m1 || m2;
            let (mark, number) = match kind {
                Kind::Current => ("▶", n.map(|n| format!("{:>3}", n + 1)).unwrap_or_default()),
                Kind::Next => (marked, String::new()),
                _ => ("", n.map(|n| format!("{:>3}", n + 1)).unwrap_or_default()),
            };
            let row = Row::new(vec![
                Cell::from(mark),
                Cell::from(number),
                Cell::from(track_icon(self.g(), &e.path)).fg(t.dim),
                Cell::from(title),
                Cell::from(artist),
                Cell::from(mmss(e.secs())),
            ]);
            match kind {
                Kind::Current => row.fg(t.playing).bold(),
                Kind::Played => row.fg(t.dim),
                Kind::Next => row.fg(t.accent),
                Kind::Later => {
                    let mut style = stripe(t, i);
                    if let Some(c) = wide.then(|| crate::ui::visualizer::fade(t.dim, t.fg, 1.0 - depth_of(i))).flatten() {
                        style = style.fg(c);
                    }
                    row.style(style)
                }
            }
        }).collect();
        self.animating |= moving;
        let table = Table::new(rows, cols).column_spacing(1);
        frame.render_widget(table, body);
    }
}

/// A track's title line, as under the art: the title in bold, then its
/// artist and album in `meta`. Left out what's empty (online songs have no
/// album).
pub(crate) fn track_title_line(e: &Entry, meta: Color) -> Line<'static> {
    let rest: String = [e.artist.as_str(), e.album.as_str()]
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| format!(" - {s}"))
        .collect();
    Line::from(vec![Span::from(e.title.clone()).bold(), Span::from(rest).fg(meta)])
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
