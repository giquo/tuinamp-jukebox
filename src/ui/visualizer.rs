//! The visualizer beside the album art, in one of several looks (`␣ v`
//! or a click on it goes to the next):
//!
//! - **Bars**: the spectrum (see `spectrum`), with peak caps that stay a
//!   moment above each bar and then drop, like Winamp's.
//! - **Mirror**: the same bars growing up and down from the middle.
//! - **Mirror L/R**: bars lying down, one a row (the lows at the bottom),
//!   growing from the middle out to the left and the right.
//! - **Line**: the spectrum as a line, in braille dots.
//! - **Scope**: the sound wave itself, like an oscilloscope.
//! - **Meter**: how loud it is (RMS), with the latest peak held.
//! - **LED**: bars of lit segments in braille dots, two to a row, in
//!   green, yellow and red zones like a hardware analyzer's, the unlit
//!   ones faint behind.
//! - **Dots**: the same, without the gaps: solid braille bars, a dot row
//!   at a time.
//! - **Lumi**: every bar full height, only as bright as it's loud, over
//!   the theme's colors; frequencies along the bottom if there's room.
//! - **Off**: no sound, only the name, "Tuinamp Jukebox", lit in braille
//!   dots over the dot bars' unlit ones and still; "Tuinamp" when that
//!   doesn't fit, and the unlit dots alone when neither does.
//!
//! The spectrum looks are colored by height, from the theme's `playing`
//! color through `volume` to `search` (green, yellow, orange in most
//! themes), like a hardware player's display.
//!
//! Braille characters are a 2×4 grid of dots each, so a line drawn with
//! them is 2 dots per column wide and 4 per row tall: smooth enough for a
//! wave in a few rows.

use std::time::Instant;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier},
};

use crate::{
    audio::spectrum::{F_MAX, F_MIN},
    ui::theme::Theme,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Bars,
    Mirror,
    MirrorLr,
    Line,
    Scope,
    Meter,
    Led,
    Dots,
    Lumi,
    Off,
}

impl Mode {
    pub const ALL: [Mode; 10] = [
        Mode::Bars,
        Mode::Mirror,
        Mode::MirrorLr,
        Mode::Line,
        Mode::Scope,
        Mode::Meter,
        Mode::Led,
        Mode::Dots,
        Mode::Lumi,
        Mode::Off,
    ];

    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|&m| m == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// As saved in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Bars => "bars",
            Mode::Mirror => "mirror",
            Mode::MirrorLr => "mirror-lr",
            Mode::Line => "line",
            Mode::Scope => "scope",
            Mode::Meter => "meter",
            Mode::Led => "led",
            Mode::Dots => "dots",
            Mode::Lumi => "lumi",
            Mode::Off => "off",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == s)
    }

    /// As told in the status line.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Bars => t!("spectrum bars"),
            Mode::Mirror => t!("mirrored bars"),
            Mode::MirrorLr => t!("bars mirrored left/right"),
            Mode::Line => t!("spectrum line"),
            Mode::Scope => t!("oscilloscope"),
            Mode::Meter => t!("loudness meter"),
            Mode::Led => t!("LED bars"),
            Mode::Dots => t!("dot bars"),
            Mode::Lumi => t!("luminance bars"),
            Mode::Off => t!("off, only the name"),
        }
    }

    /// How many spectrum bars it wants for `width` columns: the line has
    /// two dots per column, Lumi two bars, an LED bar takes two columns
    /// (three dots and a gap), and Mirror L/R has a bar a row. Off wants
    /// none.
    pub fn bars_for(self, width: u16, height: u16) -> usize {
        match self {
            Mode::Off => 0,
            Mode::MirrorLr => height as usize,
            Mode::Line | Mode::Lumi => width as usize * 2,
            Mode::Led | Mode::Dots => width as usize / 2,
            _ => width as usize,
        }
    }
}

/// How long a peak cap stays up before it falls, in seconds.
const PEAK_HOLD: f32 = 0.5;
/// How fast it falls then, in full heights per second (slower than the
/// bars' 1.2, so it's seen dropping onto them).
const PEAK_FALL: f32 = 0.6;
/// The meter's range, in dB below full scale.
const METER_FLOOR_DB: f32 = -48.0;
/// The meter falls this many dB per second (it rises at once).
const METER_FALL_DB: f32 = 24.0;
/// Its peak mark stays this long, then falls this fast.
const METER_PEAK_HOLD: f32 = 1.5;
const METER_PEAK_FALL_DB: f32 = 12.0;

