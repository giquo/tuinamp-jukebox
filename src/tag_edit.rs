//! The tag editor (`i`): one track's tags, or a change to many at once.
//!
//! This file holds the editor's state, reading and writing the files, and
//! drawing the dialog. What a save does to the rest of the app (library,
//! playlist, the track playing) lives in `App` in main.rs.
//!
//! Bulk editing works field by field. A field with the same value on every
//! track shows it; one that differs shows `<multiple values>` and is left
//! alone unless you type in it (or clear it on purpose with Ctrl+u). Title
//! and track number are locked in bulk, because one value for all of them
//! is almost always a mistake; "Number tracks" sets 1…N instead.

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};

use lofty::{
    config::{ParseOptions, ParsingMode, WriteOptions},
    prelude::*,
    probe::Probe,
    tag::{ItemKey, Tag},
};
use rayon::prelude::*;
use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

use crate::{
    Field, Hit, field_line, panel,
    radio::art::REC_RED,
    settings_dialog::{shorten, tilde},
    theme::Theme,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Text,
    /// Digits only, at most this many.
    Number(usize),
    /// On ("1") or off ("").
    Flag,
}

pub struct Def {
    pub label: &'static str,
    pub kind: Kind,
    /// Can be set on several tracks at once.
    pub bulk: bool,
}

pub const TITLE: usize = 0;
pub const ARTIST: usize = 1;
pub const ALBUM_ARTIST: usize = 2;
pub const ALBUM: usize = 3;
pub const YEAR: usize = 4;
pub const GENRE: usize = 5;
pub const TRACK: usize = 6;
pub const TRACK_TOTAL: usize = 7;
pub const DISC: usize = 8;
pub const DISC_TOTAL: usize = 9;
pub const COMPILATION: usize = 10;
/// Number of tag fields.
pub const N: usize = 11;

const fn def(label: &'static str, kind: Kind, bulk: bool) -> Def {
    Def { label, kind, bulk }
}

pub const FIELDS: [Def; N] = [
    def("Title", Kind::Text, false),
    def("Artist", Kind::Text, true),
    def("Album artist", Kind::Text, true),
    def("Album", Kind::Text, true),
    def("Year", Kind::Number(4), true),
    def("Genre", Kind::Text, true),
    def("Track", Kind::Number(3), false),
    def("Track total", Kind::Number(3), true),
    def("Disc", Kind::Number(2), true),
    def("Disc total", Kind::Number(2), true),
    def("Compilation", Kind::Flag, true),
];

/// Width of the labels column.
const LABEL: usize = 14;

/// A file's tags as text, one per field; "" when not set.
pub type Values = [String; N];

/// What the dialog shows about the file itself (read-only).
pub struct FileInfo {
    /// "MP3", "FLAC"... from the extension.
    pub format: String,
    pub duration_ms: u64,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub size: u64,
}

pub struct FileTags {
    pub path: PathBuf,
    pub values: Values,
    pub info: FileInfo,
}

/// Read the tags we edit, straight from the file (not the library cache,
/// which may be behind).
pub fn read(path: &Path) -> Result<FileTags, String> {
    let options = ParseOptions::new()
        .read_cover_art(false)
        .parsing_mode(ParsingMode::Relaxed);
    let tagged = Probe::open(path)
        .and_then(|p| p.options(options).read())
        .map_err(|e| e.to_string())?;
    let mut v: Values = Default::default();
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        let text = |s: Option<Cow<'_, str>>| {
            s.map(|s| s.trim_matches(|c: char| c.is_whitespace() || c == '\0').to_string())
                .unwrap_or_default()
        };
        let num = |n: Option<u32>| n.filter(|&n| n > 0).map(|n| n.to_string()).unwrap_or_default();
        v[TITLE] = text(tag.title());
        v[ARTIST] = text(tag.artist());
        v[ALBUM_ARTIST] = text(tag.get_string(ItemKey::AlbumArtist).map(Into::into));
        v[ALBUM] = text(tag.album());
        v[YEAR] = num(tag.date().map(|d| d.year as u32));
        v[GENRE] = text(tag.genre());
        v[TRACK] = num(tag.track());
        v[TRACK_TOTAL] = num(tag.track_total());
        v[DISC] = num(tag.disk());
        v[DISC_TOTAL] = num(tag.disk_total());
        let comp = tag
            .get_string(ItemKey::FlagCompilation)
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        v[COMPILATION] = if comp { "1".into() } else { String::new() };
    }
    let props = tagged.properties();
    let info = FileInfo {
        format: path
            .extension()
            .map(|e| e.to_string_lossy().to_uppercase())
            .unwrap_or_default(),
        duration_ms: props.duration().as_millis() as u64,
        bitrate: props.audio_bitrate().or(props.overall_bitrate()),
        sample_rate: props.sample_rate(),
        size: std::fs::metadata(path).map_or(0, |m| m.len()),
    };
    Ok(FileTags {
        path: path.to_path_buf(),
        values: v,
        info,
    })
}

