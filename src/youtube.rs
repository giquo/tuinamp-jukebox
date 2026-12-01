//! YouTube (draft): search the public catalogue and fetch a song's audio,
//! both through `yt-dlp`, which has to be installed and on the PATH.
//!
//! No API key: the search is the one anybody gets on youtube.com. With a
//! profile (Settings → YouTube) the Youtube tab also lists your own likes,
//! Watch later and playlists. The profile is how yt-dlp gets your sign-in:
//! a browser you're signed in to YouTube with (it reads that browser's
//! cookies), or a `cookies.txt` exported from one. It's only used to list
//! those (and your subscriptions' latest videos and your history, and which
//! videos you've liked, for the Player's heart); searches and downloads
//! stay signed out (see "the profile" below).
//!
//! A search finds songs, or (`Tab` while typing it) playlists, whose songs
//! then open like one of your lists.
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
    collections::{HashMap, HashSet, VecDeque},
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

/// What `--print` asks for each song: tab-separated, the title last as
/// it's the one that could have a tab in it. Playlists give the uploader
/// where a search gives the channel.
const SONG_LINE: &str = "%(id)s\t%(duration)s\t%(channel,uploader)s\t%(title)s";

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
    /// Your playlists, as `profile` sees them (see `Youtube::lists`).
    Lists { profile: String, result: Result<Vec<List>, String> },
    /// Playlists found by the search `query` (see `Youtube::search_lists`).
    FoundLists { query: String, result: Result<Vec<List>, String> },
    /// The videos `profile` has liked (see `Youtube::liked`).
    Liked { profile: String, result: Result<HashSet<String>, String> },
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

/// How many songs download at once. More wait their turn (queueing a
/// long list would otherwise start a yt-dlp for every song).
const MAX_FETCHES: usize = 3;

/// Runs searches and downloads, and tracks which downloads are underway.
pub struct Youtube {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    fetching: HashMap<String, Arc<Download>>,
    /// Songs to download once fewer than `MAX_FETCHES` are, in order.
    waiting: VecDeque<String>,
    /// Cached songs whose titles were looked up (or are being), so each
    /// is asked about once per run, even if the lookup fails.
    named: HashSet<String>,
    /// Held while yt-dlp runs with the profile: with a cookies file it
    /// writes the file back when it's done, and two at once could mix it up.
    signed_in: Arc<Mutex<()>>,
}

