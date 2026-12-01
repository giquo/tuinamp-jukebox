//! The tag editor (`i`): one track's tags, or a change to many at once.
//!
//! This file holds the editor's state, reading and writing the files, and
//! drawing the dialog. What a save does to the rest of the app (library,
//! playlist, the track playing) lives in `App` (`app/tags.rs`).
//!
//! Bulk editing works field by field. A field with the same value on every
//! track shows it; one that differs shows `<multiple values>` and is left
//! alone unless you type in it (or clear it on purpose with Ctrl+u). Title
//! and track number are locked in bulk, because one value for all of them
//! is almost always a mistake; "Number tracks" sets 1…N instead.
//!
//! Two rows at the bottom work from the file names (see `tag_pattern`):
//! "From file name" reads tags out of each name, and "Rename files" names
//! each file after its tags (the new ones, once saved).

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
    ui::widgets::Field, app::Hit, ui::widgets::dialog_box, ui::widgets::field_line,
    radio::art::REC_RED,
    ui::settings_dialog::{shorten, tilde},
    library::tag_pattern::{self, Pattern},
    ui::theme::Theme,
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
/// The rows after the fields: "Number tracks" (bulk only), then the two
/// file-name helpers.
pub const RENUMBER: usize = N;
pub const FROM_NAME: usize = N + 1;
pub const RENAME: usize = N + 2;
const ROWS: usize = N + 3;

const fn def(label: &'static str, kind: Kind, bulk: bool) -> Def {
    Def { label, kind, bulk }
}