/// What the looks remember between frames.
pub struct Visualizer {
    pub mode: Mode,
    /// Peak caps (0..1), one per bar, and how long each still holds.
    peaks: Vec<f32>,
    hold: Vec<f32>,
    /// The meter's level and peak mark, in dB, and the mark's hold.
    level_db: f32,
    peak_db: f32,
    peak_hold: f32,
    last: Instant,
}

/// The small visualizer's bars (the wide Now Playing's), one an octave
/// or so, and the columns they take with a free one between each.
pub const MINI_BARS: usize = 10;
pub const MINI_WIDTH: u16 = MINI_BARS as u16 * 2 - 1;

/// Eighths of a cell, filled from the bottom.
const LOWER: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
/// Eighths of a cell, filled from the left.
const LEFT: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];

impl Visualizer {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            peaks: Vec::new(),
            hold: Vec::new(),
            level_db: METER_FLOOR_DB,
            peak_db: METER_FLOOR_DB,
            peak_hold: 0.0,
            last: Instant::now(),
        }
    }

    /// Draw in `area`: `bars` are the spectrum (0..1, as many as
    /// `Mode::bars_for` asked), `samples` the newest mono sound (empty
    /// when nothing plays). Returns whether something is still moving
    /// (a peak falling), so the next frame is needed.
    pub fn draw(&mut self, t: &Theme, buf: &mut Buffer, area: Rect, bars: &[f32], samples: &[f32]) -> bool {
        let dt = self.last.elapsed().as_secs_f32().min(0.25);
        self.last = Instant::now();
        if area.width == 0 || area.height == 0 {
            return false;
        }
        if self.mode == Mode::Off {
            self.draw_off(t, buf, area);
            return false;
        }
        let moving = self.update_peaks(bars, dt) | self.update_meter(samples, dt);
        match self.mode {
            Mode::Bars => self.draw_bars(t, buf, area, bars),
            Mode::Mirror => self.draw_mirror(t, buf, area, bars),
            Mode::MirrorLr => self.draw_mirror_lr(t, buf, area, bars),
            Mode::Line => draw_line(t, buf, area, bars),
            Mode::Scope => draw_scope(t, buf, area, samples),
            Mode::Meter => self.draw_meter(t, buf, area),
            // Segments on dot rows 2 and 4 (the others are the gaps), or
            // on all four.
            Mode::Led => self.draw_dot_bars(t, buf, area, bars, &[1, 3]),
            Mode::Dots => self.draw_dot_bars(t, buf, area, bars, &[0, 1, 2, 3]),
            Mode::Lumi => draw_lumi(t, buf, area, bars),
            Mode::Off => {}
        }
        moving
    }

    /// The small visualizer in `area`: `bars` (MINI_BARS of them) a column
    /// each with a free one between, whatever look is chosen. Returns
    /// whether a peak is still falling.
    pub fn draw_mini(&mut self, t: &Theme, buf: &mut Buffer, area: Rect, bars: &[f32]) -> bool {
        let dt = self.last.elapsed().as_secs_f32().min(0.25);
        self.last = Instant::now();
        if area.height == 0 {
            return false;
        }
        let moving = self.update_peaks(bars, dt);
        for (i, (&v, &peak)) in bars.iter().zip(&self.peaks).enumerate() {
            bar_column(t, buf, area, area.x + 2 * i as u16, v, peak);
        }
        moving
    }

    /// Peaks jump up with their bar, hold, then fall.
    fn update_peaks(&mut self, bars: &[f32], dt: f32) -> bool {
        self.peaks.resize(bars.len(), 0.0);
        self.hold.resize(bars.len(), 0.0);
        for ((peak, hold), &bar) in self.peaks.iter_mut().zip(&mut self.hold).zip(bars) {
            if bar >= *peak {
                *peak = bar;
                *hold = PEAK_HOLD;
            } else if *hold > 0.0 {
                *hold -= dt;
            } else {
                *peak = (*peak - PEAK_FALL * dt).max(bar);
            }
        }
        self.peaks.iter().any(|&p| p > 0.0)
    }

    /// The meter: loudness of the newest samples, rising at once and
    /// falling slowly; the peak mark held a moment.
    fn update_meter(&mut self, samples: &[f32], dt: f32) -> bool {
        let (rms, peak) = if samples.is_empty() {
            (METER_FLOOR_DB, METER_FLOOR_DB)
        } else {
            let sq = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
            let pk = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            (to_db(sq.sqrt()), to_db(pk))
        };
        self.level_db = if rms > self.level_db { rms } else { (self.level_db - METER_FALL_DB * dt).max(rms) };
        if peak >= self.peak_db {
            self.peak_db = peak;
            self.peak_hold = METER_PEAK_HOLD;
        } else if self.peak_hold > 0.0 {
            self.peak_hold -= dt;
        } else {
            self.peak_db = (self.peak_db - METER_PEAK_FALL_DB * dt).max(peak);
        }
        self.level_db > METER_FLOOR_DB || self.peak_db > METER_FLOOR_DB
    }

    fn draw_bars(&self, t: &Theme, buf: &mut Buffer, area: Rect, bars: &[f32]) {
        for (i, (&v, &peak)) in bars.iter().zip(&self.peaks).enumerate().take(area.width as usize) {
            bar_column(t, buf, area, area.x + i as u16, v, peak);
        }
    }

    /// Bars lying down, a row each, the lows at the bottom: from the
    /// middle out to the right, and the same to the left. With an odd
    /// width the middle column is both sides' root.
    fn draw_mirror_lr(&self, t: &Theme, buf: &mut Buffer, area: Rect, bars: &[f32]) {
        let width = area.width as usize;
        let half = width.div_ceil(2);
        // The columns just left and right of the middle.
        let left_base = area.x + (width.saturating_sub(1) / 2) as u16;
        let right_base = area.x + (width / 2) as u16;
        for (i, (&v, &peak)) in bars.iter().zip(&self.peaks).enumerate().take(area.height as usize) {
            let y = area.bottom() - 1 - i as u16;
            let h = eighths(v, half);
            for c in 0..half {
                let fill = h.saturating_sub(c * 8).min(8);
                if fill == 0 {
                    break;
                }
                let color = gradient(t, (c as f32 + 0.5) / half as f32);
                put(buf, right_base + c as u16, y, LEFT[fill], color);
                // Leftward: the same block, mirrored (drawn reversed).
                let x = left_base - c as u16;
                if fill == 8 {
                    put(buf, x, y, '█', color);
                } else {
                    put(buf, x, y, LEFT[8 - fill], color);
                    buf[(x, y)].set_bg(t.bg).modifier.insert(Modifier::REVERSED);
                }
            }
            // The peak: a thin mark on each side, past the bar.
            let p = eighths(peak, half);
            let c = p / 8;
            if p > h && c >= h.div_ceil(8) && c < half {
                put(buf, right_base + c as u16, y, '▏', t.fg);
                put(buf, left_base - c as u16, y, '▕', t.fg);
            }
        }
    }

    /// Bars up from the middle and the same down. With an odd number of
    /// rows, the middle one is the bars' common root.
    fn draw_mirror(&self, t: &Theme, buf: &mut Buffer, area: Rect, bars: &[f32]) {
        let rows = area.height as usize;
        let half = rows / 2;
        let middle = rows % 2 == 1;
        if half == 0 {
            return self.draw_bars(t, buf, area, bars);
        }
        // The rows just above and below the middle.
        let up_base = area.y + half as u16 - 1;
        let down_base = area.y + half as u16 + u16::from(middle);
        for (i, (&v, &peak)) in bars.iter().zip(&self.peaks).enumerate().take(area.width as usize) {
            let x = area.x + i as u16;
            if middle {
                let (c, color) = if v > 0.02 { ('█', gradient(t, 0.0)) } else { ('─', t.dim) };
                put(buf, x, area.y + half as u16, c, color);
            }
            let h = eighths(v, half);
            for r in 0..half {
                let fill = h.saturating_sub(r * 8).min(8);
                if fill == 0 {
                    continue;
                }
                let color = gradient(t, (r as f32 + 0.5) / half as f32);
                put(buf, x, up_base - r as u16, LOWER[fill], color);
                // Downward: the same block, upside down (drawn reversed).
                let y = down_base + r as u16;
                if fill == 8 {
                    put(buf, x, y, '█', color);
                } else {
                    put(buf, x, y, LOWER[8 - fill], color);
                    buf[(x, y)].set_bg(t.bg).modifier.insert(Modifier::REVERSED);
                }
            }
            if let Some((r, c)) = cap(h, eighths(peak, half), half) {
                put(buf, x, up_base - r as u16, c, t.fg);
                put(buf, x, down_base + r as u16, if c == '▁' { '▔' } else { '▁' }, t.fg);
            }
        }
    }

    /// Bars of segments in braille, lit from the bottom: one on each of
    /// `dot_rows` (the braille dot rows, 0 the top), so `[1, 3]` makes LED
    /// segments with gaps and `[0, 1, 2, 3]` solid bars. Three dots wide
    /// and a dot apart, so a bar takes two columns. A row of text has one
    /// color, so where a bar's top shares a row with unlit segments, those
    /// aren't drawn.
    fn draw_dot_bars(&self, t: &Theme, buf: &mut Buffer, area: Rect, bars: &[f32], dot_rows: &[usize]) {
        let rows = area.height as usize;
        let per = dot_rows.len();
        let segments = rows * per;
        let n = bars.len().min(area.width as usize / 2);
        let left = area.x + (area.width - (n * 2) as u16) / 2;
        for (i, (&v, &peak)) in bars.iter().zip(&self.peaks).enumerate().take(n) {
            let lit = (v.clamp(0.0, 1.0) * segments as f32).round() as usize;
            let top = (peak.clamp(0.0, 1.0) * segments as f32).round() as usize;
            let on = |k: usize| k < lit || (k + 1 == top && top > lit);
            for row in 0..rows {
                // This row's segments, counted from the bottom, with their
                // dot rows; the top one first.
                let bottom = (rows - 1 - row) * per;
                let here: Vec<(usize, usize)> = dot_rows.iter().enumerate().map(|(j, &d)| (bottom + per - 1 - j, d)).collect();
                let lit_here: Vec<_> = here.iter().copied().filter(|&(k, _)| on(k)).collect();
                let (shown, color) = match lit_here.first() {
                    // The row's color is its top lit segment's zone.
                    Some(&(k, _)) => (lit_here, led_zone(t, (k as f32 + 0.5) / segments as f32)),
                    None => (here, t.border),
                };
                let (full, half) = shown.iter().fold((0u8, 0u8), |(f, h), &(_, d)| {
                    let (l, r) = DOTS[d];
                    (f | l | r, h | l)
                });
                let (x, y) = (left + (i * 2) as u16, area.y + row as u16);
                // Three dots wide: both halves of the first column, the
                // left half of the second; its right half is the gap.
                put(buf, x, y, braille(full), color);
                put(buf, x + 1, y, braille(half), color);
            }
        }
    }

    /// Off: the dot bars, all unlit, and over them the name in braille
    /// dots, as big as fits (a whole number of times the font), centered.
    /// A cell has one color, so where a letter's dots are, the unlit ones
    /// aren't drawn.
    fn draw_off(&mut self, t: &Theme, buf: &mut Buffer, area: Rect) {
        self.peaks.clear();
        let unlit = vec![0.0; area.width as usize / 2];
        self.peaks.resize(unlit.len(), 0.0);
        self.draw_dot_bars(t, buf, area, &unlit, &[0, 1, 2, 3]);
        let mut dots = Braille::new(area);
        let Some((text, scale)) = name_fits(dots.width(), dots.height()) else {
            return;
        };
        let (w, h) = (text_width(text) * scale, FONT_ROWS * scale);
        let (left, top) = ((dots.width() - w) / 2, (dots.height() - h) / 2);
        let mut x = left;
        for c in text.chars() {
            let rows = glyph(c);
            for (r, row) in rows.iter().enumerate() {
                for (k, b) in row.bytes().enumerate() {
                    if b == b'#' {
                        for dy in 0..scale {
                            for dx in 0..scale {
                                dots.set(x + k * scale + dx, top + r * scale + dy);
                            }
                        }
                    }
                }
            }
            x += (rows[0].len() + 1) * scale;
        }
        dots.render(buf, |_, _| t.accent);
    }

    /// A horizontal bar of the loudness, two rows thick, with the peak
    /// mark, the numbers above and a dB scale below.
    fn draw_meter(&self, t: &Theme, buf: &mut Buffer, area: Rect) {
        let w = area.width as usize;
        let pos = |db: f32| ((db - METER_FLOOR_DB) / -METER_FLOOR_DB).clamp(0.0, 1.0);
        // Rows: numbers, bar, bar, scale (centered in the area).
        let top = area.y + area.height.saturating_sub(4) / 2;
        let bar_rows: Vec<u16> = (1..3).map(|r| top + r).filter(|&y| y < area.bottom()).collect();
        let fill = (pos(self.level_db) * (w * 8) as f32).round() as usize;
        for x in 0..w {
            let f = fill.saturating_sub(x * 8).min(8);
            let color = gradient(t, (x as f32 + 0.5) / w as f32);
            for &y in &bar_rows {
                if f > 0 {
                    put(buf, area.x + x as u16, y, LEFT[f], color);
                } else {
                    put(buf, area.x + x as u16, y, '·', t.dim);
                }
            }
        }
        if self.peak_db > METER_FLOOR_DB {
            let x = ((pos(self.peak_db) * w as f32) as usize).min(w - 1);
            for &y in &bar_rows {
                put(buf, area.x + x as u16, y, '▕', t.fg);
            }
        }
        let shown = |db: f32| if db <= METER_FLOOR_DB { "-∞".to_string() } else { format!("{db:.0}") };
        let numbers = t!("RMS {rms} dB  peak {peak} dB", rms = shown(self.level_db), peak = shown(self.peak_db));
        write(buf, area.x, top, &numbers, area.width, t.muted);
        // The scale: where -40, -20, … fall, if there's room for them.
        if let Some(y) = (top + 3 < area.bottom()).then_some(top + 3) {
            let mut free = 0;
            for db in [-48.0, -36.0, -24.0, -12.0, -6.0, -3.0, 0.0] {
                let label = format!("{db:.0}");
                let x = (pos(db) * (w - 1) as f32).round() as usize;
                let x = x.saturating_sub(label.len() - 1).min(w.saturating_sub(label.len()));
                if x >= free {
                    write(buf, area.x + x as u16, y, &label, area.width - x as u16, t.dim);
                    free = x + label.len() + 1;
                }
            }
        }
    }
}

