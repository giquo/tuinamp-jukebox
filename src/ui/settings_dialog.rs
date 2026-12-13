//! The Settings dialog (`Space ,`): library folders, the color
//! theme, where radio recordings go, fades, the YouTube profile and cache.
//!
//! This file holds the dialog's own state and drawing. What its keys *do*
//! to the app (rescanning, switching themes) lives in `App` (`app/settings.rs`),
//! because that's where the app's state is.
//!
//! The dialog has the same size whatever tab is shown, so it doesn't jump
//! around while you use it: three quarters of the screen's width (for the
//! YouTube cache's long titles), never narrower than `WIDTH`.

use std::path::{Path, PathBuf};

use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

use unicode_width::UnicodeWidthChar;

use crate::{
    ui::widgets::Field, app::Hit, ui::widgets::dialog_box, ui::widgets::field_line, ui::widgets::line_hits, ui::widgets::tabs,
    ui::theme::{self, Theme},
    online::{self, Cached, youtube::{self, BrowserProfile}},
};

pub const TABS: [&str; 5] = [n!("General"), n!("Theme"), n!("Online"), n!("Language"), n!("About")];
/// Pages: what a tab shows (see `SettingsDialog::page`). General has
/// three, its sections: the music folders, the radio's recordings and the
/// fades, one under the other.
pub const LIBRARY: usize = 0;
pub const THEME: usize = 1;
pub const RADIO: usize = 2;
pub const PLAYBACK: usize = 3;
pub const YOUTUBE: usize = 4;
pub const LANGUAGE: usize = 5;
pub const ABOUT: usize = 6;
/// Each tab's page (General's is whichever of its sections is selected).
const TAB_PAGES: [usize; 5] = [LIBRARY, THEME, YOUTUBE, LANGUAGE, ABOUT];
const GENERAL: usize = 0;
/// Playback tab rows.
pub const FADE_OUT: usize = 0;
pub const CROSSFADE: usize = 1;
pub const LARRY_ANIMATION: usize = 2;
pub const UPDATE_CHECK: usize = 3;
/// Radio tab rows.
pub const RECORD_DIR: usize = 0;
pub const BACK_MINUTES: usize = 1;
/// Online tab rows; the cached songs come after these.
pub const PROFILE: usize = 0;
pub const SC_USER: usize = 1;
pub const CLEAN: usize = 2;
const YT_ROWS: usize = 3;

/// Narrowest the dialog gets (unless the terminal is), and its height.
const WIDTH: u16 = 68;
const HEIGHT: u16 = 26;

pub struct SettingsDialog {
    /// The tab shown (an index into TABS).
    pub tab: usize,
    /// General tab: the section the selected row is in (LIBRARY, RADIO or
    /// PLAYBACK).
    pub section: usize,
    /// Library tab: selected row. 0..folders are the folders, `folders`
    /// itself is the "+ Add folder" row.
    pub folder: usize,
    /// Theme tab: the selected theme (index for `theme::get`). Moving doesn't
    /// switch themes; Enter does.
    pub theme: usize,
    /// First visible row of the theme list.
    pub theme_top: usize,
    /// Radio tab: selected row (RECORD_DIR or BACK_MINUTES).
    pub radio_row: usize,
    /// Playback tab: selected row (FADE_OUT or CROSSFADE).
    pub playback_row: usize,
    /// Typing a folder's path: a new music folder (Library tab), the
    /// recordings folder (Radio tab), or the profile (YouTube tab).
    pub adding: Option<Field>,
    /// Asking whether to remove this folder.
    pub confirm_remove: Option<usize>,
    /// Why the last action didn't work. Cleared by the next key.
    pub error: Option<String>,
    /// YouTube tab: selected row: PROFILE, CLEAN, then the cached songs.
    pub yt_row: usize,
    /// First visible song of the list.
    pub yt_top: usize,
    /// What's in the cache, read when the tab is shown (`None`: read it
    /// again).
    pub yt_cache: Option<Vec<Cached>>,
    /// How the cached songs are sorted, and the other way round.
    pub yt_sort: CacheSort,
    pub yt_desc: bool,
    /// `h` / `l` on a song too long to show: columns of its name skipped.
    pub yt_scroll: usize,
    /// Asking whether to empty the whole cache.
    pub confirm_clear: bool,
    /// Choosing the YouTube profile.
    pub picker: Option<ProfilePicker>,
    /// Opened by `␣ y p` for the picker alone: closes once it's done.
    pub quick: bool,
    /// Language tab: the selected language (index into `Lang::ALL`).
    pub language: usize,
    /// Theme tab: making or changing one of your themes.
    pub theme_edit: Option<crate::ui::theme_edit::ThemeEditor>,
    /// Theme tab: asking whether to delete this theme of yours.
    pub confirm_delete_theme: Option<usize>,
}

/// The column the cached songs are sorted by (`s` goes to the next).
#[derive(Clone, Copy, PartialEq)]
pub enum CacheSort {
    Title,
    Size,
    Played,
}

impl CacheSort {
    fn next(self) -> Self {
        match self {
            Self::Title => Self::Size,
            Self::Size => Self::Played,
            Self::Played => Self::Title,
        }
    }

    /// Which way it sorts at first: A to Z, the biggest or the latest first.
    fn desc(self) -> bool {
        self != Self::Title
    }
}

/// Settings → YouTube → Profile: the browser profiles found here, then
/// the other ways to give one.
pub struct ProfilePicker {
    pub found: Vec<BrowserProfile>,
    pub row: usize,
}

/// A row of the profile picker.
#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    Found(usize),
    File,
    Type,
    None,
}

impl ProfilePicker {
    /// The browser profiles on this machine, the current one selected.
    pub fn new(current: &str) -> Self {
        let found = youtube::browser_profiles();
        let row = found.iter().position(|p| p.profile == current).unwrap_or(0);
        Self { found, row }
    }

    pub fn rows(&self) -> usize {
        self.found.len() + 3
    }

    pub fn pick(&self, row: usize) -> Pick {
        match row.checked_sub(self.found.len()) {
            None => Pick::Found(row),
            Some(0) => Pick::File,
            Some(1) => Pick::Type,
            Some(_) => Pick::None,
        }
    }

