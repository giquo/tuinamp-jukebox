use crate::app::*;

use crate::ui::glyphs::Glyphs;
use crate::ui::theme::Theme;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Margin, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Paragraph, TableState, Wrap},
};

/// The line showing a Youtube tab filter: being typed (with a cursor),
/// or kept (Esc clears it).
pub(crate) fn filter_line(t: &Theme, filter: &str, typing: bool) -> Vec<Span<'static>> {
    if typing {
        vec![
            Span::from(t!(" FILTER ")).bg(t.search).fg(t.on_accent).bold(),
            Span::from(" /").fg(t.search).bold(),
            Span::from(filter.to_string()).fg(t.fg).bold(),
            Span::from("█").fg(t.search),
        ]
    } else {
        vec![
            Span::from(format!(" /{} ", filter)).fg(t.search).bold(),
            Span::from(t!(" Esc clears")).fg(t.dim),
        ]
    }
}

/// A line of text being typed, with a cursor (counted in chars).
#[derive(Default)]
pub(crate) struct Field {
    pub(crate) text: String,
    pub(crate) cursor: usize,
}

impl Field {
    pub(crate) fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            cursor: text.chars().count(),
        }
    }

    /// Byte offset of char `i`, for editing the String.
    pub(crate) fn byte(&self, i: usize) -> usize {
        self.text.char_indices().nth(i).map_or(self.text.len(), |(b, _)| b)
    }

    /// The usual editing keys of a one-line field: letters, Backspace,
    /// Delete, the arrows, Home / End, Ctrl+a / e / u.
    pub(crate) fn edit(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let len = self.text.chars().count();
        match key.code {
            KeyCode::Char('u') if ctrl => *self = Field::default(),
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = len,
            KeyCode::Char(c) if !ctrl => self.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(len),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            _ => {}
        }
    }

    pub(crate) fn insert(&mut self, s: &str) {
        // A pasted line break would end up in the file; keep it one line.
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        let at = self.byte(self.cursor);
        self.text.insert_str(at, &s);
        self.cursor += s.chars().count();
    }

    pub(crate) fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            let at = self.byte(self.cursor);
            self.text.remove(at);
        }
    }

    pub(crate) fn delete(&mut self) {
        if self.cursor < self.text.chars().count() {
            let at = self.byte(self.cursor);
            self.text.remove(at);
        }
    }
}

/// Move a table's selection by `delta`, clamped to `0..len`.
pub(crate) fn move_table(state: &mut TableState, len: usize, delta: isize) {
    if len == 0 {
        return;
    }
    let cur = state.selected().unwrap_or(0) as isize;
    state.select(Some((cur + delta).clamp(0, len as isize - 1) as usize));
}

/// Darken everything drawn so far, so an open dialog stands out (like the
/// dark overlay behind a modal on a web page). Colors the theme gives as
/// RGB are mixed toward black, with text also faded into its background;
/// the Terminal theme's named colors can't be mixed, so they get the
/// terminal's DIM attribute instead.
pub(crate) fn dim_backdrop(t: &Theme, frame: &mut Frame) {
    // How much darker, and how far text fades into its background, in %.
    const DARKEN: u16 = 45;
    const FADE: u16 = 40;
    let mix = |a: (u8, u8, u8), b: (u8, u8, u8), pct: u16| {
        let m = |x: u8, y: u8| ((x as u16 * (100 - pct) + y as u16 * pct) / 100) as u8;
        (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
    };
    let rgb = |c: Color| match c {
        Color::Rgb(r, g, b) => Some((r, g, b)),
        _ => None,
    };
    let black = (0, 0, 0);
    let area = frame.area();
    let buf = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buf[(x, y)];
            // Reset means "the theme's default", which `draw` painted.
            let fg = if cell.fg == Color::Reset { t.fg } else { cell.fg };
            let bg = if cell.bg == Color::Reset { t.bg } else { cell.bg };
            match (rgb(fg), rgb(bg)) {
                (Some(f), Some(b)) => {
                    let (r, g, bl) = mix(mix(f, b, FADE), black, DARKEN);
                    cell.fg = Color::Rgb(r, g, bl);
                    let (r, g, bl) = mix(b, black, DARKEN);
                    cell.bg = Color::Rgb(r, g, bl);
                }
                (None, Some(b)) => {
                    let (r, g, bl) = mix(b, black, DARKEN);
                    cell.bg = Color::Rgb(r, g, bl);
                    cell.modifier.insert(Modifier::DIM);
                }
                _ => {
                    cell.modifier.insert(Modifier::DIM);
                }
            }
        }
    }
}

