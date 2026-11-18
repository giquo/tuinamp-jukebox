//! YouTube (draft): search the public catalogue and fetch a song's audio,
//! both through `yt-dlp`, which has to be installed and on the PATH.
//!
//! No account, no API key: the search is the one anybody gets on
//! youtube.com. Signing in (your own YouTube Music library and playlists)
//! comes later.
//!
//! The first time a song plays (or is added), `yt-dlp` downloads its
//! audio (YouTube's AAC-LC `.m4a`, which our decoder plays) to
//! `~/.cache/tuinamp/youtube/<video id>.m4a`. It plays while it downloads:
//!
//! ```text
//!  yt-dlp stdout ─▶ download thread ─▶ <id>.m4a.part ─(complete)─▶ <id>.m4a
//!                          │                │
//!                          ▼                ▼
//!              Download (how many bytes) ─▶ Growing ─▶ radio::stream ─▶ player
//! ```
//!
//! YouTube's `.m4a` has its index (`moov`) before the audio, so the decoder
//! can start on the first bytes. `Growing` reads the file as far as it's
//! been written and waits for more when it catches up. The song isn't kept
//! in memory: what was just written is still in the OS's file cache, so
//! reading it back is as quick. Seeking needs the whole file, so it
//! works once the download is done (the player then reopens the file).
//! After that the song plays from the file, like any other track.
//!
//! Playlists and the session just keep that path, like any other track, so
//! a YouTube song is a track whose path is in that folder. If the cache gets
//! cleared, it's fetched again the next time it plays. Settings → YouTube
//! lists the cache, deletes from it, and sets how many days a song can go
//! unplayed before it's deleted at startup (see "the cache" below).
//!
//! Searches and downloads run on their own threads and report back over a
//! channel, which `App` polls every frame, like the library scan.

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, SystemTime},
};

/// How many results a search asks for.
const RESULTS: usize = 25;

/// Audio-only AAC in MP4 (format 140), which Symphonia decodes. Opus/WebM
/// would be smaller, but our decoder doesn't do Opus.
const FORMAT: &str = "bestaudio[ext=m4a]/140";

/// One search result.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub id: String,
    pub title: String,
    /// The channel that uploaded it: the closest thing to an artist that a
    /// plain search gives.
    pub channel: String,
    pub secs: u32,
}

/// Where fetched songs live.
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("tuinamp")
        .join("youtube")
}

/// The file a video's audio is (or will be) saved as.
pub fn path_for(id: &str) -> PathBuf {
    cache_dir().join(format!("{id}.m4a"))
}

/// The video id, if `path` is a YouTube song (see the module docs).
pub fn id_of(path: &Path) -> Option<&str> {
    if path.parent()? != cache_dir() || path.extension()? != "m4a" {
        return None;
    }
    path.file_stem()?.to_str()
}

pub fn is_youtube(path: &Path) -> bool {
    id_of(path).is_some()
}