/// Off's font: 8 dots tall (two rows of braille), capitals 7, and the
/// descender of `p` under them.
const FONT_ROWS: usize = 8;
const FONT: [(char, [&str; FONT_ROWS]); 14] = [
    ('T', ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#..", "....."]),
    ('i', [".#.", "...", "##.", ".#.", ".#.", ".#.", "###", "..."]),
    ('n', [".....", ".....", "####.", "#...#", "#...#", "#...#", "#...#", "....."]),
    ('a', [".....", ".....", ".###.", "....#", ".####", "#...#", ".####", "....."]),
    ('m', [".....", ".....", "##.#.", "#.#.#", "#.#.#", "#.#.#", "#.#.#", "....."]),
    ('p', [".....", ".....", "####.", "#...#", "#...#", "#...#", "####.", "#...."]),
    ('J', ["..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##..", "....."]),
    ('u', [".....", ".....", "#...#", "#...#", "#...#", "#..##", ".##.#", "....."]),
    ('k', ["#...", "#...", "#..#", "#.#.", "##..", "#.#.", "#..#", "...."]),
    ('e', [".....", ".....", ".###.", "#...#", "#####", "#....", ".###.", "....."]),
    ('b', ["#....", "#....", "####.", "#...#", "#...#", "#...#", "####.", "....."]),
    ('o', [".....", ".....", ".###.", "#...#", "#...#", "#...#", ".###.", "....."]),
    ('x', [".....", ".....", "#...#", ".#.#.", "..#..", ".#.#.", "#...#", "....."]),
    (' ', ["...", "...", "...", "...", "...", "...", "...", "..."]),
];

fn glyph(c: char) -> &'static [&'static str; FONT_ROWS] {
    &FONT.iter().find(|(k, _)| *k == c).unwrap_or(&FONT[FONT.len() - 1]).1
}