/// Where the Player's centered title is, in its row, for taps.
pub(crate) fn title_hit(row: Rect) -> Rect {
    let width = (Span::raw(t!("Tuinamp Jukebox")).width() as u16).min(row.width);
    Rect { x: row.x + (row.width - width) / 2, width, ..row }
}

pub(crate) fn panel<'a>(t: &Theme, title: &'a str, focused: bool) -> Block<'a> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if focused { t.accent } else { t.border }))
        .title(title)
}

/// Draws a panel and returns the area for its content.
///
/// Most themes draw it without a border: a block of `bg` (`panel_focus`
/// with focus) over the darker `base`. If another panel follows to the
/// right or below, inside `bounds`, its last column or row stays free so
/// `base` shows between the two. The content keeps a column of margin on
/// each side, where the border used to be.
///
/// The Terminal theme can't mix colors, so it keeps the borders: `block`
/// is drawn as it is (a `panel`, maybe recolored or thick for a search).
pub(crate) fn draw_panel(t: &Theme, frame: &mut Frame, area: Rect, bounds: Rect, focused: bool, block: Block) -> Rect {
    let Some(_) = t.base else {
        let inner = block.inner(area);
        frame.render_widget(block, area);
        return inner;
    };
    let mut r = area;
    if r.right() < bounds.right() && r.width > 1 {
        r.width -= 1;
    }
    if r.bottom() < bounds.bottom() && r.height > 1 {
        r.height -= 1;
    }
    frame
        .buffer_mut()
        .set_style(r, Style::new().bg(if focused { t.panel_focus } else { t.bg }));
    r.inner(Margin::new(1, 0))
}

/// A dialog's box: rounded borders, or, without them, blank borders on the
/// `overlay` color, so the title and hints keep their rows and every
/// dialog its layout.
pub(crate) fn dialog_box<'a>(t: &Theme, title: impl Into<Line<'a>>) -> Block<'a> {
    let block = Block::bordered().title(title);
    match t.base {
        None => block
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(t.accent))
            .style(Style::new().bg(t.bg).fg(t.fg)),
        Some(_) => block
            .border_set(ratatui::symbols::border::EMPTY)
            .title_style(Style::new().fg(t.accent).bold())
            .style(Style::new().bg(t.overlay).fg(t.fg)),
    }
}

/// "X/Y" for a pane title: selected entry X of Y. In the artist and album
/// panes row 0 is "All", so the real entries are 1..=Y and All shows as 0.
pub(crate) fn position(x: usize, y: usize) -> String {
    format!("{x}/{y}")
}

/// Draws a panel (see `draw_panel`) with `title` in bold on its first
/// row (and `right` dimmed on the same row's right edge) and a blank row
/// under it, and returns the area left for the pane's content. Without
/// borders the title is what shows focus, so it fades without it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn titled_pane(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    bounds: Rect,
    focused: bool,
    block: Block,
    title: &str,
    right: &str,
) -> Rect {
    let inner = draw_panel(t, frame, area, bounds, focused, block);
    let title_color = if focused || t.base.is_none() { t.title } else { t.muted };
    let [head, _, body] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    // Style the spans, not the lines: a Line's own style covers its whole
    // row, so the second one would recolor the first.
    frame.render_widget(Line::from(format!(" {title}").fg(title_color).bold()), head);
    frame.render_widget(Line::from(format!("{right} ").fg(t.dim)).right_aligned(), head);
    body
}