/// The video ids YouTube uses: 11 of A-Z a-z 0-9 - _. Checked before
/// an id goes into a file name or a command line.
fn valid_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The address of a video, for sharing it.
pub fn link(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

/// The video id in a YouTube link: youtube.com/watch?v=…, youtu.be/…,
/// /shorts/…, /embed/…, /live/…, music.youtube.com too. `None` if `text`
/// isn't one (a bare id isn't taken: it could be a word to search for).
pub fn id_from_link(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let host = host.trim_start_matches("www.").trim_start_matches("m.").trim_start_matches("music.");
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let path = path.split('#').next().unwrap_or("");
    let id = match host {
        "youtu.be" => path.split('/').next()?,
        "youtube.com" | "youtube-nocookie.com" => match path.split_once('/') {
            Some(("shorts" | "embed" | "live" | "v", id)) => id.split('/').next()?,
            _ if path == "watch" => query
                .split(['&', '#'])
                .find_map(|kv| kv.strip_prefix("v="))?,
            _ => return None,
        },
        _ => return None,
    };
    valid_id(id).then(|| id.to_string())
}

/// What the background threads send back.
pub enum Event {
    /// Results for the search `query`.
    Found { query: String, result: Result<Vec<Song>, String> },
    /// The song with this id was fetched (its file is at `path_for(id)`),
    /// or why not.
    Fetched { id: String, result: Result<(), String> },
    /// The title and channel of a cached song that had none, looked up
    /// (see `Youtube::name`) and already saved in its `.info`.
    Named { id: String, title: String, channel: String },
}

/// A download underway, shared between the download thread (which writes
/// the file) and any `Growing` readers.
struct Download {
    /// The file being written, and what it's renamed to when complete.
    part: PathBuf,
    path: PathBuf,
    state: Mutex<Progress>,
    /// Woken whenever bytes come in, and at the end.
    more: Condvar,
}

#[derive(Default)]
struct Progress {
    /// Bytes written to `part` so far.
    written: u64,
    /// All of it is in (and saved).
    done: bool,
    failed: Option<String>,
}

impl Download {
    fn new(path: PathBuf) -> Self {
        Self {
            part: path.with_extension("m4a.part"),
            path,
            state: Mutex::default(),
            more: Condvar::new(),
        }
    }

    fn update(&self, f: impl FnOnce(&mut Progress)) {
        f(&mut self.state.lock().unwrap());
        self.more.notify_all();
    }
}

/// Reads a song while it downloads, from its first byte, waiting when it
/// catches up with the download. Only for a background thread: a read
/// can wait for the network.
pub struct Growing {
    download: Arc<Download>,
    /// Opened once there's something in it.
    file: Option<File>,
    pos: u64,
}

impl Growing {
    fn new(download: Arc<Download>) -> Self {
        Self { download, file: None, pos: 0 }
    }

    /// The file, opened the first time. The `.part` until it's complete,
    /// and if it's already been renamed by then, the finished file. (An
    /// open file keeps working when it's renamed.)
    fn file(&mut self) -> io::Result<&mut File> {
        if self.file.is_none() {
            let d = &self.download;
            let f = File::open(&d.part).or_else(|_| File::open(&d.path))?;
            self.file = Some(f);
        }
        Ok(self.file.as_mut().expect("just opened"))
    }
}

impl Read for Growing {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut st = self.download.state.lock().unwrap();
        loop {
            if self.pos < st.written {
                // Only as far as is known to be written, and without the
                // lock, so the download never waits on this read.
                let want = buf.len().min((st.written - self.pos) as usize);
                drop(st);
                let n = self.file()?.read(&mut buf[..want])?;
                self.pos += n as u64;
                return Ok(n);
            }
            if let Some(e) = &st.failed {
                return Err(io::Error::other(e.clone()));
            }
            if st.done {
                return Ok(0);
            }
            st = self.download.more.wait(st).unwrap();
        }
    }
}

/// Runs searches and downloads, and tracks which downloads are underway.
pub struct Youtube {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    fetching: HashMap<String, Arc<Download>>,
    /// Cached songs whose titles were looked up (or are being), so each
    /// is asked about once per run, even if the lookup fails.
    named: HashSet<String>,
}

