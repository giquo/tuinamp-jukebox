//! Making and editing your own themes, in Settings → Theme (`n` new, `c`
//! copy, `e` edit).
//!
//! The editor has a name, the ten colors of `theme::palette` as hex, and
//! the theme file's path. The path can't be typed in, but it can be
//! copied, vim style: `v` starts a selection, `h` / `l` grow it, `y`
//! copies it (or the whole path, with nothing selected).
//!
//! This file holds the editor's state and drawing; saving it (writing the
//! file, reloading the themes) lives in `App` (`app/settings.rs`).

use std::path::PathBuf;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::{
    ui::widgets::Field, ui::widgets::field_line,
    ui::settings_dialog::swatch,
    ui::theme::{self, NEW_COLORS, ROLES, Theme},
};

/// Rows: the name, the ten colors, then the file.
pub const NAME: usize = 0;
pub const FILE: usize = 1 + ROLES.len();

/// What each color is for, after its name.
const ROLE_HELP: [&str; 10] = [
    n!("background"),
    n!("selected row, buttons"),
    n!("text"),
    n!("secondary text"),
    n!("faint text, hints"),
    n!("borders"),
    n!("1st accent: focus, titles"),
    n!("2nd accent: search"),
    n!("3rd accent: playing, seek bar"),
    n!("4th accent: volume, visualizer"),
];

pub struct ThemeEditor {
    pub row: usize,
    pub name: Field,
    pub colors: [Field; 10],
    /// The theme being edited, by its name before any change; None for a
    /// new one.
    pub editing: Option<String>,
    /// Its file; None for a new theme, which gets one named after it.
    pub file: Option<PathBuf>,
    /// Where new themes go.
    pub dir: PathBuf,
    /// The path row: cursor and, after `v`, where the selection started
    /// (in chars).
    pub path_cursor: usize,
    pub path_anchor: Option<usize>,
    /// Why the last save didn't work.
    pub error: Option<String>,
}

impl ThemeEditor {
    /// A new theme, from `from`'s colors (or neutral ones for Terminal,
    /// which has none), named so it doesn't clash with another theme.
    pub fn new(dir: PathBuf, name: &str, from: Option<&Theme>) -> Self {
        let colors = from.and_then(|t| t.colors).unwrap_or(NEW_COLORS);
        Self::open(dir, &free_name(name), colors, None)
    }

    /// One of your themes, to change it.
    pub fn edit(dir: PathBuf, t: &Theme) -> Self {
        let mut ed = Self::open(dir, &t.name, t.colors.unwrap_or(NEW_COLORS), t.file.clone());
        ed.editing = Some(t.name.to_string());
        ed
    }

    fn open(dir: PathBuf, name: &str, colors: [u32; 10], file: Option<PathBuf>) -> Self {
        Self {
            row: NAME,
            name: Field::new(name),
            colors: colors.map(|c| Field::new(&theme::hex_text(c))),
            editing: None,
            file,
            dir,
            path_cursor: 0,
            path_anchor: None,
            error: None,
        }
    }

    /// The colors as typed so far, or the first one that isn't a color.
    pub fn parsed(&self) -> Result<[u32; 10], &'static str> {
        let mut out = [0; 10];
        for ((c, f), role) in out.iter_mut().zip(&self.colors).zip(ROLES) {
            *c = theme::parse_hex(&f.text).ok_or(role)?;
        }
        Ok(out)
    }

    /// The file it's saved to (for a new theme, the one it would get).
    pub fn path(&self) -> PathBuf {
        self.file.clone().unwrap_or_else(|| theme::new_file(&self.dir, self.name.text.trim()))
    }

    pub fn path_text(&self) -> String {
        self.path().display().to_string()
    }

    /// The text field of the selected row, unless it's the path.
    pub fn field(&mut self) -> Option<&mut Field> {
        match self.row {
            NAME => Some(&mut self.name),
            r if r < FILE => Some(&mut self.colors[r - 1]),
            _ => None,
        }
    }

    pub fn move_row(&mut self, delta: isize) {
        self.row = (self.row as isize + delta).rem_euclid(FILE as isize + 1) as usize;
    }

    /// `h` / `l` on the path.
    pub fn move_path(&mut self, delta: isize) {
        let len = self.path_text().chars().count();
        self.path_cursor = (self.path_cursor as isize + delta).clamp(0, len.saturating_sub(1) as isize) as usize;
    }

    /// What `y` copies: the selection, or the whole path.
    pub fn yanked(&self) -> String {
        let path = self.path_text();
        match self.path_anchor {
            Some(a) => {
                let (from, to) = (a.min(self.path_cursor), a.max(self.path_cursor));
                path.chars().skip(from).take(to - from + 1).collect()
            }
            None => path,
        }
    }
}