/// A panel under the breadcrumb row, which already names it: no title of
/// its own, only a blank row, so the content gets the line.
pub(crate) fn crumbed_pane(t: &Theme, frame: &mut Frame, area: Rect, bounds: Rect, focused: bool, block: Block) -> Rect {
    let inner = draw_panel(t, frame, area, bounds, focused, block);
    let [_, body] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(inner);
    body
}

/// `title` in bold on the first row of `area` (`right` dimmed at its
/// right edge) and a blank row under it, with no panel behind them: the
/// wide Now Playing's. Returns the area left below.
pub(crate) fn plain_title(t: &Theme, frame: &mut Frame, area: Rect, title: &str, right: &str) -> Rect {
    let [head, _, body] = Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    frame.render_widget(Line::from(format!(" {title}").fg(t.title).bold()), head);
    frame.render_widget(Line::from(format!("{right} ").fg(t.dim)).right_aligned(), head);
    body
}

/// Which rows of a `len`-row list fit in `height`, scrolled so `selected`
/// stays in view. `offset` (the first visible row) is kept between frames,
/// so the list only scrolls when the selection reaches an edge.
///
/// ratatui's `Table` and `List` would do this scrolling themselves, but
/// they need every row built first: with 7,000+ tracks that's tens of MB of
/// `Row`s and `Cell`s thrown away 20 times a second. So we build just the
/// visible slice and render it with a throwaway state (see `slice_state`).
pub(crate) fn visible_rows(
    offset: &mut usize,
    selected: Option<usize>,
    len: usize,
    height: usize,
) -> std::ops::Range<usize> {
    let height = height.max(1);
    if let Some(sel) = selected {
        if sel < *offset {
            *offset = sel;
        } else if sel >= *offset + height {
            *offset = sel + 1 - height;
        }
    }
    // After the list shrinks (a search, a rescan), don't leave the bottom empty.
    *offset = (*offset).min(len.saturating_sub(height));
    *offset..(*offset + height).min(len)
}

/// The selection as an index into the visible slice `rows`.
pub(crate) fn slice_state(selected: Option<usize>, rows: &std::ops::Range<usize>) -> Option<usize> {
    selected.map(|s| s - rows.start)
}

/// Zebra striping: odd rows get the theme's `stripe` background.
/// The selection style is drawn on top, so it still wins.
pub(crate) fn stripe(t: &Theme, i: usize) -> Style {
    if i % 2 == 1 {
        Style::new().bg(t.stripe)
    } else {
        Style::new()
    }
}

/// Selected row style: solid accent when the panel has focus, a subtle
/// background otherwise (so you still see where each panel's cursor is).
pub(crate) fn selection(t: &Theme, focused: bool) -> Style {
    if focused {
        Style::new()
            .bg(t.accent)
            .fg(t.on_accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().bg(t.surface).fg(t.accent)
    }
}

/// Tabs rendered inside a border title: " Playlist │ Manage │ Queue "
/// Tabs drawn like nvim buffers: the selected one is a filled accent chip,
/// the rest plain muted text on the bar.
pub(crate) fn tabs(t: &Theme, names: &[&str], selected: usize, focused: bool) -> Line<'static> {
    // Without borders the selected tab is what shows focus (as a pane's
    // title does), so it loses the accent without it.
    let lit = focused || t.base.is_none();
    let spans = names.iter().enumerate().map(|(i, name)| {
        let s = Span::from(format!(" {name} "));
        if i == selected && lit {
            s.bg(t.accent).fg(t.on_accent).bold()
        } else if i == selected {
            s.bg(t.surface).fg(t.fg).bold()
        } else {
            s.fg(t.muted)
        }
    });
    Line::from(spans.collect::<Vec<_>>())
}

/// Record a hit area for each span of `line` (drawn left-aligned in
/// `area`) that has one in `hits`, matched up in order.
pub(crate) fn line_hits(
    out: &mut Vec<(Rect, Hit)>,
    area: Rect,
    line: &Line,
    hits: impl IntoIterator<Item = Option<Hit>>,
) {
    let mut x = area.x;
    for (span, hit) in line.spans.iter().zip(hits) {
        let width = (span.width() as u16).min(area.right().saturating_sub(x));
        if let Some(hit) = hit {
            out.push((Rect { x, width, ..area }, hit));
        }
        x += width;
    }
}

