//! The tabletop radio in the Radio tab, and in Now Playing in the album
//! art's place while a station plays:
//!
//! ```text
//!            ·)))          ← signal waves, growing while it plays
//!           ╱
//!          ╱
//! ╭───────╱──────────────────────╮
//! │ ┌──────────────────────────┐ │
//! │ │ 88  92  96  100 104  108 │ │
//! │ │ ╵╵╵╵╵╵╵╵╵╵╵┃╵╵╵╵╵╵╵╵╵╵╵╵ │ │  ← needle: one spot per station
//! │ │ Radio Autentica Cali     │ │  ← dial window: the station
//! │ └──────────────────────────┘ │
//! │ ▓▒░▓▒░▓▒░▓▒░▓▒░▓   ╭─╮  ╭─╮  │  ← speaker grille: lights up with
//! │ ░▓▒░▓▒░▓▒░▓▒░▓▒░   ╰─╯  ╰─╯  │    the spectrum analyzer's bars
//! ╰─┬──────────────────────────┬─╯
//! ```

use ratatui::{
    style::{Color, Style},
    text::{Line, Span},
};

use crate::ui::theme::Theme;

pub const WIDTH: u16 = 32;
pub const HEIGHT: u16 = 12;
/// Rows that are the antenna, dropped first when there's no room.
const ANTENNA_ROWS: u16 = 3;
/// Characters across the dial window.
const DIAL: usize = 24;
/// Columns of the speaker grille, one per analyzer bar.
pub const GRILLE: usize = 16;

/// Red for "recording", the same in every theme.
pub const REC_RED: Color = Color::Rgb(0xE0, 0x40, 0x40);

/// What to draw this frame.
pub struct Scene<'a> {
    /// In the dial window; None shows the dial empty.
    pub station: Option<&'a str>,
    /// How far the name has slid left, when it's too long to fit.
    pub scroll: usize,
    /// Needle position, 0.0 (left) to 1.0 (right).
    pub needle: f32,
    /// Grille levels 0..1, `GRILLE` of them; empty when silent.
    pub levels: &'a [f32],
    /// How many `)` the antenna sends out, 0 to 3.
    pub waves: usize,
    /// Playing (or tuning in): lit up rather than dim.
    pub on: bool,
    pub recording: bool,
}

/// Chars the station name gets in the dial window.
pub fn name_width(recording: bool) -> usize {
    if recording { DIAL - 5 } else { DIAL }
}