impl Youtube {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx, fetching: HashMap::new(), named: HashSet::new() }
    }

    pub fn search(&self, query: &str) {
        let (tx, query) = (self.tx.clone(), query.to_string());
        thread::spawn(move || {
            let result = run_search(&query);
            let _ = tx.send(Event::Found { query, result });
        });
    }

    /// Look up one video (title, channel, length). It comes back as a
    /// `Found` with `query` and that one song.
    pub fn lookup(&self, query: &str, id: &str) {
        let (tx, query, id) = (self.tx.clone(), query.to_string(), id.to_string());
        thread::spawn(move || {
            let result = run_lookup(&id);
            let _ = tx.send(Event::Found { query, result });
        });
    }

    /// Look up the titles of cached songs that have none (fetched before
    /// titles were kept, and in no playlist), one after the other on a
    /// thread of their own. Each one found is saved in its `.info` and
    /// comes back as `Named`. Ones that can't be found (a video taken
    /// down) are left as they are.
    pub fn name(&mut self, ids: impl IntoIterator<Item = String>) {
        let ids: Vec<String> = ids.into_iter().filter(|id| self.named.insert(id.clone())).collect();
        if ids.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            for id in ids {
                let Ok(songs) = run_lookup(&id) else { continue };
                let Some(song) = songs.into_iter().next() else { continue };
                remember(&path_for(&id), &song.title, &song.channel);
                let event = Event::Named { id, title: song.title, channel: song.channel };
                if tx.send(event).is_err() {
                    return;
                }
            }
        });
    }

    /// Start downloading `id`, unless it's on disk or already on its way.
    pub fn fetch(&mut self, id: &str) {
        if path_for(id).exists() || self.fetching.contains_key(id) {
            return;
        }
        let download = Arc::new(Download::new(path_for(id)));
        self.fetching.insert(id.to_string(), download.clone());
        let (tx, id) = (self.tx.clone(), id.to_string());
        thread::spawn(move || {
            let result = run_fetch(&id, &download);
            download.update(|p| match &result {
                Ok(()) => p.done = true,
                Err(e) => p.failed = Some(e.clone()),
            });
            let _ = tx.send(Event::Fetched { id, result });
        });
    }

    /// Read `id` as it downloads (starting the download if needed), from
    /// the start. `None` if it's on disk already: play the file.
    pub fn stream(&mut self, id: &str) -> Option<Growing> {
        self.fetch(id);
        let download = self.fetching.get(id)?.clone();
        Some(Growing::new(download))
    }

    /// Any download underway.
    pub fn busy(&self) -> bool {
        !self.fetching.is_empty()
    }

    pub fn is_fetching(&self, id: &str) -> bool {
        self.fetching.contains_key(id)
    }

    /// The songs downloading now.
    pub fn fetching_ids(&self) -> impl Iterator<Item = String> + '_ {
        self.fetching.keys().cloned()
    }

    /// What has come in since the last call.
    pub fn poll(&mut self) -> Vec<Event> {
        let events: Vec<Event> = self.rx.try_iter().collect();
        for e in &events {
            if let Event::Fetched { id, .. } = e {
                self.fetching.remove(id);
            }
        }
        events
    }
}

fn yt_dlp() -> Command {
    let mut c = Command::new("yt-dlp");
    // Nothing may reach the terminal: it would draw over the TUI.
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    c
}

/// The last line yt-dlp printed to stderr: usually "ERROR: …".
fn last_error(stderr: &str) -> Option<String> {
    stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .map(|l| l.trim_start_matches("ERROR: ").to_string())
}

fn failure(out: &std::process::Output) -> String {
    last_error(&String::from_utf8_lossy(&out.stderr))
        .unwrap_or_else(|| format!("yt-dlp failed ({})", out.status))
}

fn not_installed(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        "yt-dlp isn't installed (it's needed for YouTube)".into()
    } else {
        format!("can't run yt-dlp: {e}")
    }
}

fn run_search(query: &str) -> Result<Vec<Song>, String> {
    // `--flat-playlist` lists the results without opening each video,
    // so it takes a second or two rather than a minute. One line per
    // result, tab-separated, the title last as it's the one that could
    // have a tab in it.
    let out = yt_dlp()
        .args(["--flat-playlist", "--no-warnings", "--print"])
        .arg("%(id)s\t%(duration)s\t%(channel)s\t%(title)s")
        .arg(format!("ytsearch{RESULTS}:{query}"))
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(failure(&out));
    }
    Ok(parse_results(&String::from_utf8_lossy(&out.stdout)))
}

fn run_lookup(id: &str) -> Result<Vec<Song>, String> {
    if !valid_id(id) {
        return Err(format!("not a YouTube video id: {id}"));
    }
    // `--no-playlist`: a watch?v=…&list=… link is the video, not its list.
    let out = yt_dlp()
        .args(["--no-playlist", "--no-warnings", "--skip-download", "--print"])
        .arg("%(id)s\t%(duration)s\t%(channel)s\t%(title)s")
        .arg(link(id))
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(failure(&out));
    }
    let songs = parse_results(&String::from_utf8_lossy(&out.stdout));
    if songs.is_empty() {
        return Err("that video is a live stream, which can't be played yet".into());
    }
    Ok(songs)
}

fn parse_results(text: &str) -> Vec<Song> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.splitn(4, '\t');
            let (id, secs, channel, title) = (f.next()?, f.next()?, f.next()?, f.next()?);
            // Live streams have no duration ("NA"), and can't be fetched
            // as a file anyway.
            let secs = secs.parse::<f64>().ok().filter(|s| *s > 0.0)? as u32;
            valid_id(id).then(|| Song {
                id: id.into(),
                title: title.trim().into(),
                channel: if channel == "NA" { String::new() } else { channel.into() },
                secs,
            })
        })
        .collect()
}