pub const FIELDS: [Def; N] = [
    def(n!("Title"), Kind::Text, false),
    def(n!("Artist"), Kind::Text, true),
    def(n!("Album artist"), Kind::Text, true),
    def(n!("Album"), Kind::Text, true),
    def(n!("Year"), Kind::Number(4), true),
    def(n!("Genre"), Kind::Text, true),
    def(n!("Track"), Kind::Number(3), false),
    def(n!("Track total"), Kind::Number(3), true),
    def(n!("Disc"), Kind::Number(2), true),
    def(n!("Disc total"), Kind::Number(2), true),
    def(n!("Compilation"), Kind::Flag, true),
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
        .ok_or(t!("this format can't hold tags"))?;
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

/// What to do to one file.
#[derive(Debug, PartialEq)]
pub struct Job {
    pub path: PathBuf,
    /// Tags to write: field, new value ("" removes it).
    pub changes: Vec<(usize, String)>,
    /// Rename it to this; or why it can't be.
    pub to: Option<Result<PathBuf, String>>,
}

/// How one file's save went.
pub struct Done {
    pub path: PathBuf,
    /// Its tags were written.
    pub written: bool,
    /// It was renamed to this.
    pub moved: Option<PathBuf>,
    pub error: Option<String>,
}

pub enum SaveMsg {
    /// Files written so far.
    Progress(usize),
    Done(Vec<Done>),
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
    /// Focused row: a field, `RENUMBER`, `FROM_NAME` or `RENAME`.
    pub focus: usize,
    /// "From file name": a pattern like `%track% - %title%`; empty is off.
    pub from_name: Field,
    /// "Rename files": a pattern for the new names; empty is off.
    pub rename: Field,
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
            from_name: Field::default(),
            rename: Field::default(),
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

    /// The rows shown, top to bottom; `None` is a blank line.
    pub fn lines(&self) -> Vec<Option<usize>> {
        let mut out: Vec<Option<usize>> = (0..N).map(Some).collect();
        if self.bulk() {
            out.push(Some(RENUMBER));
        }
        out.extend([None, Some(FROM_NAME), Some(RENAME)]);
        out
    }

    /// The last row that can take the focus: Enter there saves.
    pub fn last_row(&self) -> usize {
        RENAME
    }

    /// Can row `i` take the focus?
    pub fn editable(&self, i: usize) -> bool {
        match i {
            RENUMBER => self.bulk(),
            FROM_NAME | RENAME => true,
            i if i < N => (!self.bulk() || FIELDS[i].bulk) && !self.set_by_file_name(i),
            _ => false,
        }
    }

    /// Tab / Shift+Tab: the next row that can be edited, going round.
    pub fn move_focus(&mut self, delta: isize) {
        let n = ROWS as isize;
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

    // ── the file-name helpers ──

    /// The "From file name" pattern: `None` while it's empty.
    pub fn reading(&self) -> Option<Result<Pattern, String>> {
        let s = self.from_name.text.trim();
        (!s.is_empty()).then(|| Pattern::parse(s))
    }

    /// The "Rename files" pattern: `None` while it's empty.
    pub fn naming(&self) -> Option<Result<Pattern, String>> {
        let s = self.rename.text.trim();
        (!s.is_empty()).then(|| Pattern::parse(s).and_then(|p| p.check_for_rename().map(|()| p)))
    }

    /// Field `i` comes from the file names (a valid "From file name"
    /// pattern has it), so it can't be typed in.
    pub fn set_by_file_name(&self, i: usize) -> bool {
        matches!(self.reading(), Some(Ok(p)) if p.fields().contains(&i))
    }

    /// Files whose name doesn't fit the "From file name" pattern.
    pub fn unmatched(&self) -> usize {
        match self.reading() {
            Some(Ok(p)) => self.files.iter().filter(|f| p.read(&f.path).is_none()).count(),
            _ => 0,
        }
    }

    // ── typing ──

    fn kind(&self) -> Option<Kind> {
        match self.focus {
            FROM_NAME | RENAME => Some(Kind::Text),
            i => FIELDS.get(i).map(|d| d.kind),
        }
    }

    /// The focused field, if it takes text.
    fn field(&mut self) -> Option<&mut Field> {
        match self.focus {
            FROM_NAME => Some(&mut self.from_name),
            RENAME => Some(&mut self.rename),
            i => match FIELDS.get(i).map(|d| d.kind) {
                Some(Kind::Text | Kind::Number(_)) => Some(&mut self.rows[i].text),
                _ => None,
            },
        }
    }

    /// The focused tag field was edited.
    fn touch(&mut self) {
        if let Some(row) = self.rows.get_mut(self.focus) {
            row.touched = true;
        }
    }

    /// Type into the focused field. Space toggles a flag instead.
    pub fn insert(&mut self, s: &str) {
        match self.kind() {
            Some(Kind::Number(max)) => {
                let Some(f) = self.field() else { return };
                let digits: String = s.chars().filter(char::is_ascii_digit).collect();
                let room = max.saturating_sub(f.text.chars().count());
                if digits.is_empty() || room == 0 {
                    return;
                }
                f.insert(&digits.chars().take(room).collect::<String>());
                self.touch();
            }
            Some(Kind::Text) => {
                let Some(f) = self.field() else { return };
                f.insert(s);
                self.touch();
            }
            _ if s == " " => self.toggle(),
            _ => {}
        }
    }

    /// Space / Enter on a flag or on "Number tracks".
    pub fn toggle(&mut self) {
        if self.focus == RENUMBER {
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
        if let Some(f) = self.field()
            && f.cursor > 0
        {
            f.backspace();
            self.touch();
        }
    }

    pub fn delete(&mut self) {
        if let Some(f) = self.field()
            && f.cursor < f.text.chars().count()
        {
            f.delete();
            self.touch();
        }
    }

    /// Ctrl+u: empty the field. On a field that differs per track, that
    /// clears it on all of them.
    pub fn clear(&mut self) {
        match self.focus {
            FROM_NAME => self.from_name = Field::default(),
            RENAME => self.rename = Field::default(),
            i => {
                if let Some(row) = self.rows.get_mut(i) {
                    row.text = Field::default();
                    row.touched = true;
                }
            }
        }
    }

    /// Ctrl+r: back to what the file has.
    pub fn revert(&mut self) {
        match self.focus {
            RENUMBER => self.renumber = false,
            FROM_NAME | RENAME => self.clear(),
            i => {
                if let Some(row) = self.rows.get_mut(i) {
                    row.text = Field::new(row.orig.as_deref().unwrap_or(""));
                    row.touched = false;
                }
            }
        }
    }

    /// Move the cursor: -1 / +1, or to the start / end.
    pub fn cursor(&mut self, to: CursorMove) {
        if let Some(f) = self.field() {
            let len = f.text.chars().count();
            let c = &mut f.cursor;
            *c = match to {
                CursorMove::Left => c.saturating_sub(1),
                CursorMove::Right => (*c + 1).min(len),
                CursorMove::Home => 0,
                CursorMove::End => len,
            };
        }
    }

    // ── saving ──

    /// Labels of the fields that will change, for the confirmation.
    pub fn changed_labels(&self) -> Vec<String> {
        let mut out: Vec<String> = (0..N)
            .filter(|&i| self.rows[i].changed() && !self.set_by_file_name(i))
            .map(|i| crate::i18n::tr(FIELDS[i].label).to_lowercase())
            .collect();
        if self.renumber {
            out.push(t!("track numbers").into());
        }
        if let Some(Ok(p)) = self.reading() {
            let fields: Vec<String> = p.fields().iter().map(|&i| crate::i18n::tr(FIELDS[i].label).to_lowercase()).collect();
            out.push(t!("{fields} from the file names", fields = join_labels(&fields)));
        }
        if let Some(Ok(_)) = self.naming() {
            out.push(t!("renaming the files").into());
        }
        out
    }

    pub fn dirty(&self) -> bool {
        self.renumber
            || self.rows.iter().any(Row::changed)
            || !self.from_name.text.trim().is_empty()
            || !self.rename.text.trim().is_empty()
    }

    /// A pattern that can't be used, as the error to show.
    pub fn pattern_error(&self) -> Option<String> {
        if let Some(Err(e)) = self.reading() {
            return Some(t!("From file name: {e}", e = e));
        }
        if let Some(Err(e)) = self.naming() {
            return Some(t!("Rename files: {e}", e = e));
        }
        None
    }

    /// What to write to each file: only the fields that really differ
    /// from what that file has, a new name if it gets one, and only files
    /// with something to do.
    pub fn plan(&self) -> Vec<Job> {
        let reading = self.reading().and_then(Result::ok);
        let naming = self.naming().and_then(Result::ok);
        let mut jobs: Vec<Job> = self
            .files
            .iter()
            .enumerate()
            .filter_map(|(k, f)| {
                // What each field should be: typed, numbered, then read
                // from the name (that wins, for the fields it has).
                let mut want: [Option<String>; N] = Default::default();
                for (i, row) in self.rows.iter().enumerate() {
                    if row.changed() {
                        want[i] = Some(row.text.text.trim().to_string());
                    }
                }
                if self.renumber {
                    want[TRACK] = Some((k + 1).to_string());
                }
                if let Some(read) = reading.as_ref().and_then(|p| p.read(&f.path)) {
                    for (i, v) in read {
                        want[i] = Some(v);
                    }
                }
                let changes: Vec<(usize, String)> = want
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, v)| v.filter(|v| f.values[i] != *v).map(|v| (i, v)))
                    .collect();
                let to = naming.as_ref().and_then(|p| {
                    let mut values = f.values.clone();
                    for (i, v) in &changes {
                        values[*i] = v.clone();
                    }
                    match p.name(&f.path, &values) {
                        Ok(to) if to == f.path => None,
                        r => Some(r),
                    }
                });
                (!changes.is_empty() || to.is_some()).then(|| Job { path: f.path.clone(), changes, to })
            })
            .collect();
        // Two files can't take the same name.
        let mut seen = std::collections::HashMap::new();
        for to in jobs.iter().filter_map(|j| j.to.as_ref()?.as_ref().ok()) {
            *seen.entry(to.clone()).or_insert(0) += 1;
        }
        for j in &mut jobs {
            if let Some(Ok(to)) = &j.to
                && seen[to] > 1
            {
                j.to = Some(Err(t!("another file would be named {file} too", file = crate::util::file_name(to))));
            }
        }
        jobs
    }

    /// Write the files on a background thread; `poll` picks up the result.
    pub fn start_save(&mut self) {
        if let Some(e) = self.pattern_error() {
            self.error = Some(e);
            return;
        }
        let plan = self.plan();
        if plan.is_empty() {
            self.error = Some(t!("Nothing to change: the files already have these values").into());
            return;
        }
        let (tx, rx) = mpsc::channel();
        let total = plan.len();
        thread::spawn(move || {
            let mut results = Vec::with_capacity(plan.len());
            for (n, job) in plan.into_iter().enumerate() {
                results.push(run(job));
                let _ = tx.send(SaveMsg::Progress(n + 1));
            }
            let _ = tx.send(SaveMsg::Done(results));
        });
        self.saving = Some(Saving { total, done: 0, rx });
    }

    /// The save's result, once it has finished.
    pub fn poll(&mut self) -> Option<Vec<Done>> {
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
                    self.error = Some(t!("Saving stopped unexpectedly").into());
                    return None;
                }
            }
        }
    }
}