/// The radio, `rows` tall at most: the antenna goes when it's short.
pub fn lines(t: &Theme, s: &Scene) -> Vec<Line<'static>> {
    let body = Style::new().fg(t.muted);
    let frame = Style::new().fg(t.border);
    let dim = Style::new().fg(t.dim);
    let lit = Style::new().fg(t.accent);
    let sp = |text: String, style: Style| Span::styled(text, style);

    let mut out = Vec::with_capacity(HEIGHT as usize);
    // Antenna, with its waves.
    let waves = ")".repeat(s.waves.min(3));
    out.push(Line::from(vec![
        sp(" ".repeat(11), body),
        sp("·".into(), if s.on { lit } else { dim }),
        sp(waves, lit.bold()),
    ]));
    out.push(Line::from(sp(format!("{}╱", " ".repeat(10)), body)));
    out.push(Line::from(sp(format!("{}╱", " ".repeat(9)), body)));
    out.push(Line::from(sp(
        format!("╭{}╱{}╮", "─".repeat(7), "─".repeat(22)),
        body,
    )));

    // The dial window.
    let window = |inner: Vec<Span<'static>>| {
        let mut v = vec![sp("│ ".into(), body), sp("│ ".into(), frame)];
        v.extend(inner);
        v.push(sp(" │".into(), frame));
        v.push(sp(" │".into(), body));
        Line::from(v)
    };
    out.push(Line::from(vec![
        sp("│ ".into(), body),
        sp(format!("┌{}┐", "─".repeat(DIAL + 2)), frame),
        sp(" │".into(), body),
    ]));
    out.push(window(vec![sp("88  92  96  100 104  108".into(), dim)]));
    let at = (s.needle.clamp(0.0, 1.0) * (DIAL - 1) as f32).round() as usize;
    let needle_style = if s.on {
        Style::new().fg(t.playing).bold()
    } else {
        body
    };
    out.push(window(vec![
        sp("╵".repeat(at), dim),
        sp("┃".into(), needle_style),
        sp("╵".repeat(DIAL - 1 - at), dim),
    ]));
    let w = name_width(s.recording);
    let name: String = s
        .station
        .unwrap_or("")
        .chars()
        .skip(s.scroll)
        .take(w)
        .collect();
    let pad = w - name.chars().count();
    let mut row = vec![
        sp(
            name,
            if s.on {
                Style::new().fg(t.fg).bold()
            } else {
                dim
            },
        ),
        sp(" ".repeat(pad), dim),
    ];
    if s.recording {
        row.push(sp(" ●REC".into(), Style::new().fg(REC_RED).bold()));
    }
    out.push(window(row));
    out.push(Line::from(vec![
        sp("│ ".into(), body),
        sp(format!("└{}┘", "─".repeat(DIAL + 2)), frame),
        sp(" │".into(), body),
    ]));

    // Speaker grille and the two knobs.
    for (r, knobs) in [(0, "   ╭─╮  ╭─╮  │"), (1, "   ╰─╯  ╰─╯  │")] {
        let mut v = vec![sp("│ ".into(), body)];
        v.extend((0..GRILLE).map(|c| grille_cell(t, s.levels.get(c).copied(), r, c)));
        v.push(sp(knobs.into(), body));
        out.push(Line::from(v));
    }
    out.push(Line::from(sp(
        format!("╰─┬{}┬─╯", "─".repeat(DIAL + 2)),
        body,
    )));
    out
}

/// Whether the radio fits, with its antenna or without it.
pub fn fits(width: u16, rows: u16) -> bool {
    width >= WIDTH && rows + ANTENNA_ROWS >= HEIGHT
}

/// Drop the antenna (top rows) to fit `rows`.
pub fn fit(mut lines: Vec<Line<'static>>, rows: u16) -> Vec<Line<'static>> {
    let cut = HEIGHT.saturating_sub(rows).min(ANTENNA_ROWS) as usize;
    lines.drain(..cut);
    lines
}

/// One cell of the grille. Silent: the cloth pattern, dim. Playing: the
/// bottom row lights at low levels, the top row only when it's loud.
fn grille_cell(t: &Theme, level: Option<f32>, row: usize, col: usize) -> Span<'static> {
    const SHADES: [&str; 3] = ["░", "▒", "▓"];
    let Some(l) = level else {
        // The weave: ▓▒░ repeating, shifted one per row.
        let i = (col + 2 * row) % 3;
        return Span::styled(SHADES[2 - i], Style::new().fg(t.dim));
    };
    let l = if row == 0 {
        (l - 0.35) / 0.65
    } else {
        l / 0.65
    };
    match l {
        l if l > 0.66 => Span::styled(SHADES[2], Style::new().fg(t.volume).bold()),
        l if l > 0.2 => Span::styled(SHADES[1], Style::new().fg(t.volume)),
        _ => Span::styled(SHADES[0], Style::new().fg(t.dim)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::THEMES;

    #[test]
    fn every_row_is_the_same_width() {
        for recording in [false, true] {
            let levels = [0.5; GRILLE];
            let s = Scene {
                station: Some("A very long station name that won't fit"),
                scroll: 3,
                needle: 0.4,
                levels: &levels,
                waves: 3,
                on: true,
                recording,
            };
            let lines = lines(&THEMES[0], &s);
            assert_eq!(lines.len(), HEIGHT as usize);
            for l in &lines[ANTENNA_ROWS as usize..] {
                assert_eq!(l.width(), WIDTH as usize, "{l:?}");
            }
        }
    }
}