/// Download `id`: yt-dlp writes the audio to its stdout, and each chunk
/// goes to `download` (for playing right away) and to `<id>.m4a.part`,
/// which becomes `<id>.m4a` once it's all there, so a half-downloaded
/// song never looks like a finished one.
fn run_fetch(id: &str, download: &Download) -> Result<(), String> {
    if !valid_id(id) {
        return Err(format!("not a YouTube video id: {id}"));
    }
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    let (path, part) = (&download.path, &download.part);
    let mut file = File::create(part).map_err(|e| format!("can't write {}: {e}", part.display()))?;
    let mut child = yt_dlp()
        .args(["--no-playlist", "--no-warnings", "--quiet", "--no-progress", "-f", FORMAT, "-o", "-"])
        .arg(link(id))
        .spawn()
        .map_err(not_installed)?;
    // Read stderr on the side: if nobody did, a chatty yt-dlp could fill
    // the pipe and stop, waiting for us, while we wait for its stdout.
    let mut stderr = child.stderr.take().expect("piped");
    let errors = thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let mut stdout = child.stdout.take().expect("piped");
    let mut buf = vec![0; 64 * 1024];
    let copied = loop {
        match stdout.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                if let Err(e) = file.write_all(&buf[..n]) {
                    break Err(format!("can't write {}: {e}", part.display()));
                }
                download.update(|p| p.written += n as u64);
            }
            Err(e) => break Err(format!("download broke off: {e}")),
        }
    };
    if copied.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    let result = copied.and_then(|()| {
        if !status.success() {
            return Err(last_error(&errors).unwrap_or_else(|| format!("yt-dlp failed ({status})")));
        }
        if download.state.lock().unwrap().written == 0 {
            return Err("yt-dlp finished but sent nothing".into());
        }
        file.flush()
            .and_then(|()| std::fs::rename(part, path))
            .map_err(|e| format!("can't save {}: {e}", path.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(part);
    }
    result
}

// ───────────────────────────── the cache ─────────────────────────────
//
// Next to each `<id>.m4a` there's an `<id>.info` with its title and
// channel (two lines), so Settings can say what's there; the folder
// itself only has video ids. When a song was last played is the `.m4a`'s
// modified time: the app sets it each time the song is loaded (`touch`).
// That needs no database, and copying the folder elsewhere keeps it.

/// One song in the cache, for Settings.
#[derive(Clone, Debug)]
pub struct Cached {
    pub id: String,
    /// Empty if its `.info` is missing (fetched by an older version).
    pub title: String,
    pub channel: String,
    pub bytes: u64,
    /// Last played (or downloaded, if it never played since).
    pub played: SystemTime,
}

fn info_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.info"))
}

/// The song at `path` was just loaded (or added): remember its title, and
/// that it played now, so cleaning up keeps it.
pub fn touch(path: &Path, title: &str, channel: &str) {
    remember(path, title, channel);
    if let Ok(f) = File::options().write(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

/// Save the title and channel of the song at `path`, if they aren't
/// saved yet. Doesn't count as playing it.
pub fn remember(path: &Path, title: &str, channel: &str) {
    let Some(id) = id_of(path) else { return };
    let dir = cache_dir();
    let info = info_path(&dir, id);
    if !info.exists() && !title.is_empty() && std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(&info, format!("{}\n{}\n", one_line(title), one_line(channel)));
    }
}

fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

/// What's in the cache, last played first.
pub fn cached() -> Vec<Cached> {
    cached_in(&cache_dir())
}

fn cached_in(dir: &Path) -> Vec<Cached> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut songs: Vec<Cached> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension()? != "m4a" {
                return None;
            }
            let id = path.file_stem()?.to_str()?.to_string();
            let meta = e.metadata().ok()?;
            let info = std::fs::read_to_string(info_path(dir, &id)).unwrap_or_default();
            let mut lines = info.lines();
            Some(Cached {
                title: lines.next().unwrap_or_default().to_string(),
                channel: lines.next().unwrap_or_default().to_string(),
                bytes: meta.len(),
                played: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                id,
            })
        })
        .collect();
    songs.sort_by(|a, b| b.played.cmp(&a.played).then_with(|| a.id.cmp(&b.id)));
    songs
}