/// Write `changes` (field, new value; "" removes it) into the file's main
/// tag, keeping everything else in it (cover art, comments, lyrics...).
pub fn write(path: &Path, changes: &[(usize, String)]) -> Result<(), String> {
    // Cover art is read this time: the tag is written back whole, so
    // anything not read would be lost.
    let options = ParseOptions::new().parsing_mode(ParsingMode::Relaxed);
    let mut tagged = Probe::open(path)
        .and_then(|p| p.options(options).read())
        .map_err(|e| e.to_string())?;
    if tagged.primary_tag().is_none() {
        // No tag of the format's main kind (an MP3 with only ID3v1, say).
        // Start one from what the other tag has, so nothing goes missing.
        let mut tag = Tag::new(tagged.primary_tag_type());
        if let Some(old) = tagged.first_tag() {
            for item in old.items() {
                tag.push(item.clone());
            }
            for pic in old.pictures() {
                tag.push_picture(pic.clone());
            }
        }
        tagged.insert_tag(tag);
    }
    let tag = tagged
        .primary_tag_mut()
        .ok_or("this format can't hold tags")?;
    for (field, value) in changes {
        apply(tag, *field, value.trim());
    }
    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| e.to_string())
}

fn apply(tag: &mut Tag, field: usize, v: &str) {
    let num = v.parse::<u32>().ok().filter(|&n| n > 0);
    let text = (!v.is_empty()).then(|| v.to_string());
    match field {
        TITLE => match text {
            Some(s) => tag.set_title(s),
            None => tag.remove_title(),
        },
        ARTIST => match text {
            Some(s) => tag.set_artist(s),
            None => tag.remove_artist(),
        },
        ALBUM => match text {
            Some(s) => tag.set_album(s),
            None => tag.remove_album(),
        },
        GENRE => match text {
            Some(s) => tag.set_genre(s),
            None => tag.remove_genre(),
        },
        ALBUM_ARTIST => match text {
            Some(s) => {
                tag.insert_text(ItemKey::AlbumArtist, s);
            }
            None => tag.remove_key(ItemKey::AlbumArtist),
        },
        YEAR => match num {
            // Keep the month and day if the date has them.
            Some(y) => {
                let mut date = tag.date().unwrap_or_default();
                date.year = y as u16;
                tag.set_date(date);
            }
            None => tag.remove_date(),
        },
        TRACK => match num {
            Some(n) => tag.set_track(n),
            None => tag.remove_track(),
        },
        TRACK_TOTAL => match num {
            Some(n) => tag.set_track_total(n),
            None => tag.remove_track_total(),
        },
        DISC => match num {
            Some(n) => tag.set_disk(n),
            None => tag.remove_disk(),
        },
        DISC_TOTAL => match num {
            Some(n) => tag.set_disk_total(n),
            None => tag.remove_disk_total(),
        },
        COMPILATION => match text {
            Some(_) => {
                tag.insert_text(ItemKey::FlagCompilation, "1".into());
            }
            None => tag.remove_key(ItemKey::FlagCompilation),
        },
        _ => {}
    }
}

// ───────────────────────────── editor state ─────────────────────────────

/// One field of the form.
pub struct Row {
    /// The value on every file; `None` when the files differ.
    pub orig: Option<String>,
    pub text: Field,
    /// Edited (typed in, cleared or toggled) since the dialog opened.
    pub touched: bool,
}

impl Row {
    /// Will be written: edited, and different from what was there.
    pub fn changed(&self) -> bool {
        self.touched && self.orig.as_deref() != Some(self.text.text.trim())
    }
}

