//! The Settings dialog (`Space ,` or `S`): library folders, the color
//! theme, where radio recordings go, and fades.
//!
//! This file holds the dialog's own state and drawing. What its keys *do*
//! to the app (rescanning, switching themes) lives in `App` in main.rs,
//! because that's where the app's state is.
//!
//! The dialog has a fixed size, whatever tab is shown, so it doesn't jump
//! around while you use it.

use std::path::{Path, PathBuf};

use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

use crate::{
    Field, Hit, field_line, line_hits, panel, tabs,
    theme::{self, THEMES, Theme},
};

pub const TABS: [&str; 4] = ["Library", "Theme", "Radio", "Playback"];
pub const LIBRARY: usize = 0;
pub const THEME: usize = 1;
pub const RADIO: usize = 2;
pub const PLAYBACK: usize = 3;
/// Playback tab rows.
pub const FADE_OUT: usize = 0;
pub const CROSSFADE: usize = 1;
/// Radio tab rows.
pub const RECORD_DIR: usize = 0;
pub const BACK_MINUTES: usize = 1;

/// Largest size of the dialog; smaller only on a small terminal.
const WIDTH: u16 = 68;
const HEIGHT: u16 = 24;

pub struct SettingsDialog {
    /// LIBRARY or THEME.
    pub tab: usize,
    /// Library tab: selected row. 0..folders are the folders, `folders`
    /// itself is the "+ Add folder" row.
    pub folder: usize,
    /// Theme tab: the selected theme (index into `THEMES`). Moving doesn't
    /// switch themes; Enter does.
    pub theme: usize,
    /// First visible row of the theme list.
    pub theme_top: usize,
    /// Radio tab: selected row (RECORD_DIR or BACK_MINUTES).
    pub radio_row: usize,
    /// Playback tab: selected row (FADE_OUT or CROSSFADE).
    pub playback_row: usize,
    /// Typing a folder's path: a new music folder (Library tab), or the
    /// recordings folder (Radio tab).
    pub adding: Option<Field>,
    /// Asking whether to remove this folder.
    pub confirm_remove: Option<usize>,
    /// Why the last action didn't work. Cleared by the next key.
    pub error: Option<String>,
}

impl SettingsDialog {
    pub fn new(theme: usize) -> Self {
        Self {
            tab: LIBRARY,
            folder: 0,
            theme,
            theme_top: 0,
            radio_row: RECORD_DIR,
            playback_row: FADE_OUT,
            adding: None,
            confirm_remove: None,
            error: None,
        }
    }

    /// Move the theme selection by `delta` rows, in the order they're
    /// listed (dark, then light), stopping at the ends.
    pub fn move_theme(&mut self, delta: isize) {
        let order = theme_order();
        let at = order.iter().position(|&i| i == self.theme).unwrap_or(0) as isize;
        let to = (at + delta).clamp(0, order.len() as isize - 1);
        self.theme = order[to as usize];
    }
}

/// Theme indexes in the order the Theme tab lists them.
fn theme_order() -> Vec<usize> {
    theme::grouped().into_iter().flat_map(|(_, ids)| ids).collect()
}

/// A row of the Theme tab.
enum ThemeRow {
    Header(&'static str),
    Theme(usize),
}

fn theme_rows() -> Vec<ThemeRow> {
    let mut rows = Vec::new();
    for (n, (name, ids)) in theme::grouped().into_iter().enumerate() {
        if n > 0 {
            rows.push(ThemeRow::Header(""));
        }
        rows.push(ThemeRow::Header(name));
        rows.extend(ids.into_iter().map(ThemeRow::Theme));
    }
    rows
}

// ───────────────────────────── paths ─────────────────────────────

/// `~/Music` → `/home/you/Music`. Relative paths are taken from the
/// current folder.
pub fn expand(text: &str) -> PathBuf {
    let text = text.trim();
    let home = dirs::home_dir().unwrap_or_default();
    let path = if text == "~" {
        home
    } else if let Some(rest) = text.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(text)
    };
    let path = std::path::absolute(&path).unwrap_or(path);
    // Rebuilt from its parts, so "Music/" (from Tab) is saved as "Music".
    path.components().collect()
}