/// Delete a song from the cache (it's fetched again if it plays).
pub fn remove(id: &str) -> io::Result<()> {
    remove_in(&cache_dir(), id)
}

fn remove_in(dir: &Path, id: &str) -> io::Result<()> {
    let _ = std::fs::remove_file(info_path(dir, id));
    std::fs::remove_file(dir.join(format!("{id}.m4a")))
}

/// Delete the songs not played in `days` days, except those in `keep`
/// (ids). Also the leftovers: half-downloaded `.part` files and `.info`s
/// without their song, once they're a day old. Returns how many songs
/// went and how many bytes that freed.
pub fn clean(days: u32, keep: &HashSet<String>) -> (usize, u64) {
    clean_in(&cache_dir(), days, keep, SystemTime::now())
}

fn clean_in(dir: &Path, days: u32, keep: &HashSet<String>, now: SystemTime) -> (usize, u64) {
    let day = Duration::from_secs(24 * 60 * 60);
    let older = |t: SystemTime, d: Duration| now.duration_since(t).is_ok_and(|age| age > d);
    let (mut n, mut bytes) = (0, 0);
    if days > 0 {
        for song in cached_in(dir) {
            if older(song.played, day * days) && !keep.contains(&song.id) && remove_in(dir, &song.id).is_ok() {
                n += 1;
                bytes += song.bytes;
            }
        }
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return (n, bytes) };
    for e in entries.flatten() {
        let path = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        let stale = match name.rsplit_once('.') {
            Some((_, "part")) => true,
            Some((id, "info")) => !dir.join(format!("{id}.m4a")).exists() && !keep.contains(id),
            _ => false,
        };
        let id = name.split('.').next().unwrap_or_default();
        if stale
            && !keep.contains(id)
            && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| older(t, day))
        {
            let _ = std::fs::remove_file(path);
        }
    }
    (n, bytes)
}