    pub fn move_by(&mut self, delta: isize) {
        self.row = (self.row as isize).saturating_add(delta).clamp(0, self.rows() as isize - 1) as usize;
    }
}

impl SettingsDialog {
    pub fn new(theme: usize) -> Self {
        Self {
            tab: GENERAL,
            section: LIBRARY,
            folder: 0,
            theme,
            theme_top: 0,
            radio_row: RECORD_DIR,
            playback_row: FADE_OUT,
            adding: None,
            confirm_remove: None,
            error: None,
            yt_row: 0,
            yt_top: 0,
            yt_cache: None,
            yt_sort: CacheSort::Played,
            yt_desc: true,
            yt_scroll: 0,
            confirm_clear: false,
            picker: None,
            quick: false,
            theme_edit: None,
            confirm_delete_theme: None,
            language: crate::i18n::Lang::ALL.iter().position(|l| *l == crate::i18n::current()).unwrap_or(0),
        }
    }

    /// What's shown: the tab's page, or on the General tab the section
    /// the selected row is in.
    pub fn page(&self) -> usize {
        if self.tab == GENERAL { self.section } else { TAB_PAGES[self.tab] }
    }

    /// Show `page`: its tab, and on General its section.
    pub fn show(&mut self, page: usize) {
        if matches!(page, LIBRARY | RADIO | PLAYBACK) {
            self.tab = GENERAL;
            self.section = page;
        } else {
            self.tab = TAB_PAGES.iter().position(|&p| p == page).unwrap_or(GENERAL);
        }
    }

    /// General's rows, top to bottom: the folders and "+ Add folder", the
    /// two of Recordings, the four of Player. Which one is selected.
    pub fn general_row(&self, folders: usize) -> usize {
        match self.section {
            LIBRARY => self.folder,
            RADIO => folders + 1 + self.radio_row,
            _ => folders + 3 + self.playback_row,
        }
    }

    /// Select General's row `row` (see `general_row`), and its section.
    pub fn select_general(&mut self, row: usize, folders: usize) {
        let row = row.min(folders + 6);
        if row <= folders {
            self.section = LIBRARY;
            self.folder = row;
        } else if row <= folders + 2 {
            self.section = RADIO;
            self.radio_row = row - folders - 1;
        } else {
            self.section = PLAYBACK;
            self.playback_row = row - folders - 3;
        }
    }

    /// j / k on the General tab: from section to section.
    pub fn move_general(&mut self, delta: isize, folders: usize) {
        let row = (self.general_row(folders) as isize).saturating_add(delta).clamp(0, folders as isize + 6);
        self.select_general(row as usize, folders);
    }

    /// The cached song selected in the YouTube tab.
    pub fn yt_selected(&self) -> Option<&Cached> {
        self.yt_cache.as_ref()?.get(self.yt_row.checked_sub(YT_ROWS)?)
    }

    /// Move the YouTube tab's selection by `delta`, within its rows.
    pub fn move_yt(&mut self, delta: isize) {
        let n = self.yt_cache.as_ref().map_or(0, Vec::len);
        let last = (n + YT_ROWS - 1) as isize;
        let row = (self.yt_row as isize).saturating_add(delta).clamp(0, last) as usize;
        if row != self.yt_row {
            self.yt_scroll = 0;
        }
        self.yt_row = row;
    }

    /// `s`: sort the cached songs by the next column.
    pub fn next_yt_sort(&mut self) {
        self.yt_sort = self.yt_sort.next();
        self.yt_desc = self.yt_sort.desc();
        self.sort_yt();
    }

    /// `S`: sort them the other way round.
    pub fn flip_yt_sort(&mut self) {
        self.yt_desc = !self.yt_desc;
        self.sort_yt();
    }

    /// Sort the cached songs as chosen, the selected one staying selected.
    pub fn sort_yt(&mut self) {
        let sel = self.yt_selected().map(|s| s.track.clone());
        let (by, desc) = (self.yt_sort, self.yt_desc);
        let Some(songs) = &mut self.yt_cache else { return };
        songs.sort_by(|a, b| {
            let o = match by {
                CacheSort::Title => song_name(a).to_lowercase().cmp(&song_name(b).to_lowercase()),
                CacheSort::Size => a.bytes.cmp(&b.bytes),
                CacheSort::Played => a.played.cmp(&b.played),
            };
            let o = if desc { o.reverse() } else { o };
            o.then_with(|| a.track.id.cmp(&b.track.id))
        });
        if let Some(at) = sel.and_then(|t| songs.iter().position(|s| s.track == t)) {
            self.yt_row = at + YT_ROWS;
        }
    }