/// A one-row bar like nvim's tabline or statusline, on the normal
/// background: `left` and `right` hug the edges, `center` sits in the middle.
pub(crate) fn bar(frame: &mut Frame, area: Rect, left: Line, center: Option<Line>, right: Line) {
    frame.render_widget(left, area);
    if let Some(center) = center {
        frame.render_widget(center.centered(), area);
    }
    frame.render_widget(right.right_aligned(), area);
}

/// A borderless "button": glyph with a background highlight.
/// The seek bar as three runs of block characters, `width` cells in total:
///
/// - `█` played: from the start up to `position`
/// - `▒` buffered: downloaded but not played yet (up to `buffered`)
/// - `░` not buffered yet: only shows up for streams
///
/// All three are in seconds; `len` is the whole track. With no length
/// (nothing loaded) the whole bar is empty.
/// The waveform's two rows (top, bottom), one span per cell, drawn in
/// braille like btop's graphs. A braille character is a 2×4 grid of dots,
/// so each cell holds two bars (`cols` has two entries per cell) and the
/// two rows stack to bars 8 dots tall, growing up. Both channels in one:
/// each bar takes the louder side. `played` counts cells.
pub(crate) fn wave_rows(t: &Theme, cols: &[(u8, u8)], played: usize, rows: usize) -> Vec<Vec<Span<'static>>> {
    let cells = cols.len().div_ceil(2);
    let mut out = vec![Vec::with_capacity(cells); rows];
    // 0..=255 to 0..=4 dots a row, at least one so quiet parts still show.
    let dots = rows * 4;
    let height = |c: Option<&(u8, u8)>| c.map_or(0, |&(l, r)| ((l.max(r) as usize * dots + 127) / 255).max(1));
    for (i, pair) in cols.chunks(2).enumerate() {
        let (left, right) = (height(pair.first()), height(pair.get(1)));
        let style = Style::new().fg(if i < played { t.seek } else { t.muted });
        // The bottom row shows a bar's first 4 dots, the one above the
        // next 4, and so on.
        for (k, row) in out.iter_mut().rev().enumerate() {
            let part = |h: usize| h.saturating_sub(k * 4).min(4);
            row.push(Span::styled(braille(part(left), part(right)), style));
        }
    }
    out
}

/// One braille character with two bars, `left` and `right` dots tall
/// (0..=4), growing up from the bottom of the cell.
///
/// Braille lives at U+2800, and each of the 8 dots is one bit of the code
/// point. The bits don't go in reading order (dots 7 and 8, the bottom
/// row, were added last), hence the tables: from the bottom row up.
pub(crate) fn braille(left: usize, right: usize) -> String {
    const LEFT: [u32; 4] = [0x40, 0x04, 0x02, 0x01];
    const RIGHT: [u32; 4] = [0x80, 0x20, 0x10, 0x08];
    let bits: u32 = LEFT[..left].iter().chain(&RIGHT[..right]).sum();
    // Blank braille (U+2800) can draw as a visible square in some fonts,
    // so empty cells are plain spaces.
    if bits == 0 {
        return " ".into();
    }
    char::from_u32(0x2800 + bits).unwrap_or(' ').to_string()
}

pub(crate) fn seek_bar(t: &Theme, width: usize, position: f64, buffered: f64, len: f64) -> [Span<'static>; 3] {
    // Seconds → number of cells, never past the end of the bar.
    let cells = |secs: f64| {
        if len > 0.0 {
            ((secs / len).clamp(0.0, 1.0) * width as f64).round() as usize
        } else {
            0
        }
    };
    let played = cells(position);
    // Playing past what's buffered can't really happen, but `max` keeps the
    // three runs from overlapping if the numbers ever disagree.
    let loaded = cells(buffered).max(played);
    [
        Span::from("█".repeat(played)).fg(t.seek),
        Span::from("▒".repeat(loaded - played)).fg(t.muted),
        Span::from("░".repeat(width - loaded)).fg(t.dim),
    ]
}