/// How many dots wide `text` is in Off's font, a dot between letters.
fn text_width(text: &str) -> usize {
    text.chars().map(|c| glyph(c)[0].len() + 1).sum::<usize>().saturating_sub(1)
}

/// What Off writes in `w` × `h` dots, and how many times the font's size:
/// the whole name if it fits, else "Tuinamp", else nothing. A dot left
/// free all round, so it doesn't touch the edges.
fn name_fits(w: usize, h: usize) -> Option<(&'static str, usize)> {
    ["Tuinamp Jukebox", "Tuinamp"].into_iter().find_map(|text| {
        let scale = ((w.saturating_sub(2)) / text_width(text)).min(h.saturating_sub(2) / FONT_ROWS).min(3);
        (scale > 0).then_some((text, scale))
    })
}

/// An LED's color by its height (0 bottom .. 1 top): the theme's green-ish
/// `playing`, then `volume`, then `search` at the top, in zones.
fn led_zone(t: &Theme, f: f32) -> Color {
    if f < 0.6 {
        t.playing
    } else if f < 0.85 {
        t.volume
    } else {
        t.search
    }
}

/// Luminance bars: two per column (`▌`, its left half in the text color,
/// the right in the background's), each full height in the theme's
/// gradient, faded toward the background the quieter it is. Below, the
/// frequencies, if there are rows enough. The Terminal theme's colors
/// can't be faded: there it's one bar per column, in shades (`░▒▓█`).
fn draw_lumi(t: &Theme, buf: &mut Buffer, area: Rect, bars: &[f32]) {
    let labels = area.height >= 4;
    let rows = area.height - u16::from(labels);
    // Quiet bars stay faintly there; the curve keeps the middle dimmer.
    let bright = |v: f32| 0.08 + 0.92 * v.clamp(0.0, 1.0).powf(1.4);
    let bar = |i: usize| bars.get(i).copied().unwrap_or(0.0);
    for c in 0..area.width {
        let (a, b) = (bar(c as usize * 2), bar(c as usize * 2 + 1));
        for r in 0..rows {
            let base = gradient(t, 1.0 - (r as f32 + 0.5) / rows as f32);
            let (x, y) = (area.x + c, area.y + r);
            match (fade(t.bg, base, bright(a)), fade(t.bg, base, bright(b))) {
                (Some(left), Some(right)) => {
                    put(buf, x, y, '▌', left);
                    buf[(x, y)].set_bg(right);
                }
                _ => {
                    let shade = [' ', '░', '▒', '▓', '█'][((a.max(b) * 4.0).round() as usize).min(4)];
                    put(buf, x, y, shade, base);
                }
            }
        }
    }
    if labels {
        let y = area.bottom() - 1;
        let w = area.width as usize;
        let octaves = (F_MAX / F_MIN).log2();
        let mut free = 0;
        for (hz, label) in [
            (63.0, "63"),
            (125.0, "125"),
            (250.0, "250"),
            (500.0, "500"),
            (1000.0, "1k"),
            (2000.0, "2k"),
            (4000.0, "4k"),
            (8000.0, "8k"),
            (16000.0, "16k"),
        ] {
            let at = ((hz / F_MIN).log2() / octaves * w as f32) as usize;
            let x = at.saturating_sub(label.len() / 2).min(w.saturating_sub(label.len()));
            if x >= free {
                write(buf, area.x + x as u16, y, label, (w - x) as u16, t.dim);
                free = x + label.len() + 1;
            }
        }
    }
}