pub enum Ask {
    /// "Change album artist on 14 files?"
    Save,
    /// Esc with unsaved changes.
    Discard,
}

pub enum SaveMsg {
    /// Files written so far.
    Progress(usize),
    Done(Vec<(PathBuf, Result<(), String>)>),
}

pub struct Saving {
    pub total: usize,
    pub done: usize,
    rx: Receiver<SaveMsg>,
}

pub struct TagEditor {
    /// The files being edited, in list order (that's the order "Number
    /// tracks" counts in).
    pub files: Vec<FileTags>,
    /// Files whose tags couldn't be read; they're left out.
    pub unreadable: Vec<(PathBuf, String)>,
    pub rows: Vec<Row>,
    /// Focused row: a field, or `N` for "Number tracks" (bulk only).
    pub focus: usize,
    /// Bulk: set the track numbers to 1…N in list order.
    pub renumber: bool,
    pub ask: Option<Ask>,
    pub saving: Option<Saving>,
    /// After a save: the files that couldn't be written, and why.
    pub failed: Vec<(PathBuf, String)>,
    /// Why the last key didn't do anything. Cleared by the next one.
    pub error: Option<String>,
    /// Single track: play count and when it was last played, from the
    /// library (they belong to TUInamp, not the file).
    pub plays: Option<(u32, Option<i64>)>,
    /// First line shown, when the dialog is taller than the screen.
    pub top: usize,
}

impl TagEditor {
    /// Read `paths` (in parallel: a big selection is many files).
    pub fn open(paths: &[PathBuf]) -> Self {
        let read: Vec<_> = paths.par_iter().map(|p| (p.clone(), read(p))).collect();
        let mut files = Vec::new();
        let mut unreadable = Vec::new();
        for (path, r) in read {
            match r {
                Ok(f) => files.push(f),
                Err(e) => unreadable.push((path, e)),
            }
        }
        let rows = (0..N)
            .map(|i| {
                let first = files.first().map_or("", |f: &FileTags| f.values[i].as_str());
                let same = files.iter().all(|f| f.values[i] == first);
                Row {
                    orig: same.then(|| first.to_string()),
                    text: Field::new(if same { first } else { "" }),
                    touched: false,
                }
            })
            .collect();
        let mut ed = Self {
            files,
            unreadable,
            rows,
            focus: 0,
            renumber: false,
            ask: None,
            saving: None,
            failed: Vec::new(),
            error: None,
            plays: None,
            top: 0,
        };
        if !ed.editable(0) {
            ed.move_focus(1);
        }
        ed
    }

    pub fn bulk(&self) -> bool {
        self.files.len() > 1
    }

    /// Fields, plus "Number tracks" in bulk.
    fn row_count(&self) -> usize {
        N + self.bulk() as usize
    }

    /// The last row that can take the focus: Enter there saves.
    pub fn last_row(&self) -> usize {
        (0..self.row_count()).rev().find(|&i| self.editable(i)).unwrap_or(0)
    }

    /// Can row `i` take the focus?
    pub fn editable(&self, i: usize) -> bool {
        match i {
            N => self.bulk(),
            i if i < N => !self.bulk() || FIELDS[i].bulk,
            _ => false,
        }
    }

    /// Tab / Shift+Tab: the next row that can be edited, going round.
    pub fn move_focus(&mut self, delta: isize) {
        let n = self.row_count() as isize;
        let mut i = self.focus as isize;
        for _ in 0..n {
            i = (i + delta).rem_euclid(n);
            if self.editable(i as usize) {
                self.focus = i as usize;
                return;
            }
        }
    }

    /// Tapped row `i`.
    pub fn tap(&mut self, i: usize) {
        if self.editable(i) {
            if self.focus == i {
                self.toggle();
            }
            self.focus = i;
        }
    }

    fn kind(&self) -> Option<Kind> {
        FIELDS.get(self.focus).map(|d| d.kind)
    }

    /// The focused field, if it takes text.
    fn field(&mut self) -> Option<&mut Row> {
        match self.kind() {
            Some(Kind::Text | Kind::Number(_)) => self.rows.get_mut(self.focus),
            _ => None,
        }
    }