/// `/home/you/Music` → `~/Music`, to show paths shorter.
pub fn tilde(path: &Path) -> String {
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

/// Tab in the path field: complete the last part of the path with the
/// folders that start with it, as far as they all agree (like a shell).
/// Returns how many folders matched.
pub fn complete(field: &mut Field) -> usize {
    let text = field.text.clone();
    // Split "~/Mu" into the folder to look in ("~/") and the start of a
    // name ("Mu").
    let (dir_text, start) = match text.rfind('/') {
        Some(i) => (&text[..=i], &text[i + 1..]),
        None => ("", text.as_str()),
    };
    let dir = if dir_text.is_empty() { expand(".") } else { expand(dir_text) };
    let Ok(entries) = std::fs::read_dir(&dir) else { return 0 };
    let mut names: Vec<String> = entries
        .flatten()
        // is_dir follows symlinks, so a link to another drive counts.
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        // Hidden folders only when asked for with a dot.
        .filter(|n| n.starts_with(start) && (start.starts_with('.') || !n.starts_with('.')))
        .collect();
    names.sort();
    let Some(first) = names.first() else { return 0 };
    // The longest start all the names share.
    let mut common = first.clone();
    for n in &names[1..] {
        let same = common.chars().zip(n.chars()).take_while(|(a, b)| a == b).count();
        common = common.chars().take(same).collect();
    }
    let mut done = format!("{dir_text}{common}");
    if names.len() == 1 {
        done.push('/');
    }
    *field = Field::new(&done);
    names.len()
}

// ───────────────────────────── drawing ─────────────────────────────

/// What the Library tab shows about each folder.
pub struct FolderInfo {
    pub path: PathBuf,
    /// Tracks in the library from this folder.
    pub tracks: usize,
    pub exists: bool,
}

/// What the dialog shows from the app.
pub struct View {
    pub folders: Vec<FolderInfo>,
    /// The session scans folders from the command line, not these.
    pub from_cli: bool,
    pub current_theme: usize,
    /// Where recordings go, and whether that's the default folder.
    pub record_dir: PathBuf,
    pub record_default: bool,
    pub back_minutes: u32,
    /// Tenths of a second.
    pub fade_out: u16,
    pub crossfade: u16,
}

pub fn draw(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    d: &mut SettingsDialog,
    view: &View,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let width = WIDTH.min(area.width);
    let height = HEIGHT.min(area.height.saturating_sub(2).max(5));
    let [row] = Layout::vertical([Constraint::Length(height)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let hint = if d.adding.is_some() && d.tab == RADIO {
        " Tab complete · Enter save · Esc cancel "
    } else if d.adding.is_some() {
        " Tab complete · Enter add · Esc cancel "
    } else if d.confirm_remove.is_some() {
        " y remove · n keep "
    } else if d.tab == LIBRARY {
        " a add · d remove · Tab next · Esc close "
    } else if d.tab == RADIO {
        " Enter edit · d default · - + minutes · Esc close "
    } else if d.tab == PLAYBACK {
        " j k move · - + 0.1 s · d off · Esc close "
    } else {
        " Enter apply · Tab next · Esc close "
    };
    let block = panel(t, " Settings ", true)
        .title_bottom(Line::from(hint.fg(t.dim)).right_aligned())
        .style(Style::new().bg(t.bg).fg(t.fg));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    // Everything else stays under the dialog; a tap there does nothing.
    hits.push((dialog, Hit::Dialog));

    let [tab_row, _, body] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    let tab_line = Line::from(
        std::iter::once(Span::raw(" "))
            .chain(tabs(t, &TABS, d.tab).spans)
            .collect::<Vec<_>>(),
    );
    let tab_hits = std::iter::once(None).chain((0..TABS.len()).map(|i| Some(Hit::SettingsTab(i))));
    line_hits(hits, tab_row, &tab_line, tab_hits);
    frame.render_widget(tab_line, tab_row);

    match d.tab {
        LIBRARY => draw_library(t, frame, body, d, &view.folders, view.from_cli, hits),
        RADIO => draw_radio(t, frame, body, d, view, hits),
        PLAYBACK => draw_playback(t, frame, body, d, view, hits),
        _ => draw_themes(t, frame, body, d, view.current_theme, hits),
    }
}

fn draw_library(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    d: &SettingsDialog,
    folders: &[FolderInfo],
    from_cli: bool,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let w = area.width as usize;
    let mut lines = vec![Line::from(" Music folders".fg(t.accent).bold())];
    for (i, f) in folders.iter().enumerate() {
        let selected = i == d.folder && d.adding.is_none();
        let (right, right_color) = if !f.exists {
            ("not found".to_string(), crate::radio::art::REC_RED)
        } else {
            (format!("{} tracks", thousands(f.tracks)), t.dim)
        };
        let path = tilde(&f.path);
        // Room for "  " before, the count after, and a space between.
        let room = w.saturating_sub(right.chars().count() + 5);
        let path = shorten(&path, room);
        let pad = w.saturating_sub(path.chars().count() + right.chars().count() + 4);
        let mut line = Line::from(vec![
            Span::raw("  "),
            Span::from(path).fg(t.fg),
            Span::raw(" ".repeat(pad)),
            Span::from(right).fg(right_color),
            Span::raw("  "),
        ]);
        if selected {
            line = line.bg(t.surface);
        }
        lines.push(line);
    }
    let add = Line::from("  + Add folder").fg(if d.folder == folders.len() { t.accent } else { t.muted });
    lines.push(if d.folder == folders.len() && d.adding.is_none() { add.bg(t.surface) } else { add });
    // Rows 1.. are the folders and the Add row, for taps.
    for i in 0..=folders.len() {
        let y = area.y + 1 + i as u16;
        if y < area.bottom() {
            hits.push((Rect { y, height: 1, ..area }, Hit::SettingsRow(i)));
        }
    }
    lines.push(Line::default());

    if let Some(field) = &d.adding {
        lines.push(field_line(t, "Path", 6, field, true, w.saturating_sub(10)));
        lines.push(Line::from("  A folder with music in it; subfolders count too".fg(t.dim)));
    } else if let Some(i) = d.confirm_remove
        && let Some(f) = folders.get(i)
    {
        let path = shorten(&tilde(&f.path), w.saturating_sub(12));
        lines.push(Line::from(format!("  Remove {path}?").fg(t.fg).bold()));
        lines.push(Line::from(
            format!("  Its {} tracks leave the library, with their play counts.", thousands(f.tracks))
                .fg(t.muted),
        ));
        lines.push(Line::from("  The files themselves stay where they are.".fg(t.dim)));
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::from("  y").fg(t.accent).bold(),
            Span::from(" remove    ").fg(t.dim),
            Span::from("n").fg(t.accent).bold(),
            Span::from(" keep it").fg(t.dim),
        ]));
    } else {
        lines.push(Line::from("  Changes rescan the library right away.".fg(t.dim)));
        if from_cli {
            lines.push(Line::from(
                "  This session scans the folders given on the command line;".fg(t.dim),
            ));
            lines.push(Line::from("  a change here switches to these.".fg(t.dim)));
        }
    }
    if let Some(e) = &d.error {
        lines.push(Line::default());
        lines.push(Line::from(format!("  {e}").fg(crate::radio::art::REC_RED)));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_radio(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    d: &SettingsDialog,
    view: &View,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let w = area.width as usize;
    let row = |i: usize, label: &str, value: String, note: &str| {
        let selected = d.radio_row == i && d.adding.is_none();
        let value = shorten(&value, w.saturating_sub(note.chars().count() + 22));
        let pad = w.saturating_sub(18 + value.chars().count() + note.chars().count() + 2);
        let line = Line::from(vec![
            Span::from(format!("  {label:<16}")).fg(if selected { t.accent } else { t.muted }).bold(),
            Span::from(value).fg(t.fg),
            Span::raw(" ".repeat(pad)),
            Span::from(note.to_string()).fg(t.dim),
            Span::raw("  "),
        ]);
        if selected { line.bg(t.surface) } else { line }
    };
    let mut lines = vec![
        Line::from(" Recordings".fg(t.accent).bold()),
        row(
            RECORD_DIR,
            "Folder",
            tilde(&view.record_dir),
            if view.record_default { "default" } else { "" },
        ),
        row(BACK_MINUTES, "From back", format!("{} min", view.back_minutes), "- +"),
    ];
    for i in [RECORD_DIR, BACK_MINUTES] {
        let y = area.y + 1 + i as u16;
        if y < area.bottom() {
            hits.push((Rect { y, height: 1, ..area }, Hit::SettingsRow(i)));
        }
    }
    lines.push(Line::default());
    if let Some(field) = &d.adding {
        lines.push(field_line(t, "Path", 6, field, true, w.saturating_sub(10)));
        lines.push(Line::from("  Created on the first recording if it isn't there yet".fg(t.dim)));
        lines.push(Line::from("  Empty: back to the default folder".fg(t.dim)));
    } else if d.radio_row == RECORD_DIR {
        lines.push(Line::from("  Where r and R in the Radio tab save their files,".fg(t.dim)));
        lines.push(Line::from("  named after the station, song and time.".fg(t.dim)));
    } else {
        lines.push(Line::from("  How far back R starts a recording. The radio keeps".fg(t.dim)));
        lines.push(Line::from("  that much audio, so a change counts from the next".fg(t.dim)));
        lines.push(Line::from("  station you tune in.".fg(t.dim)));
    }
    if let Some(e) = &d.error {
        lines.push(Line::default());
        lines.push(Line::from(format!("  {e}").fg(crate::radio::art::REC_RED)));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_playback(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    d: &SettingsDialog,
    view: &View,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let w = area.width as usize;
    let secs = |tenths: u16| {
        if tenths == 0 { "off".to_string() } else { format!("{} s", crate::settings::tenths(tenths)) }
    };
    let row = |i: usize, label: &str, value: String| {
        let selected = d.playback_row == i;
        let pad = w.saturating_sub(18 + value.chars().count() + 5);
        let line = Line::from(vec![
            Span::from(format!("  {label:<16}")).fg(if selected { t.accent } else { t.muted }).bold(),
            Span::from(value).fg(t.fg),
            Span::raw(" ".repeat(pad)),
            Span::from("- +").fg(t.dim),
            Span::raw("  "),
        ]);
        if selected { line.bg(t.surface) } else { line }
    };
    let mut lines = vec![
        Line::from(" Fades".fg(t.accent).bold()),
        row(FADE_OUT, "Fade out", secs(view.fade_out)),
        row(CROSSFADE, "Crossfade", secs(view.crossfade)),
    ];
    for i in [FADE_OUT, CROSSFADE] {
        let y = area.y + 1 + i as u16;
        if y < area.bottom() {
            hits.push((Rect { y, height: 1, ..area }, Hit::SettingsRow(i)));
        }
    }
    lines.push(Line::default());
    let help: &[&str] = if d.playback_row == FADE_OUT {
        &[
            "  How long pause and stop take to fade to silence,",
            "  0 to 5 s. Play always starts right away, at full volume.",
        ]
    } else {
        &[
            "  How long one track fades into the next, 0 to 5 s.",
            "  Only when a track plays to its end, not on next / prev,",
            "  and not after the last track (it plays out as it is).",
        ]
    };
    lines.extend(help.iter().map(|&l| Line::from(l.fg(t.dim))));
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_themes(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    d: &mut SettingsDialog,
    current: usize,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let rows = theme_rows();
    let height = area.height as usize;
    let sel = rows
        .iter()
        .position(|r| matches!(r, ThemeRow::Theme(i) if *i == d.theme))
        .unwrap_or(0);
    // Scroll only when the selection reaches an edge, and show the group's
    // header when its first theme is selected.
    let want_top = sel.saturating_sub(if sel > 0 && matches!(rows[sel - 1], ThemeRow::Header(_)) { 1 } else { 0 });
    if want_top < d.theme_top {
        d.theme_top = want_top;
    }
    if sel >= d.theme_top + height {
        d.theme_top = sel + 1 - height;
    }
    d.theme_top = d.theme_top.min(rows.len().saturating_sub(height));

    let name_width = THEMES.iter().map(|th| th.name.chars().count()).max().unwrap_or(0);
    let mut lines = Vec::new();
    for (n, row) in rows.iter().enumerate().skip(d.theme_top).take(height) {
        let y = area.y + (n - d.theme_top) as u16;
        match row {
            ThemeRow::Header(name) => lines.push(Line::from(format!(" {name}").fg(t.accent).bold())),
            ThemeRow::Theme(i) => {
                let th = &THEMES[*i];
                let mark = if *i == current { "● " } else { "  " };
                let mut spans = vec![
                    Span::raw("  "),
                    Span::from(mark).fg(t.accent),
                    Span::from(format!("{:<name_width$}  ", th.name)).fg(if *i == current { t.fg } else { t.muted }),
                ];
                spans.extend(swatch(th));
                let mut line = Line::from(spans);
                if *i == d.theme {
                    line = line.bg(t.surface);
                }
                lines.push(line);
                hits.push((Rect { y, height: 1, ..area }, Hit::SettingsRow(*i)));
            }
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

/// A little preview of a theme in its own colors: text on its background,
/// a selected row, then its accent colors.
fn swatch(th: &Theme) -> Vec<Span<'static>> {
    let on_bg = Style::new().bg(th.bg);
    vec![
        Span::styled(" Aa ", on_bg.fg(th.fg)),
        Span::styled(" Aa ", Style::new().bg(th.surface).fg(th.fg)),
        Span::styled(" ", on_bg),
        Span::styled("██", on_bg.fg(th.accent)),
        Span::styled("██", on_bg.fg(th.search)),
        Span::styled("██", on_bg.fg(th.playing)),
        Span::styled("██", on_bg.fg(th.volume)),
        Span::styled(" ", on_bg),
    ]
}

/// 7771 → "7,771".
fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Keep the end of a long path (the folder's own name is the useful part):
/// "/mnt/data/very/long/Music" → "…/long/Music".
pub fn shorten(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max || max < 2 {
        return s.to_string();
    }
    let tail: String = s.chars().skip(n - (max - 1)).collect();
    format!("…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_separators() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(7771), "7,771");
        assert_eq!(thousands(1234567), "1,234,567");
    }

    #[test]
    fn tilde_round_trips() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(tilde(&home.join("Music")), "~/Music");
        assert_eq!(expand("~/Music"), home.join("Music"));
        assert_eq!(expand("~/Music/").display().to_string(), home.join("Music").display().to_string());
        assert_eq!(tilde(Path::new("/mnt/x")), "/mnt/x");
    }

    #[test]
    fn move_theme_walks_dark_then_light() {
        let order = theme_order();
        let mut d = SettingsDialog::new(order[0]);
        d.move_theme(-1);
        assert_eq!(d.theme, order[0]);
        d.move_theme(1000);
        assert_eq!(d.theme, *order.last().unwrap());
        assert!(THEMES[d.theme].light);
    }
}
