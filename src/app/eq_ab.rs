use crate::app::*;
use crate::ui::widgets::Field;
use crate::util::*;

use crate::playlist::Entry;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// `b`: set A where it's playing, then B, then turn A-B repeat off.
    pub(crate) fn mark_ab(&mut self) {
        if self.radio_resume.is_some() || self.loaded.is_none() {
            self.status = t!("A-B repeat needs a track playing").into();
            return;
        }
        let here = self.position;
        self.ab = match self.ab {
            None => {
                self.status = t!("A at {time} · b again sets B", time = mmss(here));
                Some((here, None))
            }
            Some((a, None)) if here > a + 0.5 => {
                self.status = t!("Looping {a}–{b} · b turns it off", a = mmss(a), b = mmss(here));
                Some((a, Some(here)))
            }
            Some((a, None)) => {
                self.status = t!("B has to come after A ({a}): seek past it first", a = mmss(a));
                Some((a, None))
            }
            Some((_, Some(_))) => {
                self.status = t!("A-B repeat off").into();
                None
            }
        };
    }

    /// `E`: the equalizer.
    pub(crate) fn open_eq(&mut self) {
        self.eq_dialog = Some(crate::ui::eq_dialog::EqDialog::new());
    }

    /// Hand the equalizer's curve to the player.
    pub(crate) fn apply_eq(&mut self) {
        if let Some(a) = &self.audio {
            a.set_eq(self.eq.on, &self.eq.curve);
        }
    }

    pub(crate) fn eq_outcome(&mut self, outcome: crate::ui::eq_dialog::Outcome) {
        match outcome {
            crate::ui::eq_dialog::Outcome::Nothing => {}
            crate::ui::eq_dialog::Outcome::Changed => self.apply_eq(),
            crate::ui::eq_dialog::Outcome::Close => self.eq_dialog = None,
        }
    }

    pub(crate) fn on_eq_key(&mut self, key: KeyEvent) {
        let Some(d) = &mut self.eq_dialog else { return };
        let outcome = d.on_key(&mut self.eq, key);
        self.eq_outcome(outcome);
    }

    /// `B`: type A and B, starting from the ones set (or A here).
    pub(crate) fn open_ab_dialog(&mut self) {
        if self.radio_resume.is_some() || self.loaded.is_none() {
            self.status = t!("A-B repeat needs a track playing").into();
            return;
        }
        let (a, b) = match self.ab {
            Some((a, b)) => (mmss(a), b.map(mmss).unwrap_or_default()),
            None => (mmss(self.position), String::new()),
        };
        let on_b = !a.is_empty();
        self.ab_dialog = Some(AbDialog { a: Field::new(&a), b: Field::new(&b), on_b, error: None });
    }

    /// Keys while typing A and B.
    pub(crate) fn on_ab_key(&mut self, key: KeyEvent) {
        let Some(d) = &mut self.ab_dialog else { return };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        d.error = None;
        let field = if d.on_b { &mut d.b } else { &mut d.a };
        let len = field.text.chars().count();
        match key.code {
            KeyCode::Esc => self.ab_dialog = None,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => d.on_b = !d.on_b,
            KeyCode::Enter if !d.on_b => d.on_b = true,
            KeyCode::Enter => self.set_ab_typed(),
            KeyCode::Char('u') if ctrl => *field = Field::default(),
            KeyCode::Char(c) if !ctrl => field.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => field.backspace(),
            KeyCode::Delete => field.delete(),
            KeyCode::Left => field.cursor = field.cursor.saturating_sub(1),
            KeyCode::Right => field.cursor = (field.cursor + 1).min(len),
            KeyCode::Home => field.cursor = 0,
            KeyCode::End => field.cursor = len,
            _ => {}
        }
    }

    /// Enter on B: check both times and loop between them. Both empty:
    /// A-B repeat off.
    pub(crate) fn set_ab_typed(&mut self) {
        let Some(d) = &mut self.ab_dialog else { return };
        let (ta, tb) = (d.a.text.trim().to_string(), d.b.text.trim().to_string());
        if ta.is_empty() && tb.is_empty() {
            self.ab_dialog = None;
            self.ab = None;
            self.status = t!("A-B repeat off").into();
            return;
        }
        let len = self.queue().current_entry().map_or(0.0, Entry::secs);
        let Some(d) = &mut self.ab_dialog else { return };
        let (a, b) = match (parse_time(&ta), parse_time(&tb)) {
            (Some(a), Some(b)) => (a, b),
            (None, _) => return d.error = Some(t!("A: a time like 1:23 (or 83 seconds)").into()),
            (_, None) => return d.error = Some(t!("B: a time like 1:23 (or 83 seconds)").into()),
        };
        if b <= a {
            return d.error = Some(t!("B has to come after A").into());
        }
        if len > 0.0 && a >= len {
            return d.error = Some(t!("A is past the end ({length})", length = mmss(len)));
        }
        let b = if len > 0.0 { b.min(len) } else { b };
        self.ab_dialog = None;
        self.ab = Some((a, Some(b)));
        self.status = t!("Looping {a}–{b} · b turns it off", a = mmss(a), b = mmss(b));
        // Outside the loop: start it now.
        if self.position < a || self.position >= b {
            match self.seek_to(a) {
                Ok(()) => self.position = a,
                Err(e) => self.status = t!("A-B repeat: {e}", e = e),
            }
        }
    }
}