    /// `h` / `l` on a song: show more of the left or right of its name.
    pub fn scroll_yt(&mut self, delta: isize) {
        if self.yt_selected().is_some() {
            self.yt_scroll = (self.yt_scroll as isize).saturating_add(delta).max(0) as usize;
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

/// The YouTube profile as shown and edited: a file's path from `~`.
pub fn shown_profile(profile: &str) -> String {
    if profile.contains('/') { tilde(Path::new(profile)) } else { profile.to_string() }
}

/// Tab in the path field: complete the last part of the path with the
/// folders (and with `files`, files too) that start with it, as far as
/// they all agree (like a shell). Returns how many matched.
pub fn complete(field: &mut Field, files: bool) -> usize {
    let text = field.text.clone();
    // Split "~/Mu" into the folder to look in ("~/") and the start of a
    // name ("Mu").
    let (dir_text, start) = match text.rfind('/') {
        Some(i) => (&text[..=i], &text[i + 1..]),
        None => ("", text.as_str()),
    };
    let dir = if dir_text.is_empty() { expand(".") } else { expand(dir_text) };
    let Ok(entries) = std::fs::read_dir(&dir) else { return 0 };
    let mut names: Vec<(String, bool)> = entries
        .flatten()
        // is_dir follows symlinks, so a link to another drive counts.
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path().is_dir()))
        .filter(|(_, dir)| files || *dir)
        // Hidden folders only when asked for with a dot.
        .filter(|(n, _)| n.starts_with(start) && (start.starts_with('.') || !n.starts_with('.')))
        .collect();
    names.sort();
    let Some((first, first_dir)) = names.first().cloned() else { return 0 };
    // The longest start all the names share.
    let mut common = first.clone();
    for (n, _) in &names[1..] {
        let same = common.chars().zip(n.chars()).take_while(|(a, b)| a == b).count();
        common = common.chars().take(same).collect();
    }
    let mut done = format!("{dir_text}{common}");
    if names.len() == 1 && first_dir {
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
    /// Rows Larry is up for a hop (0 or 1), see `App::larry_lift`.
    pub larry_lift: u16,
    pub folders: Vec<FolderInfo>,
    /// The session scans folders from the command line, not these.
    pub from_cli: bool,
    pub current_theme: usize,
    pub glyphs: crate::ui::glyphs::Mode,
    /// Where recordings go, and whether that's the default folder.
    pub record_dir: PathBuf,
    pub record_default: bool,
    pub back_minutes: u32,
    /// Tenths of a second.
    pub fade_out: u16,
    pub crossfade: u16,
    pub larry_animation: bool,
    /// Asking GitHub for a newer version, and the newer one it found.
    pub check_updates: bool,
    pub newer_version: Option<String>,
    /// Days unplayed before a cached online song is deleted (0: never).
    pub yt_clean_days: u32,
    /// The YouTube profile (empty: none), and how it's shown.
    pub yt_profile: String,
    pub yt_profile_label: String,
    pub sc_user: String,
    /// For the About tab: the version (with the platform), where the
    /// config and the data are, and the terminal's size and abilities.
    pub version: String,
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub terminal: String,
}

pub fn draw(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    d: &mut SettingsDialog,
    view: &View,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let width = (area.width * 3 / 4).max(WIDTH).min(area.width);
    let height = HEIGHT.min(area.height.saturating_sub(2).max(5));
    let [row] = Layout::vertical([Constraint::Length(height)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let page = d.page();
    let hint = if d.adding.is_some() && page != LIBRARY {
        t!(" Tab complete · Enter save · Esc cancel ")
    } else if d.adding.is_some() {
        t!(" Tab complete · Enter add · Esc cancel ")
    } else if d.confirm_remove.is_some() {
        t!(" y remove · n keep ")
    } else if page == LIBRARY {
        t!(" a add · d remove · Tab next · Esc close ")
    } else if page == RADIO {
        t!(" Enter edit · d default · - + minutes · Esc close ")
    } else if page == PLAYBACK && matches!(d.playback_row, LARRY_ANIMATION | UPDATE_CHECK) {
        t!(" j k move · Enter on / off · Esc close ")
    } else if page == PLAYBACK {
        t!(" j k move · - + 0.1 s · d off · Esc close ")
    } else if page == THEME && d.theme_edit.as_ref().is_some_and(|e| e.row == crate::ui::theme_edit::FILE) {
        t!(" h l move · v select · y copy · ↑ ↓ fields · Enter save · Esc cancel ")
    } else if page == THEME && d.theme_edit.is_some() {
        t!(" ↑ ↓ Tab fields · Enter save · Esc cancel ")
    } else if page == THEME && d.confirm_delete_theme.is_some() {
        t!(" y delete · n keep ")
    } else if d.confirm_clear {
        t!(" y delete all · n keep ")
    } else if page == YOUTUBE && d.picker.is_some() {
        t!(" Enter choose · Esc back ")
    } else if page == YOUTUBE && d.yt_row == SC_USER {
        t!(" Enter edit · d none · Esc close ")
    } else if page == YOUTUBE && d.yt_row == PROFILE {
        t!(" Enter choose · d none · Esc close ")
    } else if page == YOUTUBE && d.yt_row == CLEAN {
        t!(" - + days · D delete all · Esc close ")
    } else if page == YOUTUBE {
        t!(" s sort · S reverse · h l scroll · d delete · D delete all · Esc close ")
    } else if page == LANGUAGE {
        t!(" Enter apply · Tab next · Esc close ")
    } else if page == ABOUT {
        t!(" Tab next · Esc close ")
    } else {
        t!(" Enter apply · n new · c copy · e edit · d delete · i icons · Esc close ")
    };
    let block = dialog_box(t, t!(" Settings "))
        .title_bottom(Line::from(hint.fg(t.dim)).right_aligned());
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
            .chain(tabs(t, &TABS.map(crate::i18n::tr), d.tab, true).spans)
            .collect::<Vec<_>>(),
    );
    let tab_hits = std::iter::once(None).chain((0..TABS.len()).map(|i| Some(Hit::SettingsTab(i))));
    line_hits(hits, tab_row, &tab_line, tab_hits);
    frame.render_widget(tab_line, tab_row);

    match page {
        LIBRARY | RADIO | PLAYBACK => draw_general(t, frame, body, d, view, hits),
        ABOUT => draw_about(t, frame, body, view, hits),
        LANGUAGE => draw_languages(t, frame, body, d, hits),
        YOUTUBE => draw_youtube(t, frame, body, d, view, hits),
        _ => draw_themes(t, frame, body, d, view, hits),
    }
}

/// A section of the General tab: its title and rows (`rows` says which
/// lines are rows, to select and tap), and the notes on its selected row,
/// shown under all three.
struct Section<'a> {
    lines: Vec<Line<'a>>,
    rows: Vec<usize>,
    notes: Vec<Line<'a>>,
}

/// The General tab: Music folders, Recordings and Fades one under the
/// other, then the notes on the selected row and what went wrong.
fn draw_general(t: &Theme, frame: &mut Frame, area: Rect, d: &SettingsDialog, view: &View, hits: &mut Vec<(Rect, Hit)>) {
    let w = area.width as usize;
    let sections = [
        library_section(t, d, &view.folders, view.from_cli, w),
        radio_section(t, d, view, w),
        playback_section(t, d, view, w),
    ];
    let mut lines = Vec::new();
    let mut row = 0;
    let mut notes = Vec::new();
    for (k, sec) in sections.into_iter().enumerate() {
        if k > 0 {
            lines.push(Line::default());
        }
        let first = lines.len();
        // Taps on rows count across all three, as `general_row` does.
        for &i in &sec.rows {
            let y = area.y + (first + i) as u16;
            if y < area.bottom() {
                hits.push((Rect { y, height: 1, ..area }, Hit::SettingsRow(row)));
            }
            row += 1;
        }
        lines.extend(sec.lines);
        if [LIBRARY, RADIO, PLAYBACK][k] == d.section {
            notes = sec.notes;
        }
    }
    lines.push(Line::default());
    lines.extend(notes);
    if let Some(e) = &d.error {
        lines.push(Line::default());
        lines.push(Line::from(format!("  {e}").fg(crate::radio::art::REC_RED)));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn library_section<'a>(t: &Theme, d: &SettingsDialog, folders: &[FolderInfo], from_cli: bool, w: usize) -> Section<'a> {
    let active = d.section == LIBRARY && d.adding.is_none();
    let mut lines = vec![Line::from(t!(" Music folders").fg(t.accent).bold())];
    for (i, f) in folders.iter().enumerate() {
        let selected = active && i == d.folder;
        let (right, right_color) = if !f.exists {
            (t!("not found").to_string(), crate::radio::art::REC_RED)
        } else {
            (t!("{n} tracks", n = thousands(f.tracks)), t.dim)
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
    let on_add = d.section == LIBRARY && d.folder == folders.len();
    let add = Line::from(t!("  + Add folder")).fg(if on_add { t.accent } else { t.muted });
    lines.push(if on_add && d.adding.is_none() { add.bg(t.surface) } else { add });
    let rows = (1..=folders.len() + 1).collect();

    let mut notes = Vec::new();
    if d.section != LIBRARY {
    } else if let Some(field) = &d.adding {
        notes.push(field_line(t, t!("Path"), 6, field, true, w.saturating_sub(10)));
        notes.push(Line::from(t!("  A folder with music in it; subfolders count too").fg(t.dim)));
    } else if let Some(i) = d.confirm_remove
        && let Some(f) = folders.get(i)
    {
        let path = shorten(&tilde(&f.path), w.saturating_sub(12));
        notes.push(Line::from(t!("  Remove {path}?", path = path).fg(t.fg).bold()));
        notes.push(Line::from(
            t!("  Its {n} tracks leave the library, with their play counts.", n = thousands(f.tracks))
                .fg(t.muted),
        ));
        notes.push(Line::from(t!("  The files themselves stay where they are.").fg(t.dim)));
        notes.push(Line::default());
        notes.push(Line::from(vec![
            Span::from("  y").fg(t.accent).bold(),
            Span::from(t!(" remove    ")).fg(t.dim),
            Span::from("n").fg(t.accent).bold(),
            Span::from(t!(" keep it")).fg(t.dim),
        ]));
    } else {
        notes.push(Line::from(t!("  Changes rescan the library right away.").fg(t.dim)));
        if from_cli {
            notes.push(Line::from(
                t!("  This session scans the folders given on the command line;").fg(t.dim),
            ));
            notes.push(Line::from(t!("  a change here switches to these.").fg(t.dim)));
        }
    }
    Section { lines, rows, notes }
}

/// A row of Recordings or Fades: the label, the value, a note on the
/// right.
fn setting_line<'a>(t: &Theme, selected: bool, label: &str, value: String, note: &str, w: usize) -> Line<'a> {
    // The label in 16 columns, and always a space after it, even when a
    // translation is longer.
    let label = format!("  {label:<15} ");
    let label_w = cols(&label);
    let value = shorten(&value, w.saturating_sub(note.chars().count() + label_w + 4));
    let pad = w.saturating_sub(label_w + value.chars().count() + note.chars().count() + 2);
    let line = Line::from(vec![
        Span::from(label).fg(if selected { t.accent } else { t.muted }).bold(),
        Span::from(value).fg(t.fg),
        Span::raw(" ".repeat(pad)),
        Span::from(note.to_string()).fg(t.dim),
        Span::raw("  "),
    ]);
    if selected { line.bg(t.surface) } else { line }
}

fn radio_section<'a>(t: &Theme, d: &SettingsDialog, view: &View, w: usize) -> Section<'a> {
    let active = d.section == RADIO && d.adding.is_none();
    let lines = vec![
        Line::from(t!(" Recordings").fg(t.accent).bold()),
        setting_line(
            t,
            active && d.radio_row == RECORD_DIR,
            t!("Folder"),
            tilde(&view.record_dir),
            if view.record_default { t!("default") } else { "" },
            w,
        ),
        setting_line(
            t,
            active && d.radio_row == BACK_MINUTES,
            t!("From back"),
            t!("{n} min", n = view.back_minutes),
            "- +",
            w,
        ),
    ];
    let mut notes = Vec::new();
    if d.section != RADIO {
    } else if let Some(field) = &d.adding {
        notes.push(field_line(t, t!("Path"), 6, field, true, w.saturating_sub(10)));
        notes.push(Line::from(t!("  Created on the first recording if it isn't there yet").fg(t.dim)));
        notes.push(Line::from(t!("  Empty: back to the default folder").fg(t.dim)));
    } else if d.radio_row == RECORD_DIR {
        notes.push(Line::from(t!("  Where r and R in the Radio tab save their files,").fg(t.dim)));
        notes.push(Line::from(t!("  named after the station, song and time.").fg(t.dim)));
    } else {
        notes.push(Line::from(t!("  How far back R starts a recording. The radio keeps").fg(t.dim)));
        notes.push(Line::from(t!("  that much audio, so a change counts from the next").fg(t.dim)));
        notes.push(Line::from(t!("  station you tune in.").fg(t.dim)));
    }
    Section { lines, rows: vec![1, 2], notes }
}

fn playback_section<'a>(t: &Theme, d: &SettingsDialog, view: &View, w: usize) -> Section<'a> {
    let active = d.section == PLAYBACK;
    let secs = |tenths: u16| {
        if tenths == 0 { t!("off").to_string() } else { format!("{} s", crate::config::settings::tenths(tenths)) }
    };
    let lines = vec![
        Line::from(t!(" Player").fg(t.accent).bold()),
        setting_line(t, active && d.playback_row == FADE_OUT, t!("Fade out"), secs(view.fade_out), "- +", w),
        setting_line(t, active && d.playback_row == CROSSFADE, t!("Crossfade"), secs(view.crossfade), "- +", w),
        setting_line(
            t,
            active && d.playback_row == LARRY_ANIMATION,
            t!("Larry moves"),
            if view.larry_animation { t!("on") } else { t!("off") }.to_string(),
            "⏎",
            w,
        ),
        setting_line(
            t,
            active && d.playback_row == UPDATE_CHECK,
            t!("Update check"),
            if view.check_updates { t!("on") } else { t!("off") }.to_string(),
            "⏎",
            w,
        ),
    ];
    let help: &[&str] = if !active {
        &[]
    } else if d.playback_row == UPDATE_CHECK {
        &[
            t!("  Once a day, ask GitHub whether there's a newer version,"),
            t!("  and say so here and in About. Nothing is downloaded."),
        ]
    } else if d.playback_row == LARRY_ANIMATION {
        &[
            t!("  Larry, the sheep in place of missing album art, blinks"),
            t!("  and smiles while music plays. Off, he keeps still."),
        ]
    } else if d.playback_row == FADE_OUT {
        &[
            t!("  How long pause and stop take to fade to silence,"),
            t!("  0 to 5 s. Play always starts right away, at full volume."),
        ]
    } else {
        &[
            t!("  How long one track fades into the next, 0 to 5 s."),
            t!("  Only when a track plays to its end, not on next / prev,"),
            t!("  and not after the last track (it plays out as it is)."),
        ]
    };
    let notes = help.iter().map(|&l| Line::from(l.fg(t.dim))).collect();
    Section { lines, rows: vec![1, 2, 3, 4], notes }
}

/// The About tab: the name and version, who made it and where it lives,
/// then where this install keeps its files and what this terminal can do,
/// for a bug report.
fn draw_about(t: &Theme, frame: &mut Frame, area: Rect, view: &View, hits: &mut Vec<(Rect, Hit)>) {
    let w = area.width as usize;
    let row = |label: &str, value: String| {
        let value = shorten(&value, w.saturating_sub(16));
        Line::from(vec![Span::from(format!("  {label:<12}")).fg(t.muted).bold(), Span::from(value).fg(t.fg)])
    };
    let mut lines = vec![
        Line::default(),
        Line::from("Tuinamp Jukebox".fg(t.accent).bold()).centered(),
        Line::from(view.version.clone().fg(t.fg)).centered(),
        Line::default(),
    ];
    // A newer version: what it is and where to get it, under this one's.
    if let Some(v) = &view.newer_version {
        lines.push(Line::from(t!("New version: {version}", version = v).fg(t.accent).bold()).centered());
        lines.push(Line::from(crate::system::update::RELEASES.fg(t.fg)).centered());
        lines.push(Line::from(t!("Update it the way you installed it (winget, apt, the AppImage…).").fg(t.dim)).centered());
        lines.push(Line::default());
    }
    lines.extend([
        Line::from(t!("A music player for the terminal, in the spirit of Winamp and Musicmatch.").fg(t.muted)).centered(),
        Line::default(),
        row(t!("Author"), "Giquo".into()),
        row(t!("Source"), crate::app::REPO_URL.into()),
        row(t!("License"), env!("CARGO_PKG_LICENSE").into()),
        Line::default(),
        row(t!("Config"), tilde(&view.config_file)),
        row(t!("Data"), tilde(&view.data_dir)),
        row(t!("Terminal"), view.terminal.clone()),
        Line::default(),
        Line::from(t!("  Built with ratatui, rodio, symphonia, lofty and image;").fg(t.dim)),
        Line::from(t!("  YouTube and SoundCloud through yt-dlp.").fg(t.dim)),
        Line::from(t!("  Sound effects from Pixabay: Maria Malm, P F, Universfield.").fg(t.dim)),
    ]);
    // Larry on top, happy, where there's room for him and all of it. The
    // text keeps his rows free, and he's drawn over them, so he can hop
    // (a row up) and be clicked.
    let larry = area.height as usize >= lines.len() + crate::ui::larry::HEIGHT as usize;
    if larry {
        lines.splice(1..1, (0..crate::ui::larry::HEIGHT).map(|_| Line::default()));
    }
    frame.render_widget(Paragraph::new(lines), area);
    if larry {
        let (w, h) = (crate::ui::larry::WIDTH, crate::ui::larry::HEIGHT);
        let at = Rect {
            x: area.x + area.width.saturating_sub(w) / 2,
            y: area.y + 1 - view.larry_lift.min(1),
            width: w.min(area.width),
            height: h,
        };
        let rows: Vec<Line> = crate::ui::larry::rows(crate::ui::larry::EYES_HAPPY)
            .into_iter()
            .map(|r| Line::from(r.fg(t.muted)))
            .collect();
        frame.render_widget(Paragraph::new(rows), at);
        hits.push((at, Hit::Larry));
    }
}

/// "after 30 days unplayed" / "never".
pub fn clean_days(days: u32) -> String {
    match days {
        0 => t!("never").into(),
        1 => t!("after 1 day unplayed").into(),
        d => t!("after {d} days unplayed", d = d),
    }
}

/// How long ago, roughly: "today", "3 d ago", "5 mo ago".
fn ago(t: std::time::SystemTime) -> String {
    let days = t.elapsed().map_or(0, |e| e.as_secs() / (24 * 60 * 60));
    match days {
        0 => t!("today").into(),
        1..=59 => t!("{days} d ago", days = days),
        60..=729 => t!("{n} mo ago", n = days / 30),
        _ => t!("{n} y ago", n = days / 365),
    }
}

fn draw_youtube(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    d: &mut SettingsDialog,
    view: &View,
    hits: &mut Vec<(Rect, Hit)>,
) {
    if let Some(picker) = &d.picker {
        return draw_picker(t, frame, area, picker, &view.yt_profile, hits);
    }
    let w = area.width as usize;
    let songs = d.yt_cache.as_deref().unwrap_or_default();
    let total: u64 = songs.iter().map(|s| s.bytes).sum();
    let row = |i: usize, label: &str, value: Span<'static>, keys: &'static str| {
        let selected = d.yt_row == i && !d.confirm_clear;
        let pad = w.saturating_sub(18 + value.width() + keys.chars().count() + 2);
        let line = Line::from(vec![
            Span::from(format!("  {label:<16}")).fg(if selected { t.accent } else { t.muted }).bold(),
            value,
            Span::raw(" ".repeat(pad)),
            Span::from(keys).fg(t.dim),
            Span::raw("  "),
        ]);
        if selected { line.bg(t.surface) } else { line }
    };
    // The sites' names aren't translated.
    let editing = |row: usize| d.adding.as_ref().filter(|_| d.yt_row == row);
    let profile = match (editing(PROFILE), view.yt_profile.as_str()) {
        (Some(field), _) => field_line(t, "YouTube", 16, field, true, w.saturating_sub(20)),
        (None, "") => row(PROFILE, "YouTube", Span::from(t!("none")).fg(t.dim), t!("Enter")),
        (None, _) => {
            let label = shorten(&view.yt_profile_label, w.saturating_sub(28));
            row(PROFILE, "YouTube", Span::from(label).fg(t.fg), t!("Enter"))
        }
    };
    let sc_user = match (editing(SC_USER), view.sc_user.as_str()) {
        (Some(field), _) => field_line(t, "SoundCloud", 16, field, true, w.saturating_sub(20)),
        (None, "") => row(SC_USER, "SoundCloud", Span::from(t!("none")).fg(t.dim), t!("Enter")),
        (None, user) => row(SC_USER, "SoundCloud", Span::from(shorten(user, w.saturating_sub(28))).fg(t.fg), t!("Enter")),
    };
    // What the selected one is.
    let help: [&str; 2] = match (d.yt_row, d.adding.is_some()) {
        (SC_USER, true) => [t!("  The name in soundcloud.com/name, or a link to the page."), t!("  Empty: none.")],
        (SC_USER, false) => [t!("  Whose likes and playlists show under Online: the name"), t!("  in soundcloud.com/name, yours or anybody's.")],
        (_, true) => [t!("  A browser's name, or a cookies.txt file (Tab completes)."), t!("  Empty: no profile.")],
        (_, false) => [t!("  For your likes and playlists: the browser profile you're"), t!("  signed in to YouTube with, or a cookies.txt (see ?).")],
    };
    let mut lines = vec![
        Line::from(t!(" Your accounts").fg(t.accent).bold()),
        profile,
        sc_user,
        Line::from(help[0].fg(t.dim)),
        Line::from(help[1].fg(t.dim)),
        Line::default(),
        Line::from(t!(" Cache").fg(t.accent).bold()),
        row(CLEAN, t!("Clean up"), Span::from(clean_days(view.yt_clean_days)).fg(t.fg), "- +"),
        Line::from(t!("  At startup, songs not played that long are deleted;").fg(t.dim)),
        Line::from(t!("  they download again if they play.").fg(t.dim)),
        Line::default(),
    ];
    hits.push((Rect { y: area.y + 1, height: 1, ..area }, Hit::SettingsRow(PROFILE)));
    hits.push((Rect { y: area.y + 2, height: 1, ..area }, Hit::SettingsRow(SC_USER)));
    hits.push((Rect { y: area.y + 7, height: 1, ..area }, Hit::SettingsRow(CLEAN)));
    let summary = match songs.len() {
        0 => t!("Nothing in it").to_string(),
        1 => t!("1 song · {size}", size = online::size(total)),
        n => t!("{n} songs · {size}", n = thousands(n), size = online::size(total)),
    };
    let dir = shorten(&tilde(&online::cache_root()), w.saturating_sub(summary.chars().count() + 6));
    let pad = w.saturating_sub(summary.chars().count() + dir.chars().count() + 5);
    lines.push(Line::from(vec![
        Span::from(format!(" {summary}")).fg(t.accent).bold(),
        Span::raw(" ".repeat(pad)),
        Span::from(dir).fg(t.dim),
        Span::raw("  "),
    ]));
    if !songs.is_empty() && !d.confirm_clear {
        let arrow = |by: CacheSort| match (d.yt_sort == by, d.yt_desc) {
            (false, _) => " ",
            (true, true) => "▼",
            (true, false) => "▲",
        };
        let name = t!("Song {arrow}", arrow = arrow(CacheSort::Title));
        let pad = w.saturating_sub(SONG_RIGHT + 6 + cols(&name));
        let size = t!("{arrow} Size", arrow = arrow(CacheSort::Size));
        let played = t!("{arrow} Played", arrow = arrow(CacheSort::Played));
        let line = format!("    {name}{}  {size:>7}  {played:>9}  ", " ".repeat(pad));
        lines.push(Line::from(line.fg(t.muted)));
    }

    if d.confirm_clear {
        lines.push(Line::default());
        let what = match songs.len() {
            1 => t!("the 1 song").to_string(),
            n => t!("all {n} songs", n = n),
        };
        lines.push(Line::from(t!("  Delete {what} ({size})?", what = what, size = online::size(total)).fg(t.fg).bold()));
        lines.push(Line::from(t!("  The one playing (or downloading) stays. Playlists").fg(t.muted)));
        lines.push(Line::from(t!("  keep them; they download again when they play.").fg(t.muted)));
        lines.push(Line::default());
        lines.push(Line::from(vec![
            Span::from("  y").fg(t.accent).bold(),
            Span::from(t!(" delete all    ")).fg(t.dim),
            Span::from("n").fg(t.accent).bold(),
            Span::from(t!(" keep them")).fg(t.dim),
        ]));
        frame.render_widget(Paragraph::new(lines), area);
        return;
    }

    // The songs, scrolled so the selected one shows.
    let list_y = area.y + lines.len() as u16;
    // Room for the songs, under them the total, and an error if any.
    let below = if songs.is_empty() { 0 } else { 1 } + if d.error.is_some() { 2 } else { 0 };
    let room = (area.bottom().saturating_sub(list_y) as usize).saturating_sub(below);
    if let Some(sel) = d.yt_row.checked_sub(YT_ROWS) {
        if sel < d.yt_top {
            d.yt_top = sel;
        }
        if room > 0 && sel >= d.yt_top + room {
            d.yt_top = sel + 1 - room;
        }
    }
    d.yt_top = d.yt_top.min(songs.len().saturating_sub(room));
    // Each song after its site's icon (one column).
    let name_cols = w.saturating_sub(SONG_RIGHT + 6);
    let g = view.glyphs.glyphs();
    for (i, song) in songs.iter().enumerate().skip(d.yt_top).take(room) {
        let selected = d.yt_row == i + YT_ROWS;
        let name = song_name(song);
        // The selected one scrolls sideways (`h` / `l`), up to its end.
        let skip = if selected {
            let w = cols(&name);
            let most = if w <= name_cols { 0 } else { w - name_cols.saturating_sub(1) };
            d.yt_scroll = d.yt_scroll.min(most);
            d.yt_scroll
        } else {
            0
        };
        let shown = fit(&skip_cols(&name, skip), name_cols, skip > 0);
        let pad = name_cols.saturating_sub(cols(&shown));
        let mut line = Line::from(vec![
            Span::from(format!("  {} ", g.source(song.track.source))).fg(t.dim),
            Span::from(shown).fg(t.fg),
            Span::raw(" ".repeat(pad)),
            Span::from(format!("  {:>7}  {:>9}", online::size(song.bytes), ago(song.played))).fg(t.dim),
            Span::raw("  "),
        ]);
        if selected {
            line = line.bg(t.surface);
        }
        let y = list_y + (i - d.yt_top) as u16;
        hits.push((Rect { y, height: 1, ..area }, Hit::SettingsRow(i + YT_ROWS)));
        lines.push(line);
    }
    // The total, under the sizes: "  Total ─────── 84 MB            ".
    if !songs.is_empty() {
        let size = format!("{:>7}", online::size(total));
        let rule = w.saturating_sub(size.chars().count() + 9 + 13);
        lines.push(Line::from(vec![
            Span::from(t!("  Total ")).fg(t.accent).bold(),
            Span::from("─".repeat(rule)).fg(t.dim),
            Span::raw(" "),
            Span::from(size).fg(t.fg).bold(),
            Span::raw(" ".repeat(13)),
        ]));
    }
    if let Some(e) = &d.error {
        lines.push(Line::default());
        lines.push(Line::from(format!("  {e}").fg(crate::radio::art::REC_RED)));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

/// Choosing the YouTube profile: the browser profiles found here first.
fn draw_picker(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    p: &ProfilePicker,
    current: &str,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let w = area.width as usize;
    let mut lines = vec![
        Line::from(t!(" Choose your YouTube profile").fg(t.accent).bold()),
        Line::from(t!("  The browser profile you're signed in to YouTube with:").fg(t.dim)),
    ];
    let mut rows: Vec<(usize, String, bool)> = Vec::new();
    for (i, f) in p.found.iter().enumerate() {
        rows.push((i, f.label.clone(), f.profile == current));
    }
    let n = p.found.len();
    if n == 0 {
        lines.push(Line::from(t!("  (none found on this device)").fg(t.muted)));
    }
    let mut row_line = |lines: &mut Vec<Line>, i: usize, label: String, here: bool| {
        let y = area.y + lines.len() as u16;
        if y < area.bottom() {
            hits.push((Rect { y, height: 1, ..area }, Hit::SettingsRow(i)));
        }
        let label = shorten(&label, w.saturating_sub(8));
        let pad = w.saturating_sub(label.chars().count() + 8);
        let mut line = Line::from(vec![
            Span::from(if here { "  ● " } else { "    " }).fg(t.accent),
            Span::from(label).fg(if here { t.accent } else { t.fg }),
            Span::raw(" ".repeat(pad)),
        ]);
        if p.row == i {
            line = line.bg(t.surface);
        }
        lines.push(line);
    };
    for (i, label, here) in rows {
        row_line(&mut lines, i, label, here);
    }
    lines.push(Line::default());
    lines.push(Line::from("  Or:".fg(t.dim)));
    let file_here = !current.is_empty() && !p.found.iter().any(|f| f.profile == current) && current.contains('/');
    row_line(&mut lines, n, t!("A cookies.txt file…").into(), file_here);
    row_line(&mut lines, n + 1, t!("Type it…").into(), false);
    row_line(&mut lines, n + 2, t!("No profile").into(), current.is_empty());
    lines.push(Line::default());
    let help: &[&str] = match p.pick(p.row) {
        Pick::Found(_) => &[
            t!("  yt-dlp reads that profile's cookies to sign in. Sign in"),
            t!("  to youtube.com there first. The browser can stay open."),
        ],
        Pick::File => &[
            t!("  Cookies exported from a browser, for devices without"),
            t!("  one (Termux). ? in the main screen tells how."),
        ],
        Pick::Type => &[
            t!("  A browser as yt-dlp takes it (firefox, chrome:Profile 1…)"),
            t!("  or a file's path."),
        ],
        Pick::None => &[t!("  My YouTube stays empty.")],
    };
    lines.extend(help.iter().map(|&l| Line::from(l.fg(t.dim))));
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_themes(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    d: &mut SettingsDialog,
    view: &View,
    hits: &mut Vec<(Rect, Hit)>,
) {
    if let Some(ed) = &d.theme_edit {
        return crate::ui::theme_edit::draw(t, frame, area, ed);
    }
    let current = view.current_theme;
    let [icons, _, area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    draw_glyph_row(t, frame, icons, view.glyphs, hits);
    // "Delete theme X?", or why a key didn't work, under the list.
    let below = match (d.confirm_delete_theme, &d.error) {
        (Some(i), _) => Some(t!(" Delete the theme {name} (and its file)? y / n", name = theme::get(i).name)),
        (None, Some(e)) => Some(format!(" {e}")),
        (None, None) => None,
    };
    let area = match below {
        Some(text) => {
            let [list, line] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
            frame.render_widget(Line::from(text.fg(t.search).bold()), line);
            list
        }
        None => area,
    };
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

    let name_width = theme::all().iter().map(|th| th.name.chars().count()).max().unwrap_or(0);
    let mut lines = Vec::new();
    for (n, row) in rows.iter().enumerate().skip(d.theme_top).take(height) {
        let y = area.y + (n - d.theme_top) as u16;
        match row {
            ThemeRow::Header(name) => lines.push(Line::from(format!(" {}", crate::i18n::tr(name)).fg(t.accent).bold())),
            ThemeRow::Theme(i) => {
                let th = theme::get(*i);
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

/// Each language by its own name, the one in use marked.
fn draw_languages(t: &Theme, frame: &mut Frame, area: Rect, d: &SettingsDialog, hits: &mut Vec<(Rect, Hit)>) {
    let now = crate::i18n::current();
    let mut lines = Vec::new();
    for (i, lang) in crate::i18n::Lang::ALL.into_iter().enumerate() {
        let on = lang == now;
        let mut line = Line::from(vec![
            Span::raw("  "),
            Span::from(if on { "● " } else { "  " }).fg(t.accent),
            Span::from(lang.name()).fg(if on { t.fg } else { t.muted }),
        ]);
        if i == d.language {
            line = line.bg(t.surface);
        }
        lines.push(line);
        hits.push((Rect { y: area.y + i as u16, height: 1, ..area }, Hit::SettingsRow(i)));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

/// "Icons  ● Nerd Font  ○ Unicode  ○ ASCII", each one clickable, with
/// a sample of the set picked.
fn draw_glyph_row(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    now: crate::ui::glyphs::Mode,
    hits: &mut Vec<(Rect, Hit)>,
) {
    let mut spans = vec![Span::from(t!(" Icons ")).fg(t.accent).bold()];
    let mut picks = vec![None];
    for m in crate::ui::glyphs::Mode::ALL {
        let on = m == now;
        let text = format!("  {} {}", if on { "●" } else { "○" }, m.label());
        spans.push(if on { Span::from(text).fg(t.fg) } else { Span::from(text).fg(t.muted) });
        picks.push(Some(Hit::SettingsGlyphs(m)));
    }
    let g = now.glyphs();
    spans.push(Span::from(format!("    {} {} {} {} {}", g.prev, g.play, g.pause, g.stop, g.next)).fg(t.dim));
    let line = Line::from(spans);
    line_hits(hits, area, &line, picks);
    frame.render_widget(line, area);
}

/// A little preview of a theme in its own colors: text on its background,
/// a selected row, then its accent colors.
pub fn swatch(th: &Theme) -> Vec<Span<'static>> {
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

/// Columns the size and played columns take, with the gaps before them.
const SONG_RIGHT: usize = 2 + 7 + 2 + 9;

/// A cached song as listed: "Title · Channel", or its id.
fn song_name(song: &Cached) -> String {
    match (song.title.as_str(), song.channel.as_str()) {
        ("", _) => song.track.id.clone(),
        (title, "") => title.to_string(),
        (title, channel) => format!("{title} · {channel}"),
    }
}

/// How many columns `s` takes on screen (CJK letters take two).
fn cols(s: &str) -> usize {
    s.chars().map(|c| c.width().unwrap_or(0)).sum()
}

/// `s` without its first `n` columns (a wide letter cut in half goes).
fn skip_cols(s: &str, n: usize) -> String {
    let mut at = 0;
    s.chars()
        .skip_while(|c| {
            let skip = at < n;
            at += c.width().unwrap_or(0);
            skip
        })
        .collect()
}

/// `s` in at most `max` columns, with "…" where it's cut (and at the
/// start, if `cut_start`: it was scrolled).
fn fit(s: &str, max: usize, cut_start: bool) -> String {
    let mut out = String::new();
    let mut used = 0;
    if cut_start && max > 1 {
        out.push('…');
        used = 1;
    }
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        let cw = c.width().unwrap_or(0);
        // Room for this one, and for "…" after it unless it's the last.
        let need = if chars.peek().is_some() { cw + 1 } else { cw };
        if used + need > max {
            if used < max {
                out.push('…');
            }
            break;
        }
        out.push(c);
        used += cw;
    }
    out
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
    fn fit_counts_wide_letters_twice() {
        assert_eq!(fit("abc", 3, false), "abc");
        assert_eq!(fit("abcdef", 4, false), "abc…");
        assert_eq!(fit("ナーヴ・イ", 5, false), "ナー…");
        assert_eq!(cols(&fit("ナーヴ・イ", 6, false)), 5);
        assert_eq!(fit("abcdef", 4, true), "…ab…");
        assert_eq!(skip_cols("ナーヴ", 2), "ーヴ");
        assert_eq!(skip_cols("ナーヴ", 1), "ーヴ");
    }

    #[test]
    fn general_rows_run_across_its_sections() {
        let mut d = SettingsDialog::new(0);
        // Two folders: rows 0 1, "+ Add folder" 2, Recordings 3 4, Player 5 6 7 8.
        for row in 0..9 {
            d.select_general(row, 2);
            assert_eq!(d.general_row(2), row);
        }
        d.select_general(2, 2);
        assert_eq!((d.page(), d.folder), (LIBRARY, 2));
        d.move_general(1, 2);
        assert_eq!((d.page(), d.radio_row), (RADIO, RECORD_DIR));
        d.move_general(2, 2);
        assert_eq!((d.page(), d.playback_row), (PLAYBACK, FADE_OUT));
        d.move_general(isize::MAX / 2, 2);
        assert_eq!((d.page(), d.playback_row), (PLAYBACK, UPDATE_CHECK));
        d.show(ABOUT);
        assert_eq!(d.page(), ABOUT);
        d.show(RADIO);
        assert_eq!((d.tab, d.page()), (GENERAL, RADIO));
    }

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
        assert!(theme::get(d.theme).light);
    }
}