    /// Type into the focused field. Space toggles a flag instead.
    pub fn insert(&mut self, s: &str) {
        match self.kind() {
            Some(Kind::Number(max)) => {
                let Some(row) = self.field() else { return };
                let digits: String = s.chars().filter(char::is_ascii_digit).collect();
                let room = max.saturating_sub(row.text.text.chars().count());
                if digits.is_empty() || room == 0 {
                    return;
                }
                row.text.insert(&digits.chars().take(room).collect::<String>());
                row.touched = true;
            }
            Some(Kind::Text) => {
                let Some(row) = self.field() else { return };
                row.text.insert(s);
                row.touched = true;
            }
            _ if s == " " => self.toggle(),
            _ => {}
        }
    }

    /// Space / Enter on a flag or on "Number tracks".
    pub fn toggle(&mut self) {
        if self.focus == N {
            self.renumber = !self.renumber;
            return;
        }
        if self.kind() == Some(Kind::Flag) {
            let row = &mut self.rows[self.focus];
            // Mixed goes to on first.
            let on = row.orig.is_none() && !row.touched || row.text.text.is_empty();
            row.text = Field::new(if on { "1" } else { "" });
            row.touched = true;
        }
    }

    pub fn backspace(&mut self) {
        if let Some(row) = self.field()
            && row.text.cursor > 0
        {
            row.text.backspace();
            row.touched = true;
        }
    }

    pub fn delete(&mut self) {
        if let Some(row) = self.field()
            && row.text.cursor < row.text.text.chars().count()
        {
            row.text.delete();
            row.touched = true;
        }
    }

    /// Ctrl+u: empty the field. On a field that differs per track, that
    /// clears it on all of them.
    pub fn clear(&mut self) {
        if let Some(row) = self.rows.get_mut(self.focus) {
            row.text = Field::default();
            row.touched = true;
        }
    }

    /// Ctrl+r: back to what the file has.
    pub fn revert(&mut self) {
        if self.focus == N {
            self.renumber = false;
        } else if let Some(row) = self.rows.get_mut(self.focus) {
            row.text = Field::new(row.orig.as_deref().unwrap_or(""));
            row.touched = false;
        }
    }

    /// Move the cursor: -1 / +1, or to the start / end.
    pub fn cursor(&mut self, to: CursorMove) {
        if let Some(row) = self.field() {
            let len = row.text.text.chars().count();
            let c = &mut row.text.cursor;
            *c = match to {
                CursorMove::Left => c.saturating_sub(1),
                CursorMove::Right => (*c + 1).min(len),
                CursorMove::Home => 0,
                CursorMove::End => len,
            };
        }
    }

    /// Labels of the fields that will change, for the confirmation.
    pub fn changed_labels(&self) -> Vec<&'static str> {
        let mut out: Vec<_> = (0..N)
            .filter(|&i| self.rows[i].changed())
            .map(|i| FIELDS[i].label)
            .collect();
        if self.renumber {
            out.push("track numbers");
        }
        out
    }

    pub fn dirty(&self) -> bool {
        self.renumber || self.rows.iter().any(Row::changed)
    }

    /// What to write to each file: only the fields that really differ
    /// from what that file has, and only files with something to change.
    pub fn plan(&self) -> Vec<(PathBuf, Vec<(usize, String)>)> {
        self.files
            .iter()
            .enumerate()
            .filter_map(|(k, f)| {
                let mut changes: Vec<(usize, String)> = (0..N)
                    .filter(|&i| self.rows[i].changed())
                    .map(|i| (i, self.rows[i].text.text.trim().to_string()))
                    .filter(|(i, v)| f.values[*i] != *v)
                    .collect();
                if self.renumber && f.values[TRACK] != (k + 1).to_string() {
                    changes.push((TRACK, (k + 1).to_string()));
                }
                (!changes.is_empty()).then(|| (f.path.clone(), changes))
            })
            .collect()
    }

    /// Write the files on a background thread; `poll` picks up the result.
    pub fn start_save(&mut self) {
        let plan = self.plan();
        if plan.is_empty() {
            self.error = Some("Nothing to change: the files already have these values".into());
            return;
        }
        let (tx, rx) = mpsc::channel();
        let total = plan.len();
        thread::spawn(move || {
            let mut results = Vec::with_capacity(plan.len());
            for (n, (path, changes)) in plan.into_iter().enumerate() {
                let r = write(&path, &changes);
                results.push((path, r));
                let _ = tx.send(SaveMsg::Progress(n + 1));
            }
            let _ = tx.send(SaveMsg::Done(results));
        });
        self.saving = Some(Saving { total, done: 0, rx });
    }

    /// The save's result, once it has finished.
    pub fn poll(&mut self) -> Option<Vec<(PathBuf, Result<(), String>)>> {
        let saving = self.saving.as_mut()?;
        loop {
            match saving.rx.try_recv() {
                Ok(SaveMsg::Progress(n)) => saving.done = n,
                Ok(SaveMsg::Done(results)) => {
                    self.saving = None;
                    return Some(results);
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.saving = None;
                    self.error = Some("Saving stopped unexpectedly".into());
                    return None;
                }
            }
        }
    }
}