/// `color` faded toward the background `bg`: all of it at `k` 1, none at
/// 0. None if either isn't RGB (the Terminal theme).
pub(crate) fn fade(bg: Color, color: Color, k: f32) -> Option<Color> {
    match (bg, color) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
            Some(Color::Rgb(m(r1, r2), m(g1, g2), m(b1, b2)))
        }
        _ => None,
    }
}

/// One spectrum bar `v` high (0..1) in column `x`, up from the bottom of
/// `area`, colored by height, with its peak cap.
fn bar_column(t: &Theme, buf: &mut Buffer, area: Rect, x: u16, v: f32, peak: f32) {
    if x >= area.right() {
        return;
    }
    let rows = area.height as usize;
    let cell_y = |r: usize| area.bottom() - 1 - r as u16;
    let h = eighths(v, rows);
    for r in 0..rows {
        let fill = h.saturating_sub(r * 8).min(8);
        if fill > 0 {
            put(buf, x, cell_y(r), LOWER[fill], gradient(t, (r as f32 + 0.5) / rows as f32));
        }
    }
    if let Some((r, c)) = cap(h, eighths(peak, rows), rows) {
        put(buf, x, cell_y(r), c, t.fg);
    }
}

/// The peak cap's row and glyph over a bar `h` eighths tall, with the
/// peak at `p` eighths, in `rows` rows; none if it's on the bar.
fn cap(h: usize, p: usize, rows: usize) -> Option<(usize, char)> {
    if p <= h || p == 0 {
        return None;
    }
    let bar_top = h.div_ceil(8);
    if p >= rows * 8 {
        // At the very top: a line along the top row's top edge.
        return (bar_top < rows).then_some((rows - 1, '▔'));
    }
    let r = p / 8;
    (r >= bar_top).then_some((r, '▁'))
}