/// 88_342_118 → "84.3 MB".
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut v = bytes as f64 / 1024.0;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if v < 10.0 { format!("{v:.1} {}", UNITS[unit]) } else { format!("{v:.0} {}", UNITS[unit]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_print_lines() {
        let got = parse_results(
            "FGBhQbmPwH8\t322\tDaft Punk\tDaft Punk - One More Time\n\
             live1234567\tNA\tSomeone\tA live stream\n\
             bad\t10\tX\tToo short an id\n\
             A2VpR8HahKc\t321.0\tNA\tTitle\twith a tab\n",
        );
        assert_eq!(
            got,
            vec![
                Song { id: "FGBhQbmPwH8".into(), title: "Daft Punk - One More Time".into(), channel: "Daft Punk".into(), secs: 322 },
                Song { id: "A2VpR8HahKc".into(), title: "Title\twith a tab".into(), channel: String::new(), secs: 321 },
            ]
        );
    }

    /// A download into a fresh folder of its own, and a way to "download"
    /// more bytes into it, as `run_fetch` does.
    fn test_download(name: &str) -> Arc<Download> {
        let dir = std::env::temp_dir().join(format!("tuinamp-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let d = Arc::new(Download::new(dir.join("song.m4a")));
        File::create(&d.part).unwrap();
        d
    }

    fn write(d: &Download, bytes: &[u8]) {
        let mut f = std::fs::OpenOptions::new().append(true).open(&d.part).unwrap();
        f.write_all(bytes).unwrap();
        d.update(|p| p.written += bytes.len() as u64);
    }

    #[test]
    fn growing_waits_for_more_and_ends_when_done() {
        let download = test_download("waits");
        write(&download, b"abc");
        let mut r = Growing::new(download.clone());
        let mut buf = [0; 8];
        assert_eq!(r.read(&mut buf).unwrap(), 3);
        // Nothing new yet: the next read waits until the rest comes in.
        let d = download.clone();
        let writer = thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(50));
            write(&d, b"de");
            // Complete: renamed while the reader still has it open.
            std::fs::rename(&d.part, &d.path).unwrap();
            d.update(|p| p.done = true);
        });
        assert_eq!(r.read(&mut buf).unwrap(), 2);
        assert_eq!(&buf[..2], b"de");
        writer.join().unwrap();
        assert_eq!(r.read(&mut buf).unwrap(), 0);
        // A second reader starts from the top, from the finished file.
        let mut r2 = Growing::new(download.clone());
        assert_eq!(r2.read(&mut buf).unwrap(), 5);
        assert_eq!(&buf[..5], b"abcde");
        let _ = std::fs::remove_dir_all(download.path.parent().unwrap());
    }

    #[test]
    fn growing_reports_a_failed_download() {
        let download = test_download("fails");
        download.update(|p| p.failed = Some("gone".into()));
        let mut r = Growing::new(download.clone());
        assert_eq!(r.read(&mut [0; 4]).unwrap_err().to_string(), "gone");
        let _ = std::fs::remove_dir_all(download.path.parent().unwrap());
    }

    #[test]
    fn finds_the_id_in_links() {
        let id = Some("FGBhQbmPwH8".to_string());
        for l in [
            "https://www.youtube.com/watch?v=FGBhQbmPwH8",
            "  https://youtube.com/watch?feature=share&v=FGBhQbmPwH8&list=PL123&t=42\n",
            "http://m.youtube.com/watch?v=FGBhQbmPwH8#t=1",
            "https://music.youtube.com/watch?v=FGBhQbmPwH8&si=abc",
            "https://youtu.be/FGBhQbmPwH8?si=xyz",
            "youtu.be/FGBhQbmPwH8",
            "https://www.youtube.com/shorts/FGBhQbmPwH8",
            "https://www.youtube-nocookie.com/embed/FGBhQbmPwH8?start=3",
        ] {
            assert_eq!(id_from_link(l), id, "{l}");
        }
        for l in [
            "FGBhQbmPwH8",
            "daft punk one more time",
            "https://www.youtube.com/playlist?list=PL123",
            "https://example.com/watch?v=FGBhQbmPwH8",
            "https://youtu.be/short",
        ] {
            assert_eq!(id_from_link(l), None, "{l}");
        }
        assert_eq!(id_from_link(&link("FGBhQbmPwH8")), id);
    }

    #[test]
    fn paths_round_trip() {
        let p = path_for("FGBhQbmPwH8");
        assert_eq!(id_of(&p), Some("FGBhQbmPwH8"));
        assert!(!is_youtube(Path::new("/music/FGBhQbmPwH8.m4a")));
    }

    fn cache_dir_for(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tuinamp-yt-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(dir: &Path, id: &str, age_days: u64, now: SystemTime) {
        let path = dir.join(format!("{id}.m4a"));
        std::fs::write(&path, vec![0u8; 100]).unwrap();
        std::fs::write(info_path(dir, id), format!("Title {id}\nChannel\n")).unwrap();
        let t = now - Duration::from_secs(age_days * 24 * 60 * 60);
        File::options().write(true).open(&path).unwrap().set_modified(t).unwrap();
    }

    #[test]
    fn lists_the_cache_last_played_first() {
        let dir = cache_dir_for("list");
        let now = SystemTime::now();
        put(&dir, "aaaaaaaaaaa", 5, now);
        put(&dir, "bbbbbbbbbbb", 1, now);
        let songs = cached_in(&dir);
        assert_eq!(songs.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["bbbbbbbbbbb", "aaaaaaaaaaa"]);
        assert_eq!(songs[0].title, "Title bbbbbbbbbbb");
        assert_eq!(songs[0].bytes, 100);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cleans_what_wasnt_played_for_a_while() {
        let dir = cache_dir_for("clean");
        let now = SystemTime::now();
        put(&dir, "old________", 40, now);
        put(&dir, "kept_______", 40, now);
        put(&dir, "new________", 2, now);
        let keep = HashSet::from(["kept_______".to_string()]);
        assert_eq!(clean_in(&dir, 0, &keep, now), (0, 0), "0 days: never");
        assert_eq!(clean_in(&dir, 30, &keep, now), (1, 100));
        let left: Vec<String> = cached_in(&dir).into_iter().map(|s| s.id).collect();
        assert_eq!(left, ["new________", "kept_______"]);
        assert!(!info_path(&dir, "old________").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sizes() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(2048), "2.0 KB");
        assert_eq!(size(88_342_118), "84 MB");
        assert_eq!(size(5 * 1024 * 1024 * 1024 / 2), "2.5 GB");
    }

}