impl Youtube {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            fetching: HashMap::new(),
            waiting: VecDeque::new(),
            named: HashSet::new(),
            signed_in: Arc::default(),
        }
    }

    /// List your playlists (signed in with `profile`). They come back as
    /// `Lists`, without the fixed ones (`fixed_lists`).
    pub fn lists(&self, profile: &str) {
        let (tx, profile, lock) = (self.tx.clone(), profile.to_string(), self.signed_in.clone());
        thread::spawn(move || {
            let result = {
                let _one_at_a_time = lock.lock();
                run_lists(&profile)
            };
            let _ = tx.send(Event::Lists { profile, result });
        });
    }

    /// The songs in one of your lists. They come back as a `Found` with
    /// `query`, like a search.
    pub fn open_list(&self, profile: &str, query: &str, id: &str) {
        let (tx, query, lock) = (self.tx.clone(), query.to_string(), self.signed_in.clone());
        let (profile, id) = (profile.to_string(), id.to_string());
        thread::spawn(move || {
            let result = {
                let _one_at_a_time = lock.lock();
                run_list(&profile, &id)
            };
            let _ = tx.send(Event::Found { query, result });
        });
    }

    /// Search YouTube's playlists. They come back as `FoundLists`.
    pub fn search_lists(&self, query: &str) {
        let (tx, query) = (self.tx.clone(), query.to_string());
        thread::spawn(move || {
            let result = run_search_lists(&query);
            let _ = tx.send(Event::FoundLists { query, result });
        });
    }

    /// The ids of the videos you've liked (signed in with `profile`): all
    /// of Liked videos, which takes a while (some 15 s for 1500). They
    /// come back as `Liked`, and are saved for the next start (see
    /// `cached_liked`).
    pub fn liked(&self, profile: &str) {
        let (tx, profile, lock) = (self.tx.clone(), profile.to_string(), self.signed_in.clone());
        thread::spawn(move || {
            // It takes a while: only a cookies file (which yt-dlp writes
            // back) makes the other lists wait for it.
            let result = if is_file_profile(&profile) {
                let _one_at_a_time = lock.lock();
                run_liked(&profile)
            } else {
                run_liked(&profile)
            };
            if let Ok(ids) = &result {
                save_liked(&profile, ids);
            }
            let _ = tx.send(Event::Liked { profile, result });
        });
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
    /// With `MAX_FETCHES` underway already, it waits its turn.
    pub fn fetch(&mut self, id: &str) {
        if path_for(id).exists() || self.is_fetching(id) {
            return;
        }
        if self.fetching.len() >= MAX_FETCHES {
            self.waiting.push_back(id.to_string());
        } else {
            self.start_fetch(id);
        }
    }

    fn start_fetch(&mut self, id: &str) {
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
    /// It's wanted now, so it doesn't wait its turn.
    pub fn stream(&mut self, id: &str) -> Option<Growing> {
        if !self.fetching.contains_key(id) && !path_for(id).exists() {
            self.waiting.retain(|w| w != id);
            self.start_fetch(id);
        }
        let download = self.fetching.get(id)?.clone();
        Some(Growing::new(download))
    }

    /// Any download underway.
    pub fn busy(&self) -> bool {
        !self.fetching.is_empty()
    }

    /// Downloading, or waiting to.
    pub fn is_fetching(&self, id: &str) -> bool {
        self.fetching.contains_key(id) || self.waiting.iter().any(|w| w == id)
    }

    /// The songs downloading now, or waiting to.
    pub fn fetching_ids(&self) -> impl Iterator<Item = String> + '_ {
        self.fetching.keys().chain(&self.waiting).cloned()
    }

    /// What has come in since the last call.
    pub fn poll(&mut self) -> Vec<Event> {
        let events: Vec<Event> = self.rx.try_iter().collect();
        for e in &events {
            if let Event::Fetched { id, .. } = e {
                self.fetching.remove(id);
            }
        }
        // Their turn: as many as there's room for.
        while self.fetching.len() < MAX_FETCHES
            && let Some(id) = self.waiting.pop_front()
        {
            if !path_for(&id).exists() {
                self.start_fetch(&id);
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
        .unwrap_or_else(|| t!("yt-dlp failed ({status})", status = out.status))
}

fn not_installed(e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        t!("yt-dlp isn't installed (it's needed for YouTube)").into()
    } else {
        t!("can't run yt-dlp: {e}", e = e)
    }
}

// ───────────────────────────── the profile ─────────────────────────────
//
// yt-dlp signs in with cookies: `--cookies-from-browser firefox` reads them
// from a browser you're signed in with, `--cookies cookies.txt` from a file
// exported from one. The profile setting is either: a browser's name (as
// yt-dlp takes it: `firefox`, `chrome:Profile 1`, …) or a file's path.
//
// It's only used to list your own lists and their songs. Searches and
// downloads go without it, as before: yt-dlp's docs warn that an account
// that downloads a lot through it can get flagged.

/// The browsers `--cookies-from-browser` knows.
pub const BROWSERS: [&str; 9] = ["brave", "chrome", "chromium", "edge", "firefox", "opera", "safari", "vivaldi", "whale"];

/// One of your lists (Liked videos and the like, or a playlist), or a
/// playlist a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub id: String,
    pub title: String,
    pub kind: ListKind,
    /// Whose it is, for playlists a search found; empty for your own.
    pub owner: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListKind {
    Liked,
    MusicLiked,
    WatchLater,
    /// The latest videos of the channels you're subscribed to.
    Subscriptions,
    /// What you've watched (or listened to), the latest first.
    History,
    Playlist,
}

/// The ids standing for your subscriptions' feed and your history: not
/// playlists, so they can't be mistaken for one (a playlist id has no `:`).
pub const SUBSCRIPTIONS: &str = ":subscriptions";
pub const HISTORY: &str = ":history";
/// How many videos of those two are listed: they go back for ever.
const FEED_VIDEOS: usize = 100;

/// The lists every account has, shown before its playlists.
pub fn fixed_lists() -> Vec<List> {
    let list = |id: &str, title: &str, kind| List { id: id.into(), title: title.into(), kind, owner: String::new() };
    vec![
        list("LL", t!("Liked videos"), ListKind::Liked),
        list("LM", t!("Liked music"), ListKind::MusicLiked),
        list("WL", t!("Watch later"), ListKind::WatchLater),
        list(SUBSCRIPTIONS, t!("Subscriptions"), ListKind::Subscriptions),
        list(HISTORY, t!("History"), ListKind::History),
    ]
}

/// A list's address. (Liked music, `LM`, is YouTube Music's, but
/// youtube.com has it too.)
pub fn list_link(id: &str) -> String {
    match id {
        SUBSCRIPTIONS => "https://www.youtube.com/feed/subscriptions".into(),
        HISTORY => "https://www.youtube.com/feed/history".into(),
        _ => format!("https://www.youtube.com/playlist?list={id}"),
    }
}

/// Playlist ids: A-Z a-z 0-9 - _, like video ids but of any length.
fn valid_list_id(id: &str) -> bool {
    (2..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The browser a profile names (`firefox` in `firefox:/path/to/profile`),
/// or `None` if it's a cookies file.
fn browser_of(profile: &str) -> Option<&'static str> {
    let name = profile.split(['+', ':']).next()?.to_ascii_lowercase();
    BROWSERS.iter().copied().find(|b| *b == name)
}

/// A file's path rather than a browser's name.
fn is_file_profile(profile: &str) -> bool {
    browser_of(profile).is_none()
}

/// Check what was typed as the profile, and give it as it's saved: empty
/// (none), a browser's name, or a cookies file's full path.
pub fn check_profile(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    if browser_of(text).is_some() {
        return Ok(text.to_string());
    }
    if text.contains(['/', '\\']) || text.starts_with('~') || text.contains('.') {
        let path = crate::ui::settings_dialog::expand(text);
        return if path.is_file() {
            Ok(path.display().to_string())
        } else if path.is_dir() {
            Err(t!("That's a folder: point to the cookies.txt file itself").into())
        } else {
            Err(t!("There's no {file}", file = crate::ui::settings_dialog::tilde(&path)))
        };
    }
    Err(t!("Not a browser yt-dlp knows ({browsers}), nor a file", browsers = BROWSERS.join(", ")))
}

// ─────────────────────── the browsers' own profiles ───────────────────────
//
// For the picker in Settings → YouTube: the browser profiles on this
// machine that have cookies, so nobody has to know that Firefox calls a
// profile `g7jiri3c.default-release`. Each is saved as `browser:/its/folder`:
// yt-dlp takes a profile's folder as well as its name, and the folder works
// wherever the browser keeps it (snap, flatpak, …).

/// A browser profile found on this machine.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserProfile {
    /// "Firefox · default-release", "Brave · Personal".
    pub label: String,
    /// What's saved as the profile (see `check_profile`).
    pub profile: String,
}

/// The browser profiles here that have cookies, Firefox's first, each
/// browser's most recently used first.
pub fn browser_profiles() -> Vec<BrowserProfile> {
    let mut found = Vec::new();
    for root in firefox_roots() {
        found.extend(firefox_profiles(&root));
    }
    for (browser, label, dir) in chromium_browsers() {
        found.extend(chromium_profiles(browser, label, &dir));
    }
    let mut seen = HashSet::new();
    found.retain(|p| seen.insert(p.profile.clone()));
    found
}

/// How to show `profile`: its browser profile's label if it's one of
/// `known`, else a file's path from `~`, else as it is.
pub fn profile_label(profile: &str, known: &[BrowserProfile]) -> String {
    if let Some(p) = known.iter().find(|p| p.profile == profile) {
        return p.label.clone();
    }
    if is_file_profile(profile) {
        return crate::ui::settings_dialog::tilde(Path::new(profile));
    }
    // A browser's profile that isn't here (any more): its folder's name.
    match profile.split_once(':') {
        Some((browser, folder)) => {
            let name = Path::new(folder).file_name().map_or(folder.into(), |n| n.to_string_lossy());
            format!("{} · {name}", capitalized(browser))
        }
        None => capitalized(profile),
    }
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

fn firefox_roots() -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut roots = vec![
        home.join(".mozilla/firefox"),
        home.join("snap/firefox/common/.mozilla/firefox"),
        home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
    ];
    if cfg!(target_os = "macos") {
        roots.push(home.join("Library/Application Support/Firefox"));
    }
    if let Some(roaming) = dirs::config_dir().filter(|_| cfg!(windows)) {
        roots.push(roaming.join("Mozilla").join("Firefox"));
    }
    roots
}

/// The Firefox profiles in `root` that have cookies. They're listed in
/// profiles.ini, and the ones made with Firefox's profile manager (newer
/// Firefox, a name and an avatar each) only in its `Profile Groups/<id>.sqlite`,
/// which also has the names Firefox shows. Any other folder there with
/// cookies is listed too, by its folder's name.
fn firefox_profiles(root: &Path) -> Vec<BrowserProfile> {
    let Ok(ini) = std::fs::read_to_string(root.join("profiles.ini")) else { return Vec::new() };
    let in_ini = parse_profiles_ini(&ini);
    // Folder → name, the profile manager's names winning.
    let mut names: Vec<(PathBuf, String)> = Vec::new();
    let mut add = |folder: PathBuf, name: String, first: bool| {
        let folder = if folder.is_absolute() { folder } else { root.join(folder) };
        match names.iter_mut().find(|(f, _)| *f == folder) {
            Some((_, n)) if first => *n = name,
            Some(_) => {}
            None => names.push((folder, name)),
        }
    };
    for p in &in_ini {
        if let Some(store) = &p.store {
            for (folder, name) in profile_group(&root.join("Profile Groups").join(format!("{store}.sqlite"))) {
                add(folder, name, true);
            }
        }
    }
    for p in in_ini {
        add(p.path, p.name, false);
    }
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        add(entry.path(), name, false);
    }
    let found = names
        .into_iter()
        .filter_map(|(folder, name)| {
            let used = modified(&folder.join("cookies.sqlite"))?;
            let profile = format!("firefox:{}", folder.display());
            Some((used, BrowserProfile { label: format!("Firefox · {name}"), profile }))
        })
        .collect();
    newest_first(found)
}

/// The profiles in one of Firefox's profile groups: each one's folder
/// (from Firefox's own folder) and name. Opened read-only, as Firefox may
/// be using it.
fn profile_group(db: &Path) -> Vec<(PathBuf, String)> {
    use rusqlite::{Connection, OpenFlags};
    let Ok(conn) = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY) else { return Vec::new() };
    let _ = conn.busy_timeout(Duration::from_millis(300));
    let Ok(mut q) = conn.prepare("SELECT path, name FROM Profiles") else { return Vec::new() };
    let rows = q.query_map([], |r| Ok((PathBuf::from(r.get::<_, String>(0)?), r.get::<_, String>(1)?)));
    rows.map(|rows| rows.flatten().collect()).unwrap_or_default()
}