/// A spectrum line in braille: two dots per column, each joined to the
/// next by a vertical run so it reads as one line.
fn draw_line(t: &Theme, buf: &mut Buffer, area: Rect, bars: &[f32]) {
    let mut dots = Braille::new(area);
    let top = dots.height() - 1;
    let y = |v: f32| top - (v.clamp(0.0, 1.0) * top as f32).round() as usize;
    for (x, pair) in bars.windows(2).enumerate().take(dots.width()) {
        dots.run(x, y(pair[0]), y(pair[1]));
    }
    if let Some(&last) = bars.last() {
        let x = bars.len() - 1;
        if x < dots.width() {
            dots.run(x, y(last), y(last));
        }
    }
    let rows = area.height as f32;
    dots.render(buf, |_, row| gradient(t, 1.0 - (row as f32 + 0.5) / rows));
}

/// The sound wave, from a rising zero crossing so it holds still instead
/// of sliding. Each dot column spans a few samples, drawn from their
/// lowest to their highest.
fn draw_scope(t: &Theme, buf: &mut Buffer, area: Rect, samples: &[f32]) {
    let mut dots = Braille::new(area);
    let (w, h) = (dots.width(), dots.height());
    let mid = (h - 1) as f32 / 2.0;
    let y = |s: f32| (mid - s.clamp(-1.0, 1.0) * mid).round() as usize;
    // About 23 ms at 44.1 kHz: a few cycles of a bass note.
    const SPAN: usize = 1024;
    if samples.len() < SPAN + 2 {
        for x in 0..w {
            dots.set(x, y(0.0));
        }
        return dots.render(buf, |_, _| t.dim);
    }
    // Look for the crossing in the samples before the newest SPAN.
    let latest = samples.len() - SPAN;
    let from = latest.saturating_sub(SPAN).max(1);
    let start = (from..=latest).rev().find(|&i| samples[i - 1] < 0.0 && samples[i] >= 0.0).unwrap_or(latest);
    let wave = &samples[start..start + SPAN];
    for x in 0..w {
        let chunk = &wave[x * SPAN / w..((x + 1) * SPAN / w).max(x * SPAN / w + 1)];
        let lo = chunk.iter().copied().fold(f32::MAX, f32::min);
        let hi = chunk.iter().copied().fold(f32::MIN, f32::max);
        dots.run(x, y(hi), y(lo));
    }
    let rows = area.height as f32;
    dots.render(buf, |_, row| {
        let from_mid = ((row as f32 + 0.5) - rows / 2.0).abs() / (rows / 2.0);
        gradient(t, from_mid)
    });
}

