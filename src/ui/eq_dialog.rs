//! `E`: the equalizer dialog. Ten sliders and the preamp, a preset list,
//! and saving the curve as a preset of your own.
//!
//! Every change is heard at once (see `eq`); `App` (`app/eq_ab.rs`) hands the new
//! curve to the player whenever `on_key` or `on_tap` says it changed.

use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::Clear,
};

use crate::{
    ui::widgets::Field, app::Hit,
    audio::eq::{self, Curve, MAX_DB},
    ui::theme::Theme,
};

/// The equalizer as set: kept in state.toml (the curve) and config.toml
/// (your presets).
pub struct Eq {
    pub on: bool,
    pub curve: Curve,
    /// The preset the curve is (a built-in one's English name, or yours);
    /// None once a slider moves.
    pub preset: Option<String>,
    pub presets: Vec<(String, Curve)>,
}

/// A preset in the list: its name as stored, and whether it's yours.
struct Preset {
    name: String,
    curve: Curve,
    yours: bool,
}

impl Eq {
    /// The built-in presets, then yours.
    fn list(&self) -> Vec<Preset> {
        let builtin = eq::PRESETS.iter().map(|(n, c)| Preset { name: n.to_string(), curve: *c, yours: false });
        let yours = self.presets.iter().map(|(n, c)| Preset { name: n.clone(), curve: *c, yours: true });
        builtin.chain(yours).collect()
    }

    /// The preset's name as shown: a built-in one translated.
    pub fn preset_label(&self) -> String {
        match &self.preset {
            Some(name) => shown_name(name),
            None => t!("Custom").to_string(),
        }
    }

    /// Slider `i` (0: the preamp, 1-10: the bands).
    fn get(&self, i: usize) -> f32 {
        if i == 0 { self.curve.preamp } else { self.curve.bands[i - 1] }
    }

    fn set(&mut self, i: usize, db: f32) {
        let db = db.round().clamp(-MAX_DB, MAX_DB);
        if db == self.get(i) {
            return;
        }
        if i == 0 {
            self.curve.preamp = db;
        } else {
            self.curve.bands[i - 1] = db;
        }
        self.preset = None;
    }
}

/// A built-in preset's name translated; yours as it is.
fn shown_name(name: &str) -> String {
    match eq::PRESETS.iter().find(|(n, _)| *n == name) {
        Some((n, _)) => crate::i18n::tr(n).to_string(),
        None => name.to_string(),
    }
}

pub struct EqDialog {
    /// The slider picked: 0 the preamp, 1-10 the bands.
    slider: usize,
    /// The preset list, when open.
    picking: Option<Picking>,
    /// Typing a name to save the curve as.
    naming: Option<Naming>,
}

struct Picking {
    row: usize,
    /// The curve before the list opened, put back by Esc (moving in the
    /// list plays each preset as it's picked).
    before: (bool, Curve, Option<String>),
    /// `d` on one of yours: asking first.
    deleting: bool,
}

struct Naming {
    field: Field,
    /// The name is one of yours already: asking whether to replace it.
    replace: bool,
    error: Option<String>,
}

/// What a key or tap did.
#[derive(PartialEq)]
pub enum Outcome {
    Nothing,
    /// The sound changed: hand the curve to the player.
    Changed,
    Close,
}

impl EqDialog {
    pub fn new() -> Self {
        // The first band, not the preamp: what you'd move first.
        Self { slider: 1, picking: None, naming: None }
    }

    /// Typing a name: a tap outside shouldn't close it then.
    pub fn typing(&self) -> bool {
        self.naming.is_some()
    }