/// `name`, or "name 2", "name 3"... if a theme is called that already.
fn free_name(name: &str) -> String {
    (1..)
        .map(|n| if n == 1 { name.to_string() } else { format!("{name} {n}") })
        .find(|n| theme::named(n).is_none())
        .expect("some number is free")
}

/// Draw the editor where the theme list goes.
pub fn draw(t: &Theme, frame: &mut Frame, area: Rect, ed: &ThemeEditor) {
    const LABEL: usize = 9;
    let width = (area.width as usize).saturating_sub(LABEL + 4);
    let field_width = 10;
    let mut lines = vec![
        Line::from(
            if ed.editing.is_some() { t!(" Edit theme") } else { t!(" New theme") }
                .fg(t.accent)
                .bold(),
        ),
        Line::default(),
        field_line(t, t!("Name"), LABEL, &ed.name, ed.row == NAME, width.min(40)),
    ];
    for (i, (f, role)) in ed.colors.iter().zip(ROLES).enumerate() {
        let mut line = field_line(t, role, LABEL, f, ed.row == i + 1, field_width);
        line.spans.push(Span::raw(" "));
        match theme::parse_hex(&f.text) {
            Some(c) => line.spans.push(Span::from("████").fg(theme::hex(c))),
            None => line.spans.push(Span::from(t!("not a color")).fg(t.search)),
        }
        line.spans.push(Span::from(format!("  {}", crate::i18n::tr(ROLE_HELP[i]))).fg(t.dim));
        lines.push(line);
    }
    lines.push(path_line(t, ed, LABEL, width));
    lines.push(Line::default());
    // The theme as it is so far, in its own colors.
    let mut preview = vec![Span::from(format!("  {:<LABEL$}", t!("Preview"))).fg(t.muted).bold()];
    match ed.parsed() {
        Ok(colors) => preview.extend(swatch(&theme::preview(&ed.name.text, colors))),
        Err(role) => preview.push(Span::from(t!("{role} isn't a color like #89b4fa", role = role)).fg(t.search)),
    }
    lines.push(Line::from(preview));
    if let Some(e) = &ed.error {
        lines.push(Line::default());
        lines.push(Line::from(format!("  {e}").fg(t.search)));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

/// The file row: read-only, with the cursor and the `v` selection shown
/// when it's selected. Scrolled so the cursor stays in sight.
fn path_line(t: &Theme, ed: &ThemeEditor, label: usize, width: usize) -> Line<'static> {
    let focused = ed.row == FILE;
    let chars: Vec<char> = ed.path_text().chars().collect();
    let label_color = if focused { t.accent } else { t.muted };
    let mut spans = vec![Span::from(format!("  {:<label$}", t!("File"))).fg(label_color).bold()];
    let start = if focused { ed.path_cursor.saturating_sub(width.saturating_sub(1)) } else { 0 };
    let sel = ed.path_anchor.map(|a| (a.min(ed.path_cursor), a.max(ed.path_cursor)));
    for (i, c) in chars.iter().enumerate().skip(start).take(width) {
        let style = if focused && i == ed.path_cursor {
            Style::new().bg(t.accent).fg(t.on_accent)
        } else if sel.is_some_and(|(a, b)| (a..=b).contains(&i)) {
            Style::new().bg(t.surface).fg(t.fg)
        } else {
            Style::new().fg(t.dim)
        };
        spans.push(Span::styled(c.to_string(), style));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yank_takes_the_selection_or_all() {
        let mut ed = ThemeEditor::open(PathBuf::from("/c/themes"), "Mine", NEW_COLORS, None);
        assert_eq!(ed.yanked(), "/c/themes/mine.toml");
        ed.path_cursor = 3;
        ed.path_anchor = Some(9);
        assert_eq!(ed.yanked(), "themes/");
        ed.move_path(100);
        assert_eq!(ed.path_cursor, "/c/themes/mine.toml".len() - 1);
    }

    #[test]
    fn rows_wrap_around() {
        let mut ed = ThemeEditor::open(PathBuf::new(), "x", NEW_COLORS, None);
        ed.move_row(-1);
        assert_eq!(ed.row, FILE);
        assert!(ed.field().is_none());
        ed.move_row(1);
        assert_eq!(ed.row, NAME);
        ed.colors[3] = Field::new("nope");
        assert_eq!(ed.parsed(), Err("muted"));
    }
}
