//! What can follow a key that waits for more (`g`, Space, `Space p`, `d`):
//! a panel at the bottom, like Neovim's which-key or datarig's, rather
//! than squeezing it all into the status line, where it didn't fit.
//!
//! ```text
//!   ╭ GO TO ───────────────────────────────────────────────────────╮
//!   │ n  Now Playing    l  albums           r  radio               │
//!   │ c  current track  w  recently added   p  playlist            │
//!   │ a  artists        h  recently played  s  saved playlists     │
//!   ╰──────────────────────────────────────────────── Esc cancel ──╯
//! ```
//!
//! A tap on one does it, for touch screens (Termux).

use crate::app::*;
use crate::ui::widgets::*;

use ratatui::{
    Frame,
    layout::Rect,
    style::Stylize,
    text::{Line, Span},
    widgets::Clear,
};

/// One thing that can follow: its key (or keys, for the seeks' 0–9), what
/// it does, whether it's the start of a longer sequence, and the key to
/// press for it (none for the 0–9 range).
pub struct Hint {
    pub keys: String,
    pub what: String,
    pub group: bool,
    pub key: Option<crate::config::keymap::Key>,
}

impl App {
    /// What can follow the keys typed so far, from the keymap (so changed
    /// keys show up too).
    pub fn pending_hints(&self) -> Vec<Hint> {
        let Some(p) = &self.pending else { return Vec::new() };
        let next = self.keys.next_keys(p, &self.key_contexts());
        // The ten seeks in one entry: "0–9 go to 0–90%".
        let seek = |a: &crate::config::keymap::Action| crate::config::keymap::SEEKS.contains(a);
        let seeks: Vec<crate::config::keymap::Key> = next
            .iter()
            .filter(|(_, n)| matches!(n, crate::config::keymap::Next::Action(a) if seek(a)))
            .map(|(k, _)| *k)
            .collect();
        let mut hints: Vec<Hint> = next
            .into_iter()
            .filter(|(_, n)| !matches!(n, crate::config::keymap::Next::Action(a) if seek(a)))
            .map(|(k, next)| {
                let (what, group) = match next {
                    crate::config::keymap::Next::Action(a) => (crate::i18n::tr(a.def().desc), false),
                    crate::config::keymap::Next::Group(g) => (crate::i18n::tr(g), true),
                };
                Hint { keys: k.label(true), what: what.to_string(), group, key: Some(k) }
            })
            .collect();
        if let (Some(first), Some(last)) = (seeks.first(), seeks.last()) {
            hints.push(Hint {
                keys: format!("{}–{}", first.label(true), last.label(true)),
                what: t!("go to 0–90%").into(),
                group: false,
                key: None,
            });
        }
        hints
    }

    /// The panel, over the bottom of `area` (the screen less the status
    /// line).
    pub fn draw_which_key(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let hints = self.pending_hints();
        if hints.is_empty() {
            return;
        }
        let badge = self.pending.as_ref().map_or("", |p| self.keys.badge(p));
        // Columns as wide as the widest entry: its keys, two spaces, what
        // it does (a + before a group), a gap.
        let keys_w = hints.iter().map(|h| Span::raw(h.keys.as_str()).width()).max().unwrap_or(1);
        let entry_w = hints
            .iter()
            .map(|h| keys_w + 2 + usize::from(h.group) + Span::raw(h.what.as_str()).width())
            .max()
            .unwrap_or(1)
            + 3;
        let inner_w = area.width.saturating_sub(2) as usize;
        let cols = (inner_w / entry_w.min(inner_w.max(1))).max(1);
        let rows = hints.len().div_ceil(cols);
        let height = (rows as u16 + 2).min(area.height);
        let panel_area = Rect { y: area.bottom().saturating_sub(height), height, ..area };
        frame.render_widget(Clear, panel_area);
        let block = dialog_box(t, Line::from(badge.to_string().bg(t.search).fg(t.on_accent).bold()))
            .title_bottom(Line::from(t!(" Esc cancel ").fg(t.dim)).right_aligned());
        let inner = block.inner(panel_area);
        frame.render_widget(block, panel_area);
        // A tap in it but not on a key does nothing (rather than reaching
        // what's under it); the keys' own hits come after, so they win.
        self.hits.push((panel_area, Hit::Dialog));
        // Down each column, then the next, like which-key.
        let col_w = (inner.width as usize / cols) as u16;
        for (i, h) in hints.iter().enumerate() {
            let (col, row) = (i / rows, i % rows);
            if row as u16 >= inner.height {
                continue;
            }
            let cell = Rect {
                x: inner.x + col as u16 * col_w,
                y: inner.y + row as u16,
                width: col_w,
                height: 1,
            };
            let mut spans = vec![
                Span::from(format!(" {:>keys_w$}  ", h.keys)).fg(t.search).bold(),
            ];
            if h.group {
                spans.push(Span::from("+").fg(t.accent).bold());
                spans.push(Span::from(h.what.clone()).fg(t.accent));
            } else {
                spans.push(Span::from(h.what.clone()).fg(t.fg));
            }
            frame.render_widget(Line::from(spans), cell);
            if let Some(k) = h.key {
                self.hits.push((cell, Hit::NextKey(k)));
            }
        }
    }

    /// A tap on one of the panel's keys: as if it had been pressed.
    pub fn tap_next_key(&mut self, key: crate::config::keymap::Key) {
        let Some(mut seq) = self.pending.take() else { return };
        seq.push(key);
        match self.keys.resolve(&seq, &self.key_contexts()) {
            crate::config::keymap::Found::Action(a) => self.do_action(a),
            crate::config::keymap::Found::Prefix => self.pending = Some(seq),
            crate::config::keymap::Found::Nothing => {}
        }
    }
}
