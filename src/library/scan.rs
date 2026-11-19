//! Scanning: find audio files on disk and read their tags.
//!
//! The expensive part of a music library is opening thousands of files.
//! Two tricks keep it fast:
//! 1. **Incremental:** files whose mtime and size match the database are skipped.
//! 2. **Parallel:** the files that do need reading are spread over all CPU cores
//!    with `rayon` (`par_iter` instead of `iter`).

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use lofty::{
    config::{ParseOptions, ParsingMode},
    prelude::*,
    probe::Probe,
};
use rayon::prelude::*;
use walkdir::WalkDir;

use super::{db, model::Track};

/// Extensions `lofty` can read tags from.
const SUPPORTED: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "spx", "m4a", "m4b", "aac", "wav", "aif", "aiff", "aifc",
    "ape", "mpc", "wv",
];
/// Audio we know about but can't read yet. Counted so the user knows they exist.
const UNSUPPORTED: &[&str] = &["wma"];

/// Totals shown to the user when a scan finishes.
#[derive(Debug, Default, Clone)]
pub struct ScanReport {
    /// Supported audio files found on disk.
    pub found: usize,
    /// Skipped because mtime and size hadn't changed.
    pub unchanged: usize,
    /// New or modified files whose tags were (re)read.
    pub read: usize,
    /// In the database but gone from disk.
    pub removed: usize,
    /// Tags couldn't be parsed; indexed with the file name as title.
    pub unreadable: usize,
    /// Files with an extension we can't handle yet (e.g. WMA).
    pub unsupported: usize,
    pub elapsed: Duration,
}

/// Messages the background scanner sends to the UI thread.
pub enum ScanEvent {
    /// `done` of `total` changed files read so far.
    Progress {
        done: usize,
        total: usize,
    },
    /// Finished: the report plus the whole library, freshly loaded from the
    /// DB. `None` when nothing changed on disk: the library already loaded
    /// is still right, so it isn't read (and rebuilt) a second time.
    Done {
        report: ScanReport,
        tracks: Option<Vec<Track>>,
    },
    Failed(String),
}

/// Start a scan on a background thread. The UI polls the returned `Receiver`
/// each frame with `try_recv()`, so it never blocks waiting for the disk.
/// `have` is how many tracks the caller has loaded already: if that's all
/// the database has and nothing changed, `Done` comes without tracks.
pub fn spawn(db_path: PathBuf, roots: Vec<PathBuf>, have: usize) -> Receiver<ScanEvent> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        // Sent once `run` has returned and dropped all it used (the file
        // list, the database connection), so that when the UI gives freed
        // memory back on `Done` (see `memory`), it's all been freed.
        let last = run(&db_path, &roots, have, &tx)
            .unwrap_or_else(|e| ScanEvent::Failed(format!("{e:#}")));
        let _ = tx.send(last);
    });
    rx
}

/// The whole scan: walk, read, save, reload. Runs on the background thread,
/// sending progress; returns the `Done` to send last.
fn run(db_path: &Path, roots: &[PathBuf], have: usize, tx: &Sender<ScanEvent>) -> color_eyre::Result<ScanEvent> {
    let started = Instant::now();
    // SQLite connections can't be shared between threads freely, so the
    // scanner opens its own. SQLite handles two connections to one file fine.
    let mut conn = db::open(db_path)?;
    let known = db::load_fingerprints(&conn)?;

    let mut report = ScanReport::default();
    let walk = walk(roots);
    report.found = walk.files.len();
    report.unsupported = walk.unsupported;

    // Which files are new or changed?
    let to_read: Vec<&FileOnDisk> = walk
        .files
        .iter()
        .filter(|f| known.get(&f.path) != Some(&(f.mtime, f.size)))
        .collect();
    report.unchanged = report.found - to_read.len();
    report.read = to_read.len();

    // Read tags in parallel. `done` is an atomic counter because several
    // threads bump it at once.
    let total = to_read.len();
    let done = AtomicUsize::new(0);
    let now = unix_now();
    // Our own thread pool instead of rayon's global one: the global pool
    // keeps one idle thread per CPU core alive until the app quits. This
    // one is dropped (its threads exit) at the end of the function. And
    // when nothing changed, no threads get started at all.
    let read_all = || -> Vec<(Track, bool)> {
        to_read
            .par_iter()
            .map(|f| {
                let result = read_track(f, now);
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_multiple_of(50) || n == total {
                    let _ = tx.send(ScanEvent::Progress { done: n, total });
                }
                result
            })
            .collect()
    };
    let tracks = if to_read.is_empty() {
        Vec::new()
    } else {
        rayon::ThreadPoolBuilder::new().build()?.install(read_all)
    };
    report.unreadable = tracks.iter().filter(|(_, ok)| !ok).count();
    let tracks: Vec<Track> = tracks.into_iter().map(|(t, _)| t).collect();

    let removed = removed_paths(&known, &walk);
    report.removed = removed.len();

    let all = if tracks.is_empty() && removed.is_empty() && have == known.len() {
        None
    } else {
        db::apply_changes(&mut conn, &tracks, &removed)?;
        Some(db::load_all(&conn)?)
    };
    report.elapsed = started.elapsed();
    Ok(ScanEvent::Done {
        report,
        tracks: all,
    })
}