pub(crate) fn button(t: &Theme, icon: &str, primary: bool) -> Span<'static> {
    let s = Span::from(format!("  {icon}  "));
    if primary {
        s.bg(t.accent).fg(t.on_accent)
    } else {
        s.bg(t.surface).fg(t.fg)
    }
}

pub(crate) fn toggle(t: &Theme, label: String, on: bool) -> Span<'static> {
    let s = Span::from(format!(" {label} "));
    if on {
        s.fg(t.accent).bold()
    } else {
        s.fg(t.dim)
    }
}

/// Where a track comes from, for the Playlist and Queue: a note for a
/// file of your own, the site's logo for an online song.
pub(crate) fn track_icon(g: &Glyphs, path: &std::path::Path) -> &'static str {
    crate::online::track_of(path).map_or(g.music, |t| g.source(t.source))
}

pub(crate) fn centered_message(t: &Theme, frame: &mut Frame, area: Rect, msg: &str) {
    // Wrapped when the pane is narrow; a row to spare for word breaks.
    let width = area.width.max(1) as usize;
    let len = Span::raw(msg).width();
    let rows = if len <= width { 1 } else { len.div_ceil(width) + 1 };
    let [_, mid, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(rows as u16),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(msg.fg(t.dim)).centered().wrap(Wrap { trim: true }), mid);
}

/// `r` up by `lift` rows, as far as there is room above it in `area`: Larry's hop.
fn lifted(r: Rect, area: Rect, lift: u16) -> Rect {
    let up = lift.min(r.y.saturating_sub(area.y));
    Rect { y: r.y - up, ..r }
}