/// A `[Profile…]` section of profiles.ini.
#[derive(Debug, PartialEq)]
struct IniProfile {
    name: String,
    path: PathBuf,
    /// Its profile group (`Profile Groups/<store>.sqlite`), if any.
    store: Option<String>,
}

fn parse_profiles_ini(ini: &str) -> Vec<IniProfile> {
    let mut out = Vec::new();
    type Section = (Option<String>, Option<String>, Option<String>);
    let done = |s: Option<Section>, out: &mut Vec<IniProfile>| {
        if let Some((name, Some(path), store)) = s {
            let name = name.unwrap_or_else(|| path.clone());
            out.push(IniProfile { name, path: PathBuf::from(path), store });
        }
    };
    let mut section: Option<Section> = None;
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            done(section.take(), &mut out);
            section = line.starts_with("[Profile").then_some((None, None, None));
        } else if let Some((name, path, store)) = &mut section
            && let Some((k, v)) = line.split_once('=')
        {
            let v = Some(v.trim().to_string());
            match k.trim() {
                "Name" => *name = v,
                "Path" => *path = v,
                "StoreID" => *store = v,
                _ => {}
            }
        }
    }
    done(section, &mut out);
    out
}

/// A bare browser name (`firefox`) lets yt-dlp take whichever of its
/// profiles was used last, so the account could change under us. Pin it
/// to that profile now: the one of `found` for that browser used last.
pub fn pin_profile(profile: &str, found: &[BrowserProfile]) -> String {
    match browser_of(profile) {
        Some(browser) if profile.eq_ignore_ascii_case(browser) => found
            .iter()
            .find(|p| browser_of(&p.profile) == Some(browser))
            .map_or_else(|| profile.to_string(), |p| p.profile.clone()),
        _ => profile.to_string(),
    }
}