pub enum CursorMove {
    Left,
    Right,
    Home,
    End,
}

// ───────────────────────────── drawing ─────────────────────────────

/// Largest size of the dialog; smaller only on a small terminal.
const WIDTH: u16 = 76;

pub fn draw(t: &Theme, frame: &mut Frame, area: Rect, ed: &mut TagEditor, hits: &mut Vec<(Rect, Hit)>) {
    let width = WIDTH.min(area.width);
    let inner_w = width.saturating_sub(2) as usize;
    // Room for "  label" before the box and two spaces after it.
    let box_w = inner_w.saturating_sub(LABEL + 4);

    let mut lines = Vec::new();
    for i in 0..ed.row_count() {
        lines.push(row_line(t, ed, i, box_w));
    }
    lines.push(Line::default());
    lines.extend(info_lines(t, ed, inner_w));
    lines.push(Line::default());
    lines.extend(message_lines(t, ed, inner_w));

    let height = (lines.len() as u16 + 2).min(area.height);
    let [row] = Layout::vertical([Constraint::Length(height)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let title = if ed.bulk() {
        format!(" Edit {} tracks ", ed.files.len())
    } else {
        " Track info ".to_string()
    };
    let hint = if ed.saving.is_some() {
        " Saving… "
    } else if !ed.failed.is_empty() {
        " Esc close "
    } else if ed.ask.is_some() {
        " y yes · n no "
    } else {
        " Tab next · ^s save · Esc close "
    };
    let block = panel(t, &title, true)
        .title_bottom(Line::from(hint.fg(t.dim)).right_aligned())
        .style(Style::new().bg(t.bg).fg(t.fg));
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    hits.push((dialog, Hit::Dialog));

    // Short screen: scroll so the focused row is in view.
    let shown = inner.height as usize;
    if ed.focus < ed.top {
        ed.top = ed.focus;
    } else if ed.focus >= ed.top + shown {
        ed.top = ed.focus + 1 - shown;
    }
    ed.top = ed.top.min(lines.len().saturating_sub(shown));
    for i in ed.top..ed.row_count().min(ed.top + shown) {
        let y = inner.y + (i - ed.top) as u16;
        hits.push((Rect { y, height: 1, ..inner }, Hit::TagRow(i)));
    }
    frame.render_widget(Paragraph::new(lines).scroll((ed.top as u16, 0)), inner);
}

fn row_line(t: &Theme, ed: &TagEditor, i: usize, box_w: usize) -> Line<'static> {
    let focused = ed.focus == i && ed.ask.is_none() && ed.saving.is_none();
    let base = Style::new().bg(t.surface).fg(t.fg);
    let label_style = |changed: bool| {
        Style::new().bold().fg(if focused {
            t.accent
        } else if changed {
            t.search
        } else {
            t.muted
        })
    };
    let label = |text: &str, changed: bool| {
        // A dot in the margin marks what will be written.
        let dot = if changed { '•' } else { ' ' };
        Span::styled(format!(" {dot}{text:<LABEL$}"), label_style(changed))
    };
    let boxed_in = |text: String, style: Style, w: usize| {
        let shown = shorten_end(&text, w);
        let pad = w.saturating_sub(shown.chars().count());
        vec![Span::styled(shown, style), Span::styled(" ".repeat(pad), base)]
    };
    let boxed = |text: String, style: Style| boxed_in(text, style, box_w);

    if i == N {
        let n = ed.files.len();
        let mut spans = vec![label("Number tracks", ed.renumber)];
        let check = if ed.renumber { "[x]" } else { "[ ]" };
        let text = format!("{check} 1–{n} in list order");
        let style = if focused { base.bg(t.accent).fg(t.on_accent) } else { base };
        spans.extend(boxed(text, style));
        return Line::from(spans);
    }
    let def = &FIELDS[i];
    let row = &ed.rows[i];
    let changed = row.changed();

    // Locked in bulk: title, and track unless numbered.
    if !ed.editable(i) {
        let text = match (i, &row.orig) {
            (TRACK, _) if ed.renumber => "1, 2, 3… in list order".to_string(),
            (_, Some(v)) => v.clone(),
            (_, None) => "differs per track".to_string(),
        };
        let mut spans = vec![Span::styled(format!("  {:<LABEL$}", def.label), Style::new().fg(t.dim))];
        let color = if i == TRACK && ed.renumber { t.search } else { t.dim };
        spans.extend(boxed(text, Style::new().bg(t.bg).fg(color)));
        return Line::from(spans);
    }

    if def.kind == Kind::Flag {
        let text = match (row.touched, &row.orig) {
            (false, None) => "[-] some tracks".to_string(),
            _ if row.text.text.is_empty() => "[ ] no".to_string(),
            _ => "[x] yes".to_string(),
        };
        let style = if focused { base.bg(t.accent).fg(t.on_accent) } else { base };
        let mut spans = vec![label(def.label, changed)];
        spans.extend(boxed(text, style));
        return Line::from(spans);
    }

    // Differs per track and cleared with Ctrl+u: say so, as an empty box
    // would look like there's nothing to change.
    if row.orig.is_none() && row.touched && row.text.text.is_empty() && !focused {
        let mut spans = vec![label(def.label, true)];
        spans.extend(boxed("<cleared on all>".into(), base.fg(t.search)));
        return Line::from(spans);
    }

    // Differs per track and not typed in yet.
    if row.orig.is_none() && !row.touched {
        let mut spans = vec![label(def.label, false)];
        if focused {
            // The cursor, then the placeholder in the rest of the box.
            spans.push(Span::styled(" ", base.bg(t.accent)));
            spans.extend(boxed_in("<multiple values>".into(), base.fg(t.dim), box_w.saturating_sub(1)));
        } else {
            spans.extend(boxed("<multiple values>".into(), base.fg(t.dim)));
        }
        return Line::from(spans);
    }

    let mut line = field_line(t, "", 0, &row.text, focused, box_w);
    // field_line starts with its own "  label"; ours goes in its place.
    line.spans[0] = label(def.label, changed);
    line
}

fn info_lines(t: &Theme, ed: &TagEditor, w: usize) -> Vec<Line<'static>> {
    let key = |k: &str| Span::styled(format!("  {k:<LABEL$}"), Style::new().fg(t.dim));
    let room = w.saturating_sub(LABEL + 4);
    let mut out = Vec::new();
    if let [f] = ed.files.as_slice() {
        out.push(Line::from(vec![key("File"), Span::from(shorten(&tilde(&f.path), room)).fg(t.muted)]));
        let i = &f.info;
        let mut parts = vec![i.format.clone(), clock(i.duration_ms / 1000)];
        if let Some(b) = i.bitrate {
            parts.push(format!("{b} kbps"));
        }
        if let Some(r) = i.sample_rate {
            parts.push(format!("{:.1} kHz", r as f64 / 1000.0));
        }
        parts.push(format!("{:.1} MB", i.size as f64 / 1_000_000.0));
        out.push(Line::from(vec![key("Format"), Span::from(parts.join(" · ")).fg(t.muted)]));
        if let Some((n, last)) = ed.plays {
            let text = match (n, last) {
                (0, _) => "never".to_string(),
                (n, Some(at)) => format!("{n} · last {}", ago(at)),
                (n, None) => n.to_string(),
            };
            out.push(Line::from(vec![key("Plays"), Span::from(text).fg(t.muted)]));
        }
    } else {
        let dir = ed.files[0].path.parent();
        let same_dir = ed.files.iter().all(|f| f.path.parent() == dir);
        let where_ = match dir {
            Some(d) if same_dir => shorten(&tilde(d), room.saturating_sub(10)),
            _ => {
                let mut dirs: Vec<_> = ed.files.iter().filter_map(|f| f.path.parent()).collect();
                dirs.sort();
                dirs.dedup();
                format!("in {} folders", dirs.len())
            }
        };
        out.push(Line::from(vec![
            key("Files"),
            Span::from(format!("{} · {where_}", ed.files.len())).fg(t.muted),
        ]));
        let mut formats: Vec<&str> = ed.files.iter().map(|f| f.info.format.as_str()).collect();
        formats.sort();
        formats.dedup();
        let secs: u64 = ed.files.iter().map(|f| f.info.duration_ms / 1000).sum();
        out.push(Line::from(vec![
            key("Format"),
            Span::from(format!("{} · {} total", formats.join(", "), clock(secs))).fg(t.muted),
        ]));
    }
    if !ed.unreadable.is_empty() {
        let n = ed.unreadable.len();
        let s = if n == 1 { "" } else { "s" };
        out.push(Line::from(
            format!("  {n} file{s} can't be read and {} left out", if n == 1 { "is" } else { "are" })
                .fg(REC_RED),
        ));
    }
    out
}