    pub fn on_key(&mut self, eq: &mut Eq, key: KeyEvent) -> Outcome {
        if self.naming.is_some() {
            return self.on_name_key(eq, key);
        }
        if self.picking.is_some() {
            return self.on_pick_key(eq, key);
        }
        let before = eq.curve;
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'E') => return Outcome::Close,
            KeyCode::Char('h') | KeyCode::Left => self.slider = self.slider.saturating_sub(1),
            KeyCode::Char('l') | KeyCode::Right | KeyCode::Tab => self.slider = (self.slider + 1).min(10),
            KeyCode::BackTab => self.slider = self.slider.saturating_sub(1),
            KeyCode::Home => self.slider = 0,
            KeyCode::End => self.slider = 10,
            KeyCode::Char('k' | '+' | '=') | KeyCode::Up => eq.set(self.slider, eq.get(self.slider) + 1.0),
            KeyCode::Char('j' | '-') | KeyCode::Down => eq.set(self.slider, eq.get(self.slider) - 1.0),
            KeyCode::Char('K') | KeyCode::PageUp => eq.set(self.slider, eq.get(self.slider) + 3.0),
            KeyCode::Char('J') | KeyCode::PageDown => eq.set(self.slider, eq.get(self.slider) - 3.0),
            KeyCode::Char('0') => eq.set(self.slider, 0.0),
            KeyCode::Char('r') => {
                eq.curve = Curve::FLAT;
                eq.preset = Some(eq::PRESETS[0].0.to_string());
            }
            KeyCode::Char('o') | KeyCode::Char(' ') => {
                eq.on = !eq.on;
                return Outcome::Changed;
            }
            KeyCode::Char('p') | KeyCode::Enter => self.open_presets(eq),
            KeyCode::Char('s') => {
                let name = eq.preset.as_ref().filter(|n| eq.presets.iter().any(|(p, _)| p == *n));
                self.naming = Some(Naming {
                    field: Field::new(name.map_or("", String::as_str)),
                    replace: false,
                    error: None,
                });
            }
            _ => {}
        }
        if eq.curve != before {
            // Moving a slider while it's off: you want to hear it.
            eq.on = true;
            return Outcome::Changed;
        }
        Outcome::Nothing
    }

    fn open_presets(&mut self, eq: &Eq) {
        let row = eq.preset.as_ref().and_then(|p| eq.list().iter().position(|x| &x.name == p)).unwrap_or(0);
        self.picking = Some(Picking { row, before: (eq.on, eq.curve, eq.preset.clone()), deleting: false });
    }

    fn on_pick_key(&mut self, eq: &mut Eq, key: KeyEvent) -> Outcome {
        let list = eq.list();
        let Some(p) = &mut self.picking else { return Outcome::Nothing };
        if p.deleting {
            if key.code == KeyCode::Char('y') {
                let name = &list[p.row].name;
                eq.presets.retain(|(n, _)| n != name);
                if eq.preset.as_ref() == Some(name) {
                    eq.preset = None;
                }
                if p.before.2.as_ref() == Some(name) {
                    p.before.2 = None;
                }
                p.row = p.row.min(list.len().saturating_sub(2));
            }
            p.deleting = false;
            return Outcome::Nothing;
        }
        let row = match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'p') => {
                let (on, curve, preset) = p.before.clone();
                self.picking = None;
                let changed = (on, curve) != (eq.on, eq.curve);
                (eq.on, eq.curve, eq.preset) = (on, curve, preset);
                return if changed { Outcome::Changed } else { Outcome::Nothing };
            }
            KeyCode::Enter => {
                self.picking = None;
                return Outcome::Nothing;
            }
            KeyCode::Char('d') | KeyCode::Delete if list[p.row].yours => {
                p.deleting = true;
                return Outcome::Nothing;
            }
            KeyCode::Char('j') | KeyCode::Down => (p.row + 1).min(list.len() - 1),
            KeyCode::Char('k') | KeyCode::Up => p.row.saturating_sub(1),
            KeyCode::Char('g') | KeyCode::Home => 0,
            KeyCode::Char('G') | KeyCode::End => list.len() - 1,
            _ => return Outcome::Nothing,
        };
        self.pick(eq, row)
    }

    /// Move to preset `row` in the list and play it.
    fn pick(&mut self, eq: &mut Eq, row: usize) -> Outcome {
        let list = eq.list();
        let (Some(p), Some(preset)) = (&mut self.picking, list.get(row)) else { return Outcome::Nothing };
        p.row = row;
        p.deleting = false;
        eq.curve = preset.curve;
        eq.preset = Some(preset.name.clone());
        eq.on = true;
        Outcome::Changed
    }

    fn on_name_key(&mut self, eq: &mut Eq, key: KeyEvent) -> Outcome {
        let Some(n) = &mut self.naming else { return Outcome::Nothing };
        if n.replace {
            match key.code {
                KeyCode::Char('y') | KeyCode::Enter => {
                    let name = n.field.text.trim().to_string();
                    self.naming = None;
                    save(eq, name);
                }
                _ => n.replace = false,
            }
            return Outcome::Nothing;
        }
        n.error = None;
        match key.code {
            KeyCode::Esc => self.naming = None,
            KeyCode::Enter => {
                let name = n.field.text.trim().to_string();
                let builtin = eq::PRESETS
                    .iter()
                    .any(|(b, _)| b.eq_ignore_ascii_case(&name) || crate::i18n::tr(b).to_lowercase() == name.to_lowercase());
                if name.is_empty() {
                    n.error = Some(t!("Type a name first").into());
                } else if builtin {
                    n.error = Some(t!("That's a built-in preset: pick another name").into());
                } else if eq.presets.iter().any(|(p, c)| p == &name && *c != eq.curve) {
                    n.replace = true;
                } else {
                    self.naming = None;
                    save(eq, name);
                }
            }
            _ => n.field.edit(key),
        }
        Outcome::Nothing
    }

    pub fn on_paste(&mut self, text: &str) {
        if let Some(n) = &mut self.naming
            && !n.replace
        {
            n.field.insert(text);
        }
    }

    /// A tap or drag on something of the dialog's.
    pub fn on_tap(&mut self, eq: &mut Eq, hit: Hit, rect: Rect, y: u16) -> Outcome {
        match hit {
            Hit::EqSlider(i) => {
                self.slider = i;
                // The middle row is 0 dB; the top and bottom ones ±MAX_DB.
                let half = rect.height / 2;
                let up = rect.y as i32 + half as i32 - y as i32;
                let db = up as f32 * MAX_DB / half.max(1) as f32;
                let before = eq.curve;
                eq.set(i, db);
                if eq.curve != before {
                    eq.on = true;
                    return Outcome::Changed;
                }
                Outcome::Nothing
            }
            Hit::EqOnOff => {
                eq.on = !eq.on;
                Outcome::Changed
            }
            Hit::EqPresets if self.picking.is_none() => {
                self.open_presets(eq);
                Outcome::Nothing
            }
            Hit::EqPresetRow(row) => {
                if self.picking.as_ref().is_some_and(|p| p.row == row) {
                    // A second tap on the same one: done.
                    self.picking = None;
                    return Outcome::Nothing;
                }
                self.pick(eq, row)
            }
            _ => Outcome::Nothing,
        }
    }

    /// The wheel over a slider moves it a dB; elsewhere, the list.
    pub fn on_wheel(&mut self, eq: &mut Eq, hit: Option<Hit>, up: bool) -> Outcome {
        let code = if up { KeyCode::Up } else { KeyCode::Down };
        if let Some(Hit::EqSlider(i)) = hit
            && self.picking.is_none()
        {
            self.slider = i;
        }
        if self.naming.is_some() {
            return Outcome::Nothing;
        }
        self.on_key(eq, code.into())
    }
}