/// Where the album art goes when there's none: Larry with `eyes`, in a
/// frame the size of the art, or without it where it doesn't fit. Too
/// small for Larry: a dotted box with `icon`.
pub(crate) fn draw_placeholder(t: &Theme, frame: &mut Frame, area: Rect, icon: &str, eyes: &str, lift: u16) {
    let (w, h) = (crate::ui::larry::WIDTH, crate::ui::larry::HEIGHT);
    // Larry in a square box, centered: the biggest that fits (twice as
    // wide as tall, since cells are about twice as tall as wide), as tall
    // as album art would be. Its inside an odd number of columns, so his
    // 11 sit right in the middle; with an even number of rows he sits
    // half a row high, which the eye doesn't catch.
    // (A column short of twice as wide still looks square.)
    let rows = area.height.min(area.width.div_ceil(2));
    let mut cols = rows * 2;
    if cols.is_multiple_of(2) {
        cols = if cols < area.width { cols + 1 } else { cols - 1 };
    }
    if cols >= w + 2 && rows >= h + 2 {
        let [row] = Layout::vertical([Constraint::Length(rows)]).flex(Flex::Center).areas(area);
        let [square] = Layout::horizontal([Constraint::Length(cols)]).flex(Flex::Center).areas(row);
        let square = lifted(square, area, lift);
        let block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(t.dim));
        let inside = block.inner(square);
        frame.render_widget(block, square);
        let [row] = Layout::vertical([Constraint::Length(h)]).flex(Flex::Center).areas(inside);
        let [logo] = Layout::horizontal([Constraint::Length(w)]).flex(Flex::Center).areas(row);
        let lines: Vec<Line> = crate::ui::larry::rows(eyes).into_iter().map(|l| Line::from(l.fg(t.muted))).collect();
        frame.render_widget(Paragraph::new(lines), logo);
        return;
    }
    if area.width >= w && area.height >= h {
        let [row] = Layout::vertical([Constraint::Length(h)]).flex(Flex::Center).areas(area);
        let row = lifted(row, area, lift);
        let [logo] = Layout::horizontal([Constraint::Length(w)]).flex(Flex::Center).areas(row);
        let lines: Vec<Line> = crate::ui::larry::rows(eyes).into_iter().map(|l| Line::from(l.fg(t.muted))).collect();
        frame.render_widget(Paragraph::new(lines), logo);
        return;
    }
    let rows: Vec<Line> = (0..area.height)
        .map(|r| {
            if r == area.height / 2 {
                let side = "░".repeat((area.width as usize).saturating_sub(2) / 2);
                Line::from(format!("{side}{icon} {side}").fg(t.dim))
            } else {
                Line::from("░".repeat(area.width as usize).fg(t.dim))
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(rows), area);
}

/// A text field on one row: `label`, then the text on a `surface`
/// background `width` cells wide, with a block cursor when `focused`.
/// Long text scrolls sideways to keep the cursor in view.
pub(crate) fn field_line(
    t: &Theme,
    label: &str,
    label_width: usize,
    f: &Field,
    focused: bool,
    width: usize,
) -> Line<'static> {
    let start = f.cursor.saturating_sub(width.saturating_sub(1));
    let shown: Vec<char> = f.text.chars().skip(start).take(width).collect();
    let at = f.cursor - start;
    let base = Style::new().bg(t.surface).fg(t.fg);
    let label_color = if focused { t.accent } else { t.muted };
    let mut spans = vec![Span::from(format!("  {label:<label_width$}")).fg(label_color).bold()];
    let text = |cs: &[char]| cs.iter().collect::<String>();
    if focused {
        spans.push(Span::styled(text(&shown[..at.min(shown.len())]), base));
        let cursor: String = shown.get(at).map_or(" ".into(), |c| c.to_string());
        spans.push(Span::styled(cursor, base.bg(t.accent).fg(t.on_accent)));
        let after = shown.get(at + 1..).unwrap_or_default();
        spans.push(Span::styled(text(after), base));
        let used = shown.len().max(at + 1);
        spans.push(Span::styled(" ".repeat(width.saturating_sub(used)), base));
    } else {
        spans.push(Span::styled(text(&shown), base));
        spans.push(Span::styled(" ".repeat(width.saturating_sub(shown.len())), base));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn larry_sits_centered_in_a_square() {
        let t = crate::ui::theme::get(0);
        for (w, h) in [(15, 7), (14, 7), (13, 7), (30, 15), (40, 12), (26, 13), (19, 9), (17, 8), (21, 10)] {
            let area = Rect::new(0, 0, w, h);
            let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
            terminal.draw(|f| draw_placeholder(t, f, area, "♪", crate::ui::larry::EYES_OPEN, 0)).unwrap();
            let buf = terminal.backend().buffer();
            let find = |sym: &str| {
                (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).find(|&(x, y)| buf[(x, y)].symbol() == sym)
            };
            let (bx, by) = find("╭").unwrap_or_else(|| panic!("no box at {w}×{h}"));
            let (ex, ey) = find("╯").unwrap();
            let (cols, rows) = (ex - bx + 1, ey - by + 1);
            // Square: twice as wide as tall, give or take a column.
            assert!(cols.abs_diff(rows * 2) <= 1, "{cols}×{rows} at {w}×{h}");
            // As tall as album art in the same place: the area's height,
            // where it's wide enough.
            assert_eq!(rows, h.min(w.div_ceil(2)), "box height at {w}×{h}");
            // Larry's top-left `_` and bottom row: as far from each side.
            let (lx, ly) = find("_").unwrap();
            let (left, right) = (lx - bx - 1, ex - (lx + crate::ui::larry::WIDTH));
            let (top, bottom) = (ly - by - 1, ey - (ly + crate::ui::larry::HEIGHT));
            assert_eq!(left, right, "sideways at {w}×{h}");
            assert!(top.abs_diff(bottom) <= 1, "up and down at {w}×{h}");
            // And the box in the middle of the area.
            assert!((bx).abs_diff(w - ex - 1) <= 1 && (by).abs_diff(h - ey - 1) <= 1, "box off center at {w}×{h}");
        }
    }

    #[test]
    fn braille_bars_grow_up() {
        assert_eq!(braille(0, 0), " ");
        assert_eq!(braille(1, 0), "⡀"); // bottom-left dot
        assert_eq!(braille(0, 1), "⢀"); // bottom-right dot
        assert_eq!(braille(2, 1), "⣄");
        assert_eq!(braille(4, 4), "⣿");
    }
}