/// Do one job: the tags first, then the rename (not if the tags failed).
fn run(job: Job) -> Done {
    let mut done = Done { path: job.path, written: false, moved: None, error: None };
    if !job.changes.is_empty() {
        if let Err(e) = write(&done.path, &job.changes) {
            done.error = Some(e);
            return done;
        }
        done.written = true;
    }
    match job.to {
        None => {}
        Some(Err(why)) => done.error = Some(t!("not renamed: {why}", why = why)),
        // Never over another file. (`rename` would replace it.)
        Some(Ok(to)) if to.exists() => {
            done.error = Some(t!("not renamed: {file} is already there", file = crate::util::file_name(&to)));
        }
        Some(Ok(to)) => match std::fs::rename(&done.path, &to) {
            Ok(()) => done.moved = Some(to),
            Err(e) => done.error = Some(t!("not renamed: {e}", e = e)),
        },
    }
    done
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

    let rows = ed.lines();
    let mut lines = Vec::new();
    for &row in &rows {
        lines.push(match row {
            Some(i) => row_line(t, ed, i, box_w),
            None => Line::default(),
        });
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
        t!(" Edit {n} tracks ", n = ed.files.len())
    } else {
        t!(" Track info ").to_string()
    };
    let hint = if ed.saving.is_some() {
        t!(" Saving… ")
    } else if !ed.failed.is_empty() {
        t!(" Esc close ")
    } else if ed.ask.is_some() {
        t!(" y yes · n no ")
    } else {
        t!(" Tab next · ^s save · Esc close ")
    };
    let block = dialog_box(t, title.as_str())
        .title_bottom(Line::from(hint.fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    hits.push((dialog, Hit::Dialog));

    // Short screen: scroll so the focused row is in view.
    let shown = inner.height as usize;
    let at = rows.iter().position(|&r| r == Some(ed.focus)).unwrap_or(0);
    if at < ed.top {
        ed.top = at;
    } else if at >= ed.top + shown {
        ed.top = at + 1 - shown;
    }
    ed.top = ed.top.min(lines.len().saturating_sub(shown));
    for (line, &row) in rows.iter().enumerate().skip(ed.top).take(shown) {
        if let Some(i) = row {
            let y = inner.y + (line - ed.top) as u16;
            hits.push((Rect { y, height: 1, ..inner }, Hit::TagRow(i)));
        }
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

    if i == FROM_NAME || i == RENAME {
        let (name, f, p) = if i == FROM_NAME {
            (t!("From filename"), &ed.from_name, ed.reading())
        } else {
            (t!("Rename files"), &ed.rename, ed.naming())
        };
        let bad = matches!(p, Some(Err(_)));
        if f.text.is_empty() && !focused {
            let mut spans = vec![label(name, false)];
            spans.extend(boxed(t!("e.g. %track% - %title%").into(), base.fg(t.dim)));
            return Line::from(spans);
        }
        let mut line = field_line(t, "", 0, f, focused, box_w);
        line.spans[0] = label(name, p.is_some());
        if bad {
            line.spans[0].style = line.spans[0].style.fg(REC_RED);
        }
        return line;
    }
    if i == RENUMBER {
        let n = ed.files.len();
        let mut spans = vec![label(t!("Number tracks"), ed.renumber)];
        let check = if ed.renumber { "[x]" } else { "[ ]" };
        let text = t!("{check} 1–{n} in list order", check = check, n = n);
        let style = if focused { base.bg(t.accent).fg(t.on_accent) } else { base };
        spans.extend(boxed(text, style));
        return Line::from(spans);
    }
    let def = &FIELDS[i];
    let row = &ed.rows[i];
    let changed = row.changed();

    // Read from the file names: the value from this one's, or a note.
    if ed.set_by_file_name(i) {
        let read = match (&ed.files[..], ed.reading()) {
            ([f], Some(Ok(p))) => Some(p.read(&f.path)),
            _ => None,
        };
        let text = match read {
            None => t!("from each file name").to_string(),
            Some(None) => t!("the name doesn't fit").to_string(),
            Some(Some(vals)) => match vals.into_iter().find(|(k, _)| *k == i) {
                Some((_, v)) => v,
                None => t!("(empty in the name: kept)").to_string(),
            },
        };
        let mut spans = vec![label(crate::i18n::tr(def.label), true)];
        spans.extend(boxed(text, Style::new().bg(t.bg).fg(t.search)));
        return Line::from(spans);
    }

    // Locked in bulk: title, and track unless numbered.
    if !ed.editable(i) {
        let text = match (i, &row.orig) {
            (TRACK, _) if ed.renumber => t!("1, 2, 3… in list order").to_string(),
            (_, Some(v)) => v.clone(),
            (_, None) => t!("differs per track").to_string(),
        };
        let mut spans = vec![Span::styled(format!("  {:<LABEL$}", crate::i18n::tr(def.label)), Style::new().fg(t.dim))];
        let color = if i == TRACK && ed.renumber { t.search } else { t.dim };
        spans.extend(boxed(text, Style::new().bg(t.bg).fg(color)));
        return Line::from(spans);
    }

    if def.kind == Kind::Flag {
        let text = match (row.touched, &row.orig) {
            (false, None) => t!("[-] some tracks").to_string(),
            _ if row.text.text.is_empty() => "[ ] no".to_string(),
            _ => t!("[x] yes").to_string(),
        };
        let style = if focused { base.bg(t.accent).fg(t.on_accent) } else { base };
        let mut spans = vec![label(crate::i18n::tr(def.label), changed)];
        spans.extend(boxed(text, style));
        return Line::from(spans);
    }

    // Differs per track and cleared with Ctrl+u: say so, as an empty box
    // would look like there's nothing to change.
    if row.orig.is_none() && row.touched && row.text.text.is_empty() && !focused {
        let mut spans = vec![label(crate::i18n::tr(def.label), true)];
        spans.extend(boxed(t!("<cleared on all>").into(), base.fg(t.search)));
        return Line::from(spans);
    }

    // Differs per track and not typed in yet.
    if row.orig.is_none() && !row.touched {
        let mut spans = vec![label(crate::i18n::tr(def.label), false)];
        if focused {
            // The cursor, then the placeholder in the rest of the box.
            spans.push(Span::styled(" ", base.bg(t.accent)));
            spans.extend(boxed_in(t!("<multiple values>").into(), base.fg(t.dim), box_w.saturating_sub(1)));
        } else {
            spans.extend(boxed(t!("<multiple values>").into(), base.fg(t.dim)));
        }
        return Line::from(spans);
    }

    let mut line = field_line(t, "", 0, &row.text, focused, box_w);
    // field_line starts with its own "  label"; ours goes in its place.
    line.spans[0] = label(crate::i18n::tr(def.label), changed);
    line
}

fn info_lines(t: &Theme, ed: &TagEditor, w: usize) -> Vec<Line<'static>> {
    let key = |k: &str| Span::styled(format!("  {k:<LABEL$}"), Style::new().fg(t.dim));
    let room = w.saturating_sub(LABEL + 4);
    let mut out = Vec::new();
    if let [f] = ed.files.as_slice() {
        out.push(Line::from(vec![key(t!("File")), Span::from(shorten(&tilde(&f.path), room)).fg(t.muted)]));
        let i = &f.info;
        let mut parts = vec![i.format.clone(), clock(i.duration_ms / 1000)];
        if let Some(b) = i.bitrate {
            parts.push(t!("{b} kbps", b = b));
        }
        if let Some(r) = i.sample_rate {
            parts.push(format!("{:.1} kHz", r as f64 / 1000.0));
        }
        parts.push(format!("{:.1} MB", i.size as f64 / 1_000_000.0));
        out.push(Line::from(vec![key(t!("Format")), Span::from(parts.join(" · ")).fg(t.muted)]));
        if let Some((n, last)) = ed.plays {
            let text = match (n, last) {
                (0, _) => t!("never").to_string(),
                (n, Some(at)) => t!("{n} · last {when}", n = n, when = ago(at)),
                (n, None) => n.to_string(),
            };
            out.push(Line::from(vec![key(t!("Plays")), Span::from(text).fg(t.muted)]));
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
                t!("in {n} folders", n = dirs.len())
            }
        };
        out.push(Line::from(vec![
            key(t!("Files")),
            Span::from(format!("{} · {where_}", ed.files.len())).fg(t.muted),
        ]));
        let mut formats: Vec<&str> = ed.files.iter().map(|f| f.info.format.as_str()).collect();
        formats.sort();
        formats.dedup();
        let secs: u64 = ed.files.iter().map(|f| f.info.duration_ms / 1000).sum();
        out.push(Line::from(vec![
            key(t!("Format")),
            Span::from(t!("{formats} · {time} total", formats = formats.join(", "), time = clock(secs))).fg(t.muted),
        ]));
    }
    if !ed.unreadable.is_empty() {
        let n = ed.unreadable.len();
        let text = if n == 1 {
            t!("  1 file can't be read and is left out").to_string()
        } else {
            t!("  {n} files can't be read and are left out", n = n)
        };
        out.push(Line::from(text.fg(REC_RED)));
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
        return vec![Line::from(t!("  Saving {done}/{total}…", done = s.done, total = s.total).fg(t.fg))];
    }
    if !ed.failed.is_empty() {
        let n = ed.failed.len();
        let mut out = vec![Line::from(
            if n == 1 { t!("  Couldn't write 1 file:").to_string() } else { t!("  Couldn't write {n} files:", n = n) }
                .fg(REC_RED)
                .bold(),
        )];
        for (path, why) in ed.failed.iter().take(4) {
            let name = crate::util::file_name(path);
            out.push(Line::from(shorten_end(&format!("    {name}: {why}"), w).fg(t.muted)));
        }
        if n > 4 {
            out.push(Line::from(t!("    and {n} more", n = n - 4).fg(t.dim)));
        }
        return out;
    }
    match ed.ask {
        Some(Ask::Save) => {
            let n = ed.plan().len();
            let what = join_labels(&ed.changed_labels());
            let mut chars = what.chars();
            let what: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
            return vec![
                Line::from(
                    if n == 1 { t!("  Save the changes to 1 file?").to_string() } else { t!("  Save the changes to {n} files?", n = n) }
                        .fg(t.fg)
                        .bold(),
                ),
                Line::from(shorten_end(&format!("  {what}"), w).fg(t.muted)),
                keys(&[("y", t!("save")), ("n", t!("keep editing"))]),
            ];
        }
        Some(Ask::Discard) => {
            return vec![
                Line::from(t!("  Discard your changes?").fg(t.fg).bold()),
                keys(&[("y", t!("discard")), ("n", t!("keep editing"))]),
            ];
        }
        None => {}
    }
    if let Some(e) = &ed.error {
        return vec![Line::from(format!("  {e}").fg(REC_RED))];
    }
    // What the focused row does.
    let n = ed.files.len();
    if ed.focus == FROM_NAME || ed.focus == RENAME {
        return pattern_lines(t, ed, w);
    }
    let hint = match ed.rows.get(ed.focus) {
        _ if ed.focus == RENUMBER => t!("Space toggles; the track total is a field of its own").to_string(),
        Some(r) if r.orig.is_none() && !r.touched => {
            if FIELDS[ed.focus].kind == Kind::Flag {
                t!("Differs per track · Space sets it on all {n}", n = n)
            } else {
                t!("Differs per track · type to set it on all {n} · ^u clears it on all", n = n)
            }
        }
        Some(r) if r.orig.is_none() && r.text.text.is_empty() => {
            t!("Will be cleared on all {n} tracks · ^r undo", n = n)
        }
        Some(r) if r.changed() => t!("^r undo this field").to_string(),
        Some(_) if FIELDS[ed.focus].kind == Kind::Flag => t!("Space toggles").to_string(),
        _ => t!("Empty removes the tag").to_string(),
    };
    vec![Line::from(format!("  {hint}").fg(t.dim))]
}

/// The hint under a file-name pattern: what it does, or what it would do
/// to the first file, or why it can't be used.
fn pattern_lines(t: &Theme, ed: &TagEditor, w: usize) -> Vec<Line<'static>> {
    let dim = |s: String| Line::from(shorten_end(&format!("  {s}"), w).fg(t.dim));
    let fields = dim(format!("{} %skip%", tag_pattern::HELP));
    let reading = ed.focus == FROM_NAME;
    let p = if reading { ed.reading().map(|r| r.map(|_| ())) } else { ed.naming().map(|r| r.map(|_| ())) };
    match p {
        None if reading => vec![
            dim(t!("Tags from each file's name; a / takes folders too").into()),
            fields,
        ],
        None => vec![
            dim(t!("Names each file after its tags (as saved), in its folder").into()),
            Line::from(shorten_end(&format!("  {}", tag_pattern::HELP), w).fg(t.dim)),
        ],
        Some(Err(e)) => vec![Line::from(shorten_end(&format!("  {e}"), w).fg(REC_RED)), fields],
        Some(Ok(())) => {
            let f = &ed.files[0];
            let name = crate::util::file_name(&f.path);
            let n = ed.files.len();
            let mut out = Vec::new();
            if reading {
                let Some(Ok(p)) = ed.reading() else { return out };
                let first = match p.read(&f.path) {
                    None => t!("{name}: doesn't fit", name = name),
                    Some(vals) => {
                        let parts: Vec<String> =
                            vals.iter().map(|(i, v)| format!("{} {v}", crate::i18n::tr(FIELDS[*i].label))).collect();
                        format!("{name} → {}", parts.join(" · "))
                    }
                };
                out.push(Line::from(shorten_end(&format!("  {first}"), w).fg(t.fg)));
                match ed.unmatched() {
                    0 => out.push(dim(t!("^u turns it off").into())),
                    m => out.push(Line::from(
                        t!("  {m} of {n} names don't fit: those tracks keep their tags", m = m, n = n).fg(t.search),
                    )),
                }
            } else {
                let plan = ed.plan();
                let first = match plan.iter().find(|j| j.path == f.path).and_then(|j| j.to.as_ref()) {
                    None => t!("{name} keeps its name", name = name),
                    Some(Ok(to)) => format!("{name} → {}", crate::util::file_name(to)),
                    Some(Err(why)) => format!("{name}: {why}"),
                };
                out.push(Line::from(shorten_end(&format!("  {first}"), w).fg(t.fg)));
                let bad = plan.iter().filter(|j| matches!(j.to, Some(Err(_)))).count();
                match bad {
                    0 => out.push(dim(t!("Tracks numbered 01, 02…; ^u turns it off").into())),
                    m => out.push(Line::from(t!("  {m} of {n} files can't be renamed", m = m, n = n).fg(t.search))),
                }
            }
            out
        }
    }
}