/// Chrome-type browsers: yt-dlp's name for each, how it's shown, and the
/// folder its profiles are in.
fn chromium_browsers() -> Vec<(&'static str, &'static str, PathBuf)> {
    let list: [(&str, &str, &str, &str, &str); 5] = [
        // name, label, Linux (~/.config/…), macOS (Application Support/…), Windows (AppData/Local/…)
        ("chrome", "Chrome", "google-chrome", "Google/Chrome", "Google/Chrome/User Data"),
        ("chromium", "Chromium", "chromium", "Chromium", "Chromium/User Data"),
        ("brave", "Brave", "BraveSoftware/Brave-Browser", "BraveSoftware/Brave-Browser", "BraveSoftware/Brave-Browser/User Data"),
        ("edge", "Edge", "microsoft-edge", "Microsoft Edge", "Microsoft/Edge/User Data"),
        ("vivaldi", "Vivaldi", "vivaldi", "Vivaldi", "Vivaldi/User Data"),
    ];
    let home = dirs::home_dir().unwrap_or_default();
    let mut out = Vec::new();
    for (name, label, linux, mac, windows) in list {
        if cfg!(windows) {
            if let Some(local) = dirs::data_local_dir() {
                out.push((name, label, local.join(windows)));
            }
        } else if cfg!(target_os = "macos") {
            out.push((name, label, home.join("Library/Application Support").join(mac)));
        } else {
            out.push((name, label, home.join(".config").join(linux)));
        }
    }
    // Chromium from snap and flatpak.
    out.push(("chromium", "Chromium", home.join("snap/chromium/common/chromium")));
    out.push(("chromium", "Chromium", home.join(".var/app/org.chromium.Chromium/config/chromium")));
    out
}