/// Dots on a braille grid over `area`.
struct Braille {
    area: Rect,
    cells: Vec<u8>,
}

impl Braille {
    fn new(area: Rect) -> Self {
        Self { area, cells: vec![0; area.width as usize * area.height as usize] }
    }

    fn width(&self) -> usize {
        self.area.width as usize * 2
    }

    fn height(&self) -> usize {
        self.area.height as usize * 4
    }

    fn set(&mut self, x: usize, y: usize) {
        if x >= self.width() || y >= self.height() {
            return;
        }
        let (l, r) = DOTS[y % 4];
        self.cells[(y / 4) * self.area.width as usize + x / 2] |= if x.is_multiple_of(2) { l } else { r };
    }

    /// Dots from `a` to `b` (either way round) in column `x`.
    fn run(&mut self, x: usize, a: usize, b: usize) {
        for y in a.min(b)..=a.max(b) {
            self.set(x, y);
        }
    }

    /// Put the dots on screen, each cell in `color(column, row)`.
    fn render(&self, buf: &mut Buffer, color: impl Fn(u16, u16) -> Color) {
        for (i, &bits) in self.cells.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            let (col, row) = ((i % self.area.width as usize) as u16, (i / self.area.width as usize) as u16);
            put(buf, self.area.x + col, self.area.y + row, braille(bits), color(col, row));
        }
    }
}