/// "album artist, year and genre"
fn join_labels(labels: &[String]) -> String {
    match labels {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => t!("{rest} and {last}", rest = rest.join(", "), last = last),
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
pub(crate) fn ago(at: i64) -> String {
    let days = (crate::library::scan::unix_now() - at).max(0) / 86_400;
    match days {
        0 => t!("today").into(),
        1 => t!("yesterday").into(),
        d if d < 60 => t!("{d} days ago", d = d),
        d if d < 730 => t!("{n} months ago", n = d / 30),
        d => t!("{n} years ago", n = d / 365),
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
        assert_eq!(plan[0].changes, vec![(YEAR, "1999".to_string())]);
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
        assert_eq!(plan[0].path, PathBuf::from("b.mp3"));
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
        assert_eq!(
            plan,
            vec![Job { path: "b.mp3".into(), changes: vec![(TRACK, "2".to_string())], to: None }]
        );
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
        assert_eq!(ed.focus, RENAME);
        ed.focus = YEAR;
        ed.move_focus(1); // Genre
        ed.move_focus(1); // Track is locked: Track total
        assert_eq!(ed.focus, TRACK_TOTAL);
    }

    #[test]
    fn tags_come_from_each_file_name() {
        let mut ed = editor(vec![
            file("/m/01 - One.mp3", &[(TITLE, "x")]),
            file("/m/02 - Two.mp3", &[]),
            file("/m/bonus.mp3", &[]),
        ]);
        ed.focus = FROM_NAME;
        ed.insert("%track% - %title%");
        assert!(!ed.editable(TITLE) && !ed.editable(TRACK));
        assert_eq!(ed.unmatched(), 1);
        let plan = ed.plan();
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].changes, vec![(TITLE, "One".to_string()), (TRACK, "1".to_string())]);
        assert_eq!(plan[1].changes, vec![(TITLE, "Two".to_string()), (TRACK, "2".to_string())]);
    }

    #[test]
    fn rename_uses_the_new_tags() {
        let mut ed = editor(vec![
            file("/m/a.mp3", &[(TITLE, "One"), (TRACK, "1")]),
            file("/m/b.mp3", &[(TITLE, "Two"), (TRACK, "2")]),
        ]);
        ed.focus = ARTIST;
        ed.insert("Band");
        ed.focus = RENAME;
        ed.insert("%track% %artist% - %title%");
        let plan = ed.plan();
        assert_eq!(plan[0].to, Some(Ok(PathBuf::from("/m/01 Band - One.mp3"))));
        assert_eq!(plan[1].to, Some(Ok(PathBuf::from("/m/02 Band - Two.mp3"))));
    }

    #[test]
    fn two_files_cant_take_one_name() {
        let mut ed = editor(vec![
            file("/m/a.mp3", &[(ALBUM, "X")]),
            file("/m/b.mp3", &[(ALBUM, "X")]),
        ]);
        ed.focus = RENAME;
        ed.insert("%album%");
        assert!(ed.plan().iter().all(|j| matches!(j.to, Some(Err(_)))));
    }

    #[test]
    fn a_bad_pattern_blocks_the_save() {
        let mut ed = editor(vec![file("/m/a.mp3", &[])]);
        ed.focus = RENAME;
        ed.insert("%artist%/%title%");
        assert!(ed.pattern_error().unwrap().starts_with("Rename files"));
        ed.start_save();
        assert!(ed.saving.is_none() && ed.error.is_some());
    }

    #[test]
    fn saving_renames_on_disk_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("tuinamp-rename-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, taken) = (dir.join("a.mp3"), dir.join("b.mp3"), dir.join("Taken.mp3"));
        for p in [&a, &b, &taken] {
            std::fs::write(p, b"x").unwrap();
        }
        let ok = run(Job { path: a.clone(), changes: vec![], to: Some(Ok(dir.join("New.mp3"))) });
        assert_eq!(ok.moved, Some(dir.join("New.mp3")));
        assert!(!a.exists() && dir.join("New.mp3").exists());
        let no = run(Job { path: b.clone(), changes: vec![], to: Some(Ok(taken.clone())) });
        assert!(no.moved.is_none() && no.error.is_some() && b.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