/// The profiles listed in `dir`'s Local State that have cookies, with the
/// names the browser shows for them ("Personal", "Work", or the person's).
fn chromium_profiles(browser: &str, label: &str, dir: &Path) -> Vec<BrowserProfile> {
    let Ok(text) = std::fs::read_to_string(dir.join("Local State")) else { return Vec::new() };
    let mut found = Vec::new();
    for (folder, name) in parse_local_state(&text) {
        let path = dir.join(&folder);
        // Newer versions keep them under Network/.
        let used = modified(&path.join("Network").join("Cookies")).or_else(|| modified(&path.join("Cookies")));
        if let Some(used) = used {
            let profile = format!("{browser}:{}", path.display());
            found.push((used, BrowserProfile { label: format!("{label} · {name}"), profile }));
        }
    }
    newest_first(found)
}

/// Local State's `profile.info_cache`: each profile's folder and name.
fn parse_local_state(text: &str) -> Vec<(String, String)> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else { return Vec::new() };
    let Some(cache) = json.pointer("/profile/info_cache").and_then(|c| c.as_object()) else { return Vec::new() };
    cache
        .iter()
        .map(|(folder, info)| {
            let name = info.get("name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or(folder);
            (folder.clone(), name.to_string())
        })
        .collect()
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn newest_first(mut found: Vec<(SystemTime, BrowserProfile)>) -> Vec<BrowserProfile> {
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// yt-dlp's arguments to sign in with `profile`.
fn profile_args(profile: &str) -> Vec<String> {
    if profile.is_empty() {
        // Signed out: a public playlist a search found.
        Vec::new()
    } else if is_file_profile(profile) {
        let path = crate::ui::settings_dialog::expand(profile);
        vec!["--cookies".into(), path.display().to_string()]
    } else {
        vec!["--cookies-from-browser".into(), profile.into()]
    }
}

/// yt-dlp says "401 Unauthorized" or "The playlist does not exist" when
/// the cookies didn't sign it in (expired, or from a signed-out browser).
fn sign_in_failed(e: String) -> String {
    if e.contains("401") || e.contains("does not exist") || e.contains("Sign in") {
        "YouTube didn't take the sign-in: sign in to YouTube in that browser, \
         or export cookies.txt again"
            .into()
    } else {
        e
    }
}

fn run_lists(profile: &str) -> Result<Vec<List>, String> {
    let out = yt_dlp()
        .args(profile_args(profile))
        .args(["--flat-playlist", "--no-warnings", "--print", "%(id)s\t%(title)s"])
        .arg("https://www.youtube.com/feed/playlists")
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(sign_in_failed(failure(&out)));
    }
    Ok(parse_lists(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_lists(text: &str) -> Vec<List> {
    let fixed: Vec<String> = fixed_lists().into_iter().map(|l| l.id).collect();
    text.lines()
        .filter_map(|line| {
            let (id, title) = line.split_once('\t')?;
            // The feed has Liked videos and Watch later too: they're
            // shown already.
            (valid_list_id(id) && !fixed.iter().any(|f| f == id)).then(|| List {
                id: id.into(),
                title: title.trim().into(),
                kind: ListKind::Playlist,
                owner: String::new(),
            })
        })
        .collect()
}

/// The songs in a list. Private and deleted videos have no length, so
/// they're left out like live streams.
fn run_list(profile: &str, id: &str) -> Result<Vec<Song>, String> {
    let feed = id == SUBSCRIPTIONS || id == HISTORY;
    if !feed && !valid_list_id(id) {
        return Err(t!("not a YouTube playlist id: {id}", id = id));
    }
    let mut cmd = yt_dlp();
    cmd.args(profile_args(profile)).args(["--flat-playlist", "--no-warnings", "--print", SONG_LINE]);
    if feed {
        cmd.args(["--playlist-end", &FEED_VIDEOS.to_string()]);
    }
    let out = cmd
        .arg(list_link(id))
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(sign_in_failed(failure(&out)));
    }
    Ok(parse_results(&String::from_utf8_lossy(&out.stdout)))
}

/// Playlists matching `query`: youtube.com's search with its "Playlists"
/// filter (`sp=EgIQAw==`), signed out like the songs' search.
fn run_search_lists(query: &str) -> Result<Vec<List>, String> {
    let url = format!("https://www.youtube.com/results?search_query={}&sp=EgIQAw%3D%3D", url_encode(query));
    let out = yt_dlp()
        .args(["--flat-playlist", "--no-warnings", "--playlist-end", &RESULTS.to_string()])
        .args(["--print", "%(id)s\t%(channel)s\t%(title)s"])
        .arg(url)
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(failure(&out));
    }
    Ok(parse_found_lists(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_found_lists(text: &str) -> Vec<List> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.splitn(3, '\t');
            let (id, owner, title) = (f.next()?, f.next()?, f.next()?);
            valid_list_id(id).then(|| List {
                id: id.into(),
                title: title.trim().into(),
                kind: ListKind::Playlist,
                owner: if owner == "NA" { String::new() } else { owner.into() },
            })
        })
        .collect()
}

/// `query` for a URL: letters, digits and `-_.~` as they are, the rest
/// (spaces included) as `%XX` bytes.
fn url_encode(query: &str) -> String {
    query
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The ids in Liked videos, all of them (without their lengths: a liked
/// live stream is still liked).
fn run_liked(profile: &str) -> Result<HashSet<String>, String> {
    let out = yt_dlp()
        .args(profile_args(profile))
        .args(["--flat-playlist", "--no-warnings", "--print", "%(id)s"])
        .arg(list_link("LL"))
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(sign_in_failed(failure(&out)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().map(str::trim).filter(|id| valid_id(id)).map(String::from).collect())
}

/// Where the liked ids are kept between runs: the profile on the first
/// line, then an id a line. Next to the songs' folder, not in it, so
/// cleaning the cache leaves it alone.
fn liked_path() -> PathBuf {
    cache_dir().with_file_name("youtube-liked.txt")
}

fn save_liked(profile: &str, ids: &HashSet<String>) {
    let mut text = format!("{profile}\n");
    for id in ids {
        text.push_str(id);
        text.push('\n');
    }
    let path = liked_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, text);
}

/// The liked ids saved last time, if they were `profile`'s.
pub fn cached_liked(profile: &str) -> Option<HashSet<String>> {
    let text = std::fs::read_to_string(liked_path()).ok()?;
    let mut lines = text.lines();
    (lines.next()? == profile).then(|| lines.filter(|id| valid_id(id)).map(String::from).collect())
}

fn run_search(query: &str) -> Result<Vec<Song>, String> {
    // `--flat-playlist` lists the results without opening each video,
    // so it takes a second or two rather than a minute. One line per
    // result (see `SONG_LINE`).
    let out = yt_dlp()
        .args(["--flat-playlist", "--no-warnings", "--print", SONG_LINE])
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
        return Err(t!("not a YouTube video id: {id}", id = id));
    }
    // `--no-playlist`: a watch?v=…&list=… link is the video, not its list.
    let out = yt_dlp()
        .args(["--no-playlist", "--no-warnings", "--skip-download", "--print", SONG_LINE])
        .arg(link(id))
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(failure(&out));
    }
    let songs = parse_results(&String::from_utf8_lossy(&out.stdout));
    if songs.is_empty() {
        return Err(t!("that video is a live stream, which can't be played yet").into());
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
        return Err(t!("not a YouTube video id: {id}", id = id));
    }
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| t!("can't create {dir}: {e}", dir = dir.display(), e = e))?;
    let (path, part) = (&download.path, &download.part);
    let mut file = File::create(part).map_err(|e| t!("can't write {file}: {e}", file = part.display(), e = e))?;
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
                    break Err(t!("can't write {file}: {e}", file = part.display(), e = e));
                }
                download.update(|p| p.written += n as u64);
            }
            Err(e) => break Err(t!("download broke off: {e}", e = e)),
        }
    };
    if copied.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    let result = copied.and_then(|()| {
        if !status.success() {
            return Err(last_error(&errors).unwrap_or_else(|| t!("yt-dlp failed ({status})", status = status)));
        }
        if download.state.lock().unwrap().written == 0 {
            return Err(t!("yt-dlp finished but sent nothing").into());
        }
        file.flush()
            .and_then(|()| std::fs::rename(part, path))
            .map_err(|e| t!("can't save {file}: {e}", file = path.display(), e = e))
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
/// that it played now, so cleaning up keeps it. Anything else (your own
/// files) is left alone: its modified time is the library's to read.
pub fn touch(path: &Path, title: &str, channel: &str) {
    if !is_youtube(path) {
        return;
    }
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
    fn parses_your_playlists() {
        let got = parse_lists("LL\tLiked videos\nPLabc_DEF-12\tRoad trip \nbad id\tNope\nWL\tWatch later\n");
        assert_eq!(got, vec![List { id: "PLabc_DEF-12".into(), title: "Road trip".into(), kind: ListKind::Playlist, owner: String::new() }]);
    }

    #[test]
    fn parses_found_playlists() {
        let got = parse_found_lists("PLWvahZRxLnLPV5ECCHvmLuus6Tjmv4Oir\tGodrules\tBest Of\nbad id\tx\ty\nPL089D8AFA5E9ADEC1\tNA\tSongs \n");
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].owner.as_str(), got[0].title.as_str()), ("Godrules", "Best Of"));
        assert_eq!((got[1].owner.as_str(), got[1].title.as_str()), ("", "Songs"));
    }

    #[test]
    fn feeds_have_their_own_addresses() {
        assert_eq!(list_link(SUBSCRIPTIONS), "https://www.youtube.com/feed/subscriptions");
        assert_eq!(list_link(HISTORY), "https://www.youtube.com/feed/history");
        assert_eq!(list_link("PLx"), "https://www.youtube.com/playlist?list=PLx");
        assert!(!valid_list_id(SUBSCRIPTIONS) && !valid_list_id(HISTORY));
        assert!(profile_args("").is_empty());
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(url_encode("jazz & café"), "jazz%20%26%20caf%C3%A9");
    }

    #[test]
    fn reads_browser_profile_lists() {
        let ini = "[General]\nStartWithLastProfile=1\n\n[Profile1]\nName=default\nIsRelative=1\nPath=hegz8gsx.default\n\n\
                   [Install4F96]\nDefault=x\n\n[Profile0]\nName=work\nIsRelative=0\nPath=/elsewhere/w.work\n";
        let ini = format!("{ini}\n[Profile2]\nName=default-release\nPath=g7.default-release\nStoreID=90d8c827\n");
        let profile = |name: &str, path: &str, store: Option<&str>| IniProfile {
            name: name.into(),
            path: path.into(),
            store: store.map(String::from),
        };
        assert_eq!(
            parse_profiles_ini(&ini),
            vec![
                profile("default", "hegz8gsx.default", None),
                profile("work", "/elsewhere/w.work", None),
                profile("default-release", "g7.default-release", Some("90d8c827")),
            ]
        );
        let state = r#"{"profile":{"info_cache":{"Default":{"name":"Personal"},"Profile 1":{"name":""}}}}"#;
        let mut got = parse_local_state(state);
        got.sort();
        assert_eq!(got, vec![("Default".into(), "Personal".into()), ("Profile 1".into(), "Profile 1".into())]);
        assert!(parse_local_state("not json").is_empty());
        let known = vec![BrowserProfile { label: "Brave · Personal".into(), profile: "brave:/b/Default".into() }];
        assert_eq!(profile_label("brave:/b/Default", &known), "Brave · Personal");
        assert_eq!(profile_label("firefox:/gone/abc.default-release", &known), "Firefox · abc.default-release");
        assert_eq!(profile_label("firefox", &known), "Firefox");
        let found = vec![
            BrowserProfile { label: "Firefox · Caramelo".into(), profile: "firefox:/ff/p.Profile 1".into() },
            BrowserProfile { label: "Firefox · Giquo".into(), profile: "firefox:/ff/g.default-release".into() },
        ];
        assert_eq!(pin_profile("firefox", &found), "firefox:/ff/p.Profile 1");
        assert_eq!(pin_profile("chrome", &found), "chrome");
        assert_eq!(pin_profile("firefox:/ff/g.default-release", &found), "firefox:/ff/g.default-release");
    }

    #[test]
    fn profiles() {
        assert_eq!(check_profile("  "), Ok(String::new()));
        assert_eq!(check_profile("firefox"), Ok("firefox".into()));
        assert_eq!(check_profile("chrome+gnomekeyring:Profile 1"), Ok("chrome+gnomekeyring:Profile 1".into()));
        assert!(check_profile("netscape").is_err());
        assert!(check_profile("/no/such/cookies.txt").is_err());
        let file = std::env::temp_dir().join("tuinamp-test-cookies.txt");
        std::fs::write(&file, "# Netscape HTTP Cookie File\n").unwrap();
        assert_eq!(check_profile(&file.display().to_string()), Ok(file.display().to_string()));
        assert_eq!(profile_args("firefox"), ["--cookies-from-browser", "firefox"]);
        assert_eq!(profile_args("firefox:/home/me/.mozilla/firefox/x.default"), ["--cookies-from-browser", "firefox:/home/me/.mozilla/firefox/x.default"]);
        assert_eq!(profile_args(&file.display().to_string())[0], "--cookies");
        let _ = std::fs::remove_file(file);
    }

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