fn message_lines(t: &Theme, ed: &TagEditor, w: usize) -> Vec<Line<'static>> {
    let keys = |pairs: &[(&str, &str)]| {
        let mut spans = vec![Span::raw("  ")];
        for (k, d) in pairs {
            spans.push(Span::from(k.to_string()).fg(t.accent).bold());
            spans.push(Span::from(format!(" {d}    ")).fg(t.dim));
        }
        Line::from(spans)
    };
    if let Some(s) = &ed.saving {
        return vec![Line::from(format!("  Saving {}/{}…", s.done, s.total).fg(t.fg))];
    }
    if !ed.failed.is_empty() {
        let n = ed.failed.len();
        let mut out = vec![Line::from(
            format!("  Couldn't write {n} file{}:", if n == 1 { "" } else { "s" })
                .fg(REC_RED)
                .bold(),
        )];
        for (path, why) in ed.failed.iter().take(4) {
            let name = crate::file_name(path);
            out.push(Line::from(shorten_end(&format!("    {name}: {why}"), w).fg(t.muted)));
        }
        if n > 4 {
            out.push(Line::from(format!("    and {} more", n - 4).fg(t.dim)));
        }
        return out;
    }
    match ed.ask {
        Some(Ask::Save) => {
            let n = ed.plan().len();
            let what = join_labels(&ed.changed_labels());
            let what = format!("{}{}", what[..1].to_uppercase(), &what[1..]);
            return vec![
                Line::from(format!("  Save the changes to {n} file{}?", if n == 1 { "" } else { "s" }).fg(t.fg).bold()),
                Line::from(shorten_end(&format!("  {what}"), w).fg(t.muted)),
                keys(&[("y", "save"), ("n", "keep editing")]),
            ];
        }
        Some(Ask::Discard) => {
            return vec![
                Line::from("  Discard your changes?".fg(t.fg).bold()),
                keys(&[("y", "discard"), ("n", "keep editing")]),
            ];
        }
        None => {}
    }
    if let Some(e) = &ed.error {
        return vec![Line::from(format!("  {e}").fg(REC_RED))];
    }
    // What the focused row does.
    let n = ed.files.len();
    let hint = match ed.rows.get(ed.focus) {
        _ if ed.focus == N => "Space toggles; the track total is a field of its own".to_string(),
        Some(r) if r.orig.is_none() && !r.touched => {
            if FIELDS[ed.focus].kind == Kind::Flag {
                format!("Differs per track · Space sets it on all {n}")
            } else {
                format!("Differs per track · type to set it on all {n} · ^u clears it on all")
            }
        }
        Some(r) if r.orig.is_none() && r.text.text.is_empty() => {
            format!("Will be cleared on all {n} tracks · ^r undo")
        }
        Some(r) if r.changed() => "^r undo this field".to_string(),
        Some(_) if FIELDS[ed.focus].kind == Kind::Flag => "Space toggles".to_string(),
        _ => "Empty removes the tag".to_string(),
    };
    vec![Line::from(format!("  {hint}").fg(t.dim))]
}