/// Keep the curve as your preset `name` (replacing one of that name).
fn save(eq: &mut Eq, name: String) {
    match eq.presets.iter_mut().find(|(n, _)| *n == name) {
        Some(p) => p.1 = eq.curve,
        None => eq.presets.push((name.clone(), eq.curve)),
    }
    eq.preset = Some(name);
}

/// Each slider's column: two cells of bar and a gap of two; narrow (a
/// phone), of one.
const COL: u16 = 4;
const NARROW_COL: u16 = 3;

pub fn draw(t: &Theme, frame: &mut Frame, area: Rect, d: &EqDialog, eq: &Eq, hits: &mut Vec<(Rect, Hit)>) {
    // Rows of bar above and below the 0 dB line: 6 (2 dB each) when
    // there's room, else 3 (4 dB each).
    let half: u16 = if area.height >= 22 { 6 } else { 3 };
    // Borders, the top line and a gap, the bars, labels and keys.
    // Narrow, the sliders closer, and their names in two rows so they
    // don't run into each other.
    let narrow = 4 + COL + 1 + 10 * COL + 3 > area.width;
    let step = if narrow { NARROW_COL } else { COL };
    let label_rows: u16 = if narrow { 2 } else { 1 };
    let height = 2 + 2 + (2 * half + 1) + label_rows + 1;
    let width = (4 + step + 1 + 10 * step + 3).min(area.width);
    let [row] = Layout::vertical([Constraint::Length(height.min(area.height))]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    hits.push((dialog, Hit::Dialog));
    let hint = if d.naming.is_some() {
        t!(" Enter save · Esc back ")
    } else if d.picking.is_some() {
        t!(" j k try · Enter keep · Esc back ")
    } else {
        t!(" o on/off · p presets · s save · Esc close ")
    };
    let block = crate::ui::widgets::dialog_box(t, t!(" Equalizer "))
        .title_bottom(Line::from(hint.fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let [top, _, body, labels, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(2 * half + 1),
        Constraint::Length(label_rows),
        Constraint::Length(1),
    ])
    .areas(inner);
    let inner_x = inner.x + 1;

    // The top line: on / off, the preset, and the slider picked.
    let on_off = if eq.on { t!("ON") } else { t!("OFF") };
    let chip = crate::ui::widgets::toggle(t, on_off.to_string(), eq.on);
    let chip_width = chip.width() as u16;
    let preset = Span::from(t!("Preset: ")).fg(t.muted);
    let name = Span::from(eq.preset_label()).fg(t.fg).bold();
    let picked = match d.slider {
        0 => t!("pre").to_string(),
        i => format!("{} Hz", eq::LABELS[i - 1]),
    };
    let db = eq.get(d.slider);
    let value = if db == 0.0 { format!("{picked}  0 dB ") } else { format!("{picked}  {db:+} dB ") };
    let line = Line::from(vec![Span::raw(" "), chip, Span::raw("  "), preset.clone(), name.clone()]);
    let preset_x = top.x + 1 + chip_width + 2;
    let preset_width = (preset.width() + name.width()) as u16;
    frame.render_widget(line, top);
    frame.render_widget(Line::from(value.fg(t.accent)).right_aligned(), top);
    hits.push((Rect { x: top.x + 1, width: chip_width, ..top }, Hit::EqOnOff));
    hits.push((Rect { x: preset_x, width: preset_width.min(top.width.saturating_sub(preset_x - top.x)), ..top }, Hit::EqPresets));

    if let Some(p) = &d.picking {
        draw_presets(t, frame, Rect { y: body.y, height: body.height + 2, ..inner }, p, eq, hits);
        return;
    }

    // The scale on the left.
    let mut scale = |text: &str, y: u16| {
        frame.render_widget(Span::from(format!("{text:>3}")).fg(t.dim), Rect::new(inner_x, y, 3, 1));
    };
    scale(&format!("+{}", MAX_DB as i32), body.y);
    scale("0", body.y + half);
    scale(&format!("-{}", MAX_DB as i32), body.y + 2 * half);

    let bar_color = if eq.on { t.fg } else { t.dim };
    for i in 0..11 {
        // The preamp, a gap, then the bands.
        let x = inner_x + 4 + i as u16 * step + if i > 0 { 1 } else { 0 };
        if x + 2 > inner.right() {
            break;
        }
        let col = Rect::new(x, body.y, 2, body.height);
        hits.push((Rect { width: 2, ..col }, Hit::EqSlider(i)));
        let picked = i == d.slider;
        let color = if picked { t.accent } else { bar_color };
        let db = eq.get(i);
        // In half rows: two per row of bar.
        let halves = (db.abs() * half as f32 * 2.0 / MAX_DB).round() as u16;
        for r in 0..body.height {
            let y = body.y + r;
            let off = r as i32 - half as i32; // < 0 above the line
            let cell = if off == 0 {
                Span::from("──").fg(if picked { t.accent } else { t.dim })
            } else {
                // How many halves of this row are filled, from the line out.
                let k = off.unsigned_abs() as u16 - 1;
                let fill = halves.saturating_sub(k * 2).min(2);
                let toward = (off < 0) == (db > 0.0);
                match (fill, toward) {
                    (0, _) | (_, false) => Span::from(if picked { "┆ " } else { "  " }).fg(t.dim),
                    (2, true) => Span::from("██").fg(color),
                    // Half a row: the half next to the line.
                    _ if off < 0 => Span::from("▄▄").fg(color),
                    _ => Span::from("▀▀").fg(color),
                }
            };
            frame.render_widget(cell, Rect::new(x, y, 2, 1));
        }
        let label = if i == 0 { t!("pre") } else { eq::LABELS[i - 1] };
        let style = if picked { Style::new().fg(t.accent).bold() } else { Style::new().fg(t.muted) };
        let lx = x.saturating_sub(if label.chars().count() > 2 { 1 } else { 0 });
        // Narrow: every other name a row lower.
        let ly = labels.y + if narrow { (i % 2) as u16 } else { 0 };
        frame.render_widget(Span::styled(label, style), Rect::new(lx, ly, 4, 1));
    }

    match &d.naming {
        Some(n) if n.replace => {
            let text = t!("“{name}” exists. Replace it? y / n", name = n.field.text.trim());
            frame.render_widget(Line::from(format!(" {text}").fg(t.fg).bold()), keys);
        }
        Some(n) => {
            if let Some(e) = &n.error {
                frame.render_widget(Line::from(format!(" {e}").fg(crate::radio::art::REC_RED)), labels);
            }
            let w = keys.width.saturating_sub(10) as usize;
            frame.render_widget(crate::ui::widgets::field_line(t, t!("Name"), 6, &n.field, true, w), keys);
        }
        None => {
            let text = t!(" h l band · j k ±1 dB · J K ±3 · 0 zero · r flat");
            frame.render_widget(Line::from(text.fg(t.dim)), keys);
        }
    }
}

/// The preset list, in place of the sliders.
fn draw_presets(t: &Theme, frame: &mut Frame, area: Rect, p: &Picking, eq: &Eq, hits: &mut Vec<(Rect, Hit)>) {
    let list = eq.list();
    let rows = area.height.saturating_sub(1) as usize;
    // Keep the picked one in sight.
    let first = p.row.saturating_sub(rows.saturating_sub(1));
    for (k, preset) in list.iter().enumerate().skip(first).take(rows) {
        let y = area.y + (k - first) as u16;
        let row = Rect::new(area.x + 1, y, area.width.saturating_sub(2), 1);
        let picked = k == p.row;
        let mut spans = vec![Span::from(if picked { " ▸ " } else { "   " }).fg(t.accent)];
        let name = Span::from(shown_name(&preset.name));
        spans.push(if picked { name.fg(t.accent).bold() } else { name.fg(t.fg) });
        if preset.yours {
            spans.push(Span::from(t!(" · yours")).fg(t.dim));
        }
        frame.render_widget(Line::from(spans), row);
        hits.push((row, Hit::EqPresetRow(k)));
    }
    let foot = Rect::new(area.x + 1, area.bottom().saturating_sub(1), area.width.saturating_sub(2), 1);
    let text = if p.deleting {
        t!(" Delete “{name}”? y / n", name = list[p.row].name).fg(t.fg).bold()
    } else if list[p.row].yours {
        t!(" d deletes this one").to_string().fg(t.dim)
    } else {
        t!(" Moving plays each one").to_string().fg(t.dim)
    };
    frame.render_widget(Line::from(text), foot);
}