struct FileOnDisk {
    path: PathBuf,
    mtime: i64,
    size: i64,
}

struct Walk {
    files: Vec<FileOnDisk>,
    unsupported: usize,
    /// Paths walkdir couldn't enter: permission errors, or a symlink pointing
    /// to an unmounted drive. Tracks under them must NOT be treated as
    /// deleted, or unplugging a drive would wipe half the library.
    errored: Vec<PathBuf>,
}

/// Recursively list the audio files under every root.
fn walk(roots: &[PathBuf]) -> Walk {
    let mut out = Walk {
        files: Vec::new(),
        unsupported: 0,
        errored: Vec::new(),
    };
    let mut seen = HashSet::new();
    for root in roots {
        // follow_links: ~/Music often contains symlinks to other drives.
        // walkdir detects symlink loops for us.
        for entry in WalkDir::new(root).follow_links(true) {
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    if let Some(p) = e.path() {
                        out.errored.push(p.to_path_buf());
                    }
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let ext = match entry.path().extension() {
                Some(e) => e.to_string_lossy().to_lowercase(),
                None => continue,
            };
            if UNSUPPORTED.contains(&ext.as_str()) {
                out.unsupported += 1;
                continue;
            }
            if !SUPPORTED.contains(&ext.as_str()) {
                continue; // cover.jpg, desktop.ini, ...
            }
            // Skip the same file reached twice (two roots, or overlapping links).
            if !seen.insert(entry.path().to_path_buf()) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            out.files.push(FileOnDisk {
                path: entry.into_path(),
                mtime,
                size: meta.len() as i64,
            });
        }
    }
    out
}

/// Database paths that weren't found on disk this time.
fn removed_paths(known: &HashMap<PathBuf, (i64, i64)>, walk: &Walk) -> Vec<PathBuf> {
    let on_disk: HashSet<&Path> = walk.files.iter().map(|f| f.path.as_path()).collect();
    known
        .keys()
        .filter(|p| !on_disk.contains(p.as_path()))
        .filter(|p| !walk.errored.iter().any(|e| p.starts_with(e)))
        .cloned()
        .collect()
}

/// Read one file's tags and audio properties. Never fails: a broken file is
/// still listed (title = file name) so it doesn't silently vanish.
/// The `bool` says whether the tags were read successfully.
fn read_track(f: &FileOnDisk, now: i64) -> (Track, bool) {
    let mut track = Track {
        path: f.path.clone(),
        mtime: f.mtime,
        size: f.size,
        title: None,
        artist: None,
        album_artist: None,
        album: None,
        genre: None,
        year: None,
        disc: None,
        track_no: None,
        compilation: false,
        duration_ms: 0,
        bitrate: None,
        sample_rate: None,
        date_added: now,
        // Ignored by the upsert; the database keeps its own values.
        play_count: 0,
        last_played: None,
    };

    // Skip embedded cover art: it can be megabytes per file and we don't
    // need it to build the library. Relaxed mode reads tags that are slightly
    // broken (common in old MP3s) instead of rejecting the whole file.
    let options = ParseOptions::new()
        .read_cover_art(false)
        .parsing_mode(ParsingMode::Relaxed);
    let tagged = match Probe::open(&f.path).and_then(|p| p.options(options).read()) {
        Ok(t) => t,
        Err(_) => return (track, false),
    };

    let props = tagged.properties();
    track.duration_ms = props.duration().as_millis() as u32;
    track.bitrate = props.audio_bitrate().or(props.overall_bitrate());
    track.sample_rate = props.sample_rate();

    // A file can carry several tag formats (e.g. ID3v2 and ID3v1 in one MP3).
    // Prefer the main one for its format, else whatever is there.
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        track.title = clean(tag.title());
        track.artist = clean(tag.artist());
        track.album = clean(tag.album());
        track.genre = clean(tag.genre());
        track.album_artist = clean(tag.get_string(ItemKey::AlbumArtist).map(Into::into));
        track.year = tag.date().map(|d| d.year).filter(|&y| y > 0);
        track.disc = tag.disk();
        track.track_no = tag.track();
        track.compilation = tag
            .get_string(ItemKey::FlagCompilation)
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    }
    (track, true)
}

/// Read one file again, as a scan would (after its tags were edited).
/// `None` if it's gone or its tags can't be read.
pub fn read_path(path: &Path, now: i64) -> Option<Track> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64);
    let f = FileOnDisk {
        path: path.to_path_buf(),
        mtime,
        size: meta.len() as i64,
    };
    let (track, ok) = read_track(&f, now);
    ok.then_some(track)
}

/// Trim whitespace and stray NUL bytes; turn empty strings into `None`.
fn clean(s: Option<std::borrow::Cow<'_, str>>) -> Option<String> {
    let s = s?;
    let s = s.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!s.is_empty()).then(|| s.to_string())
}

/// Seconds since 1970, the way times are stored in the database.
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