/// "album artist, year and genre"
fn join_labels(labels: &[&str]) -> String {
    let lower: Vec<String> = labels.iter().map(|l| l.to_lowercase()).collect();
    match lower.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Cut `s` to `max` chars, with "…" at the end.
fn shorten_end(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn clock(secs: u64) -> String {
    match secs {
        s if s >= 3600 => format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
        s => format!("{}:{:02}", s / 60, s % 60),
    }
}

/// "today", "yesterday", "12 days ago"...
fn ago(at: i64) -> String {
    let days = (crate::library::scan::unix_now() - at).max(0) / 86_400;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        d if d < 60 => format!("{d} days ago"),
        d if d < 730 => format!("{} months ago", d / 30),
        d => format!("{} years ago", d / 365),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, vals: &[(usize, &str)]) -> FileTags {
        let mut values: Values = Default::default();
        for &(i, v) in vals {
            values[i] = v.into();
        }
        FileTags {
            path: path.into(),
            values,
            info: FileInfo {
                format: "MP3".into(),
                duration_ms: 0,
                bitrate: None,
                sample_rate: None,
                size: 0,
            },
        }
    }

    fn editor(files: Vec<FileTags>) -> TagEditor {
        let mut ed = TagEditor::open(&[]);
        let rows = (0..N)
            .map(|i| {
                let first = files[0].values[i].clone();
                let same = files.iter().all(|f| f.values[i] == first);
                Row {
                    orig: same.then(|| first.clone()),
                    text: Field::new(if same { &first } else { "" }),
                    touched: false,
                }
            })
            .collect();
        ed.files = files;
        ed.rows = rows;
        ed
    }

    #[test]
    fn mixed_fields_are_left_alone_until_typed_in() {
        let mut ed = editor(vec![
            file("a.mp3", &[(ALBUM, "X"), (YEAR, "2001"), (TRACK, "1")]),
            file("b.mp3", &[(ALBUM, "X"), (YEAR, "2002"), (TRACK, "2")]),
        ]);
        assert_eq!(ed.rows[ALBUM].orig.as_deref(), Some("X"));
        assert_eq!(ed.rows[YEAR].orig, None);
        assert!(!ed.dirty());

        ed.focus = YEAR;
        ed.insert("1999");
        let plan = ed.plan();
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].1, vec![(YEAR, "1999".to_string())]);
    }

    #[test]
    fn only_files_that_differ_are_written() {
        let mut ed = editor(vec![
            file("a.mp3", &[(GENRE, "Rock")]),
            file("b.mp3", &[(GENRE, "Pop")]),
        ]);
        ed.focus = GENRE;
        ed.insert("Rock");
        let plan = ed.plan();
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].0, PathBuf::from("b.mp3"));
    }

    #[test]
    fn numbers_take_digits_only() {
        let mut ed = editor(vec![file("a.mp3", &[])]);
        ed.focus = YEAR;
        ed.insert("20a01x9");
        assert_eq!(ed.rows[YEAR].text.text, "2001");
    }

    #[test]
    fn renumber_follows_list_order() {
        let mut ed = editor(vec![
            file("a.mp3", &[(TRACK, "1")]),
            file("b.mp3", &[(TRACK, "7")]),
        ]);
        ed.focus = N;
        ed.toggle();
        let plan = ed.plan();
        assert_eq!(plan, vec![(PathBuf::from("b.mp3"), vec![(TRACK, "2".to_string())])]);
    }

    #[test]
    fn clearing_a_mixed_field_clears_it_everywhere() {
        let mut ed = editor(vec![
            file("a.mp3", &[(GENRE, "Rock")]),
            file("b.mp3", &[(GENRE, "Pop")]),
        ]);
        ed.focus = GENRE;
        ed.clear();
        assert_eq!(ed.plan().len(), 2);
        ed.revert();
        assert!(ed.plan().is_empty());
    }

    #[test]
    fn locked_fields_are_skipped_in_bulk() {
        let mut ed = editor(vec![file("a.mp3", &[]), file("b.mp3", &[])]);
        ed.focus = ARTIST;
        ed.move_focus(-1);
        // Title (0) is locked, so Shift+Tab from Artist wraps to the end.
        assert_eq!(ed.focus, N);
        ed.focus = YEAR;
        ed.move_focus(1); // Genre
        ed.move_focus(1); // Track is locked: Track total
        assert_eq!(ed.focus, TRACK_TOTAL);
    }
}