/// Braille's dots on each dot row (0 the top), left and right: dots 1-3
/// and 7 down the left, 4-6 and 8 down the right.
const DOTS: [(u8, u8); 4] = [(0x01, 0x08), (0x02, 0x10), (0x04, 0x20), (0x40, 0x80)];

fn braille(bits: u8) -> char {
    char::from_u32(0x2800 + bits as u32).unwrap_or(' ')
}

/// How many eighths of `rows` cells `v` (0..1) fills.
fn eighths(v: f32, rows: usize) -> usize {
    (v.clamp(0.0, 1.0) * (rows * 8) as f32).round() as usize
}

fn to_db(amp: f32) -> f32 {
    (20.0 * (amp + 1e-9).log10()).max(METER_FLOOR_DB)
}

fn put(buf: &mut Buffer, x: u16, y: u16, c: char, color: Color) {
    if buf.area.contains((x, y).into()) {
        buf[(x, y)].set_char(c).set_fg(color);
    }
}

fn write(buf: &mut Buffer, x: u16, y: u16, text: &str, max: u16, color: Color) {
    for (i, c) in text.chars().take(max as usize).enumerate() {
        put(buf, x + i as u16, y, c, color);
    }
}

/// The color at `f` (0 bottom .. 1 top): `playing`, then `volume`, then
/// `search`, blended where the theme gives RGB colors and in steps where
/// it doesn't (the Terminal theme).
pub fn gradient(t: &Theme, f: f32) -> Color {
    let f = f.clamp(0.0, 1.0);
    let (a, b, k) = if f < 0.6 { (t.playing, t.volume, f / 0.6) } else { (t.volume, t.search, (f - 0.6) / 0.4) };
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
            Color::Rgb(m(r1, r2), m(g1, g2), m(b1, b2))
        }
        _ if k < 0.5 => a,
        _ => b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_round_trip_and_cycle() {
        for m in Mode::ALL {
            assert_eq!(Mode::parse(m.name()), Some(m));
        }
        assert_eq!(Mode::Lumi.next(), Mode::Off);
        assert_eq!(Mode::Off.next(), Mode::Bars);
        assert_eq!(Mode::Off.bars_for(40, 5), 0);
        // Two columns a bar.
        assert_eq!(Mode::Led.bars_for(29, 7), 14);
        assert_eq!(Mode::Led.bars_for(30, 7), 15);
        // A bar a row.
        assert_eq!(Mode::MirrorLr.bars_for(30, 7), 7);
    }

    #[test]
    fn caps_sit_above_their_bar() {
        // No cap on the bar, or level with it.
        assert_eq!(cap(10, 10, 5), None);
        assert_eq!(cap(10, 12, 5), None);
        // An empty row above: the cap goes there.
        assert_eq!(cap(10, 17, 5), Some((2, '▁')));
        // At the top, over a lower bar.
        assert_eq!(cap(10, 40, 5), Some((4, '▔')));
        assert_eq!(cap(40, 40, 5), None);
    }

    #[test]
    fn off_writes_the_name_if_it_fits() {
        assert_eq!(text_width("Tuinamp"), 39);
        assert_eq!(text_width("Tuinamp Jukebox"), 84);
        for (c, rows) in FONT {
            assert!(rows.iter().all(|r| r.len() == rows[0].len()), "{c}");
        }
        // Columns and rows of braille: 2 and 4 dots each.
        assert_eq!(name_fits(43 * 2, 3 * 4), Some(("Tuinamp Jukebox", 1)));
        assert_eq!(name_fits(85 * 2, 5 * 4), Some(("Tuinamp Jukebox", 2)));
        assert_eq!(name_fits(30 * 2, 5 * 4), Some(("Tuinamp", 1)));
        assert_eq!(name_fits(41 * 2, 5 * 4), Some(("Tuinamp", 2)));
        assert_eq!(name_fits(20 * 2, 5 * 4), None);
        assert_eq!(name_fits(43 * 2, 2 * 4), None, "no room above and below");
    }

    #[test]
    fn braille_dots() {
        let mut b = Braille::new(Rect::new(0, 0, 1, 1));
        b.run(0, 0, 3);
        b.set(1, 3);
        assert_eq!(b.cells[0], 0x01 | 0x02 | 0x04 | 0x40 | 0x80);
    }
}
