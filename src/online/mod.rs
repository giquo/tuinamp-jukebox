//! Online songs: search a site's catalogue and fetch a song's audio, both
//! through `yt-dlp`, which has to be installed and on the PATH. Each site
//! is a `Source` (see `source`): YouTube and SoundCloud.
//!
//! No API key: the search is the one anybody gets on the site. With a
//! profile (Settings → Online) the Online tab also lists your own YouTube
//! likes, Watch later and playlists (see `youtube`), and with a SoundCloud
//! user that user's likes and playlists (see `soundcloud`).
//!
//! A search finds songs, or (`Tab` while typing it) playlists, whose songs
//! then open like one of your lists.
//!
//! The first time a song plays (or is added), `yt-dlp` downloads its
//! audio (an AAC `.m4a`, which our decoder plays) to
//! `~/.cache/tuinamp/<source>/<id>.m4a`. It plays while it downloads:
//!
//! ```text
//!  yt-dlp stdout ─▶ download thread ─▶ <id>.m4a.part ─(complete)─▶ <id>.m4a
//!                          │                │
//!                          ▼                ▼
//!              Download (how many bytes) ─▶ Growing ─▶ radio::stream ─▶ player
//! ```
//!
//! The `.m4a` has its index (`moov`) before the audio, so the decoder can
//! start on the first bytes. `Growing` reads the file as far as it's been
//! written and waits for more when it catches up. The song isn't kept in
//! memory: what was just written is still in the OS's file cache, so
//! reading it back is as quick. Seeking needs the whole file, so it works
//! once the download is done (the player then reopens the file). After
//! that the song plays from the file, like any other track.
//!
//! Playlists and the session just keep that path, like any other track, so
//! an online song is a track whose path is in one of those folders (see
//! `track_of`). If the cache gets cleared, it's fetched again the next time
//! it plays. Settings → Online lists the cache, deletes from it, and sets
//! how many days a song can go unplayed before it's deleted at startup
//! (see `cache`).
//!
//! Searches and downloads run on their own threads and report back over a
//! channel, which `App` polls every frame, like the library scan.

mod cache;
pub mod soundcloud;
mod source;
pub mod thumb;
pub mod youtube;

pub use cache::{Cached, cached, clean, link_of, remember, remember_song, remove, size, touch};
pub use source::{SongLink, Source, TrackId, is_online, song_link, track_of};

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    io::{self, Read, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

/// How many results a search asks for.
const RESULTS: usize = 25;

/// What `--print` asks for each song: tab-separated, the title last as
/// it's the one that could have a tab in it. Playlists give the uploader
/// where a search gives the channel (and SoundCloud only the uploader).
/// Before the title, its picture's address (see `thumb`).
const SONG_LINE: &str =
    "%(id)s\t%(duration)s\t%(channel,uploader)s\t%(webpage_url)s\t%(thumbnails.-1.url)s\t%(title)s";

/// One search result.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub track: TrackId,
    pub title: String,
    /// The channel that uploaded it: the closest thing to an artist that a
    /// plain search gives.
    pub channel: String,
    pub secs: u32,
    /// Its page, to share it (see `link_of`).
    pub url: String,
}

/// A list of songs to open: one of your own (Liked videos and the like,
/// a playlist), a SoundCloud user's, or a playlist a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    /// YouTube's id for it; for SoundCloud's, its page (see `soundcloud`).
    pub id: String,
    pub title: String,
    pub kind: ListKind,
    /// Whose it is, for playlists a search found; empty for your own.
    pub owner: String,
    pub source: Source,
    /// The video whose thumbnail it shows, for playlists a search found.
    pub art: Option<TrackId>,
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
    /// A SoundCloud user's likes.
    Likes,
    Playlist,
}

/// The folder every source's songs are cached in, each in a folder of its
/// own (see `Source::cache_dir`).
pub fn cache_root() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("tuinamp")
}

/// What the background threads send back.
pub enum Event {
    /// Results for the search `query`.
    Found { query: String, result: Result<Vec<Song>, String> },
    /// This song was fetched (its file is at `track.path()`), or why not.
    Fetched { track: TrackId, result: Result<(), String> },
    /// The title and channel of a cached song that had none, looked up
    /// (see `Online::name`) and already saved in its `.info`.
    Named { track: TrackId, title: String, channel: String },
    /// Some of the songs of the list `query` that's still loading, `done`
    /// of `of` looked up so far; `Found` has them all at the end (see
    /// `Online::open_sc_list`).
    More { query: String, songs: Vec<Song>, done: usize, of: usize },
    /// Your playlists, as `profile` sees them (see `Online::lists`).
    Lists { profile: String, result: Result<Vec<List>, String> },
    /// `user`'s SoundCloud playlists (see `Online::sc_lists`).
    ScLists { user: String, result: Result<Vec<List>, String> },
    /// Playlists found by the search `query` (see `Online::search_lists`).
    FoundLists { query: String, result: Result<Vec<List>, String> },
    /// The videos `profile` has liked (see `Online::liked`).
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
/// What only YouTube has (your lists, your likes) is in `youtube`.
pub struct Online {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    fetching: HashMap<TrackId, Arc<Download>>,
    /// Songs to download once fewer than `MAX_FETCHES` are, in order.
    waiting: VecDeque<TrackId>,
    /// Cached songs whose titles were looked up (or are being), so each
    /// is asked about once per run, even if the lookup fails.
    named: HashSet<TrackId>,
    /// Held while yt-dlp runs with the profile: with a cookies file it
    /// writes the file back when it's done, and two at once could mix it up.
    signed_in: Arc<Mutex<()>>,
    /// Goes up by one whenever results are asked for: a list still
    /// loading song by song stops when it sees it's no longer wanted.
    asked: Arc<AtomicUsize>,
}

impl Online {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            fetching: HashMap::new(),
            waiting: VecDeque::new(),
            named: HashSet::new(),
            signed_in: Arc::default(),
            asked: Arc::default(),
        }
    }

    /// Other results are wanted now (or none): a list loading song by
    /// song stops. Returns what `asked` is now.
    pub fn stop_loading(&self) -> usize {
        self.asked.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Search `source` for songs. They come back as `Found` with `query`.
    pub fn search(&self, source: Source, query: &str) {
        self.stop_loading();
        let (tx, query) = (self.tx.clone(), query.to_string());
        thread::spawn(move || {
            let result = run_search(source, &query);
            let _ = tx.send(Event::Found { query, result });
        });
    }

    /// Look up the song a link points to (title, channel, length, and
    /// which song it is). It comes back as a `Found` with `query` and
    /// that one song.
    pub fn lookup(&self, query: &str, link: &SongLink) {
        self.stop_loading();
        let (tx, query, link) = (self.tx.clone(), query.to_string(), link.clone());
        thread::spawn(move || {
            let result = run_lookup(link.source, &link.url);
            let _ = tx.send(Event::Found { query, result });
        });
    }

    /// Look up the titles of cached songs that have none (fetched before
    /// titles were kept, and in no playlist), one after the other on a
    /// thread of their own. Each one found is saved in its `.info` and
    /// comes back as `Named`. Ones that can't be found (a video taken
    /// down) are left as they are.
    pub fn name(&mut self, tracks: impl IntoIterator<Item = TrackId>) {
        let tracks: Vec<TrackId> = tracks.into_iter().filter(|t| self.named.insert(t.clone())).collect();
        if tracks.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            for track in tracks {
                if !track.is_valid() {
                    continue;
                }
                let Ok(songs) = run_lookup(track.source, &track.url()) else { continue };
                let Some(song) = songs.into_iter().next() else { continue };
                remember_song(&song);
                let event = Event::Named { track, title: song.title, channel: song.channel };
                if tx.send(event).is_err() {
                    return;
                }
            }
        });
    }

    /// Start downloading `track`, unless it's on disk or already on its
    /// way. With `MAX_FETCHES` underway already, it waits its turn.
    pub fn fetch(&mut self, track: &TrackId) {
        if track.path().exists() || self.is_fetching(track) {
            return;
        }
        if self.fetching.len() >= MAX_FETCHES {
            self.waiting.push_back(track.clone());
        } else {
            self.start_fetch(track);
        }
    }

    fn start_fetch(&mut self, track: &TrackId) {
        let download = Arc::new(Download::new(track.path()));
        self.fetching.insert(track.clone(), download.clone());
        let (tx, track) = (self.tx.clone(), track.clone());
        thread::spawn(move || {
            let result = run_fetch(&track, &download);
            download.update(|p| match &result {
                Ok(()) => p.done = true,
                Err(e) => p.failed = Some(e.clone()),
            });
            let _ = tx.send(Event::Fetched { track, result });
        });
    }

    /// Read `track` as it downloads (starting the download if needed),
    /// from the start. `None` if it's on disk already: play the file.
    /// It's wanted now, so it doesn't wait its turn.
    pub fn stream(&mut self, track: &TrackId) -> Option<Growing> {
        if !self.fetching.contains_key(track) && !track.path().exists() {
            self.waiting.retain(|w| w != track);
            self.start_fetch(track);
        }
        let download = self.fetching.get(track)?.clone();
        Some(Growing::new(download))
    }

    /// Any download underway.
    pub fn busy(&self) -> bool {
        !self.fetching.is_empty()
    }

    /// Downloading, or waiting to.
    pub fn is_fetching(&self, track: &TrackId) -> bool {
        self.fetching.contains_key(track) || self.waiting.contains(track)
    }

    /// The songs downloading now, or waiting to.
    pub fn fetching(&self) -> impl Iterator<Item = TrackId> + '_ {
        self.fetching.keys().chain(&self.waiting).cloned()
    }

    /// What has come in since the last call.
    pub fn poll(&mut self) -> Vec<Event> {
        let events: Vec<Event> = self.rx.try_iter().collect();
        for e in &events {
            if let Event::Fetched { track, .. } = e {
                self.fetching.remove(track);
            }
        }
        // Their turn: as many as there's room for.
        while self.fetching.len() < MAX_FETCHES
            && let Some(track) = self.waiting.pop_front()
        {
            if !track.path().exists() {
                self.start_fetch(&track);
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
        t!("yt-dlp isn't installed (it's needed for YouTube and SoundCloud)").into()
    } else {
        t!("can't run yt-dlp: {e}", e = e)
    }
}

fn run_search(source: Source, query: &str) -> Result<Vec<Song>, String> {
    // `--flat-playlist` lists the results without opening each video,
    // so it takes a second or two rather than a minute. One line per
    // result (see `SONG_LINE`).
    let out = yt_dlp()
        .args(["--flat-playlist", "--no-warnings", "--print", SONG_LINE])
        .arg(source.search(RESULTS, query))
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(failure(&out));
    }
    Ok(parse_results(source, &String::from_utf8_lossy(&out.stdout)))
}

/// The id isn't one `track`'s source gives: a path or a link gone wrong.
fn invalid(track: &TrackId) -> String {
    match track.source {
        Source::Youtube => t!("not a YouTube video id: {id}", id = track.id),
        Source::Soundcloud => t!("not a SoundCloud song id: {id}", id = track.id),
    }
}

/// Why a Go+ song can't be played (see `soundcloud`).
fn preview_only() -> String {
    t!("SoundCloud only has a 30-second preview of that song (it's for Go+ subscribers)").into()
}

/// The song at `url` (a link of `source`'s, tidied up by `song_link`, or
/// a `TrackId::url`).
fn run_lookup(source: Source, url: &str) -> Result<Vec<Song>, String> {
    // Only addresses we made: nothing that yt-dlp could take for an option.
    if !url.starts_with("https://") {
        return Err(t!("not a link to a song: {url}", url = url));
    }
    // `--no-playlist`: a watch?v=…&list=… link is the video, not its list.
    let out = yt_dlp()
        .args(["--no-playlist", "--no-warnings", "--skip-download", "--print", SONG_LINE])
        .arg(url)
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(failure(&out));
    }
    let songs = parse_results(source, &String::from_utf8_lossy(&out.stdout));
    if songs.is_empty() {
        return Err(match source {
            Source::Youtube => t!("that video is a live stream, which can't be played yet").into(),
            Source::Soundcloud => preview_only(),
        });
    }
    Ok(songs)
}

/// The picture's address and the title, the end of a `SONG_LINE`. Lines
/// kept by older versions (see `soundcloud`) have no address.
fn split_art(rest: &str) -> (Option<&str>, &str) {
    match rest.split_once('\t') {
        Some((url, title)) if url.starts_with("https://") => (Some(url), title),
        Some(("NA", title)) => (None, title),
        _ => (None, rest),
    }
}

/// `SONG_LINE`s, from `source`.
fn parse_results(source: Source, text: &str) -> Vec<Song> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.splitn(5, '\t');
            let (id, secs, channel, url, title) = (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
            let (art, title) = split_art(title);
            // Live streams have no duration ("NA"), and can't be fetched
            // as a file anyway; nor can SoundCloud's previews.
            let secs = secs.parse::<f64>().ok().filter(|&s| source.playable(s))? as u32;
            if !source.valid_id(id) {
                return None;
            }
            let track = TrackId::new(source, id);
            if let Some(art) = art {
                thumb::note_address(&track, art);
            }
            Some(Song {
                url: if url.starts_with("https://") { url.into() } else { track.url() },
                track,
                title: title.trim().into(),
                channel: if channel == "NA" { String::new() } else { channel.into() },
                secs,
            })
        })
        .collect()
}

/// Download `track`: yt-dlp writes the audio to its stdout, and each chunk
/// goes to `download` (for playing right away) and to `<id>.m4a.part`,
/// which becomes `<id>.m4a` once it's all there, so a half-downloaded
/// song never looks like a finished one.
fn run_fetch(track: &TrackId, download: &Download) -> Result<(), String> {
    if !track.is_valid() {
        return Err(invalid(track));
    }
    let dir = track.source.cache_dir();
    std::fs::create_dir_all(&dir).map_err(|e| t!("can't create {dir}: {e}", dir = dir.display(), e = e))?;
    let part = &download.part;
    let mut file = File::create(part).map_err(|e| t!("can't write {file}: {e}", file = part.display(), e = e))?;
    // SoundCloud's songs come in pieces (HLS), each saved to a file of its
    // own while it's joined, named after the output: `--Frag1`, … in the
    // folder yt-dlp runs in. Each download gets a folder of its own, so
    // two at once don't take each other's, and none are left where
    // Tuinamp was started from.
    let pieces = std::env::temp_dir().join(format!("tuinamp-{}-{}-{}", std::process::id(), track.source.name(), track.id));
    let _ = std::fs::create_dir_all(&pieces);
    let child = yt_dlp()
        .current_dir(if pieces.is_dir() { pieces.as_path() } else { dir.as_path() })
        .args(["--no-playlist", "--no-warnings", "--quiet", "--no-progress", "-f", track.source.format(), "-o", "-"])
        .args(track.source.fetch_args())
        .arg(track.url())
        .spawn()
        .map_err(not_installed);
    let result = child.and_then(|child| copy_out(track, download, child, &mut file));
    let _ = std::fs::remove_dir_all(&pieces);
    if result.is_err() {
        let _ = std::fs::remove_file(part);
    }
    result
}

/// The rest of `run_fetch`, once yt-dlp is running: its stdout into
/// `file` and `download`, then the file saved under its name.
fn copy_out(track: &TrackId, download: &Download, mut child: std::process::Child, file: &mut File) -> Result<(), String> {
    let (path, part) = (&download.path, &download.part);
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
            return Err(match last_error(&errors) {
                Some(e) if track.source == Source::Soundcloud && soundcloud::preview_only(&e) => preview_only(),
                Some(e) => e,
                None => t!("yt-dlp failed ({status})", status = status),
            });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_print_lines() {
        let got = parse_results(
            Source::Youtube,
            "FGBhQbmPwH8\t322\tDaft Punk\thttps://www.youtube.com/watch?v=FGBhQbmPwH8\thttps://i.ytimg.com/vi/FGBhQbmPwH8/hq720.jpg\tDaft Punk - One More Time\n\
             live1234567\tNA\tSomeone\tNA\tA live stream\n\
             bad\t10\tX\tNA\tToo short an id\n\
             A2VpR8HahKc\t321.0\tNA\tNA\tNA\tTitle\twith a tab\n",
        );
        assert_eq!(
            got,
            vec![
                Song {
                    track: TrackId::new(Source::Youtube, "FGBhQbmPwH8"),
                    title: "Daft Punk - One More Time".into(),
                    channel: "Daft Punk".into(),
                    secs: 322,
                    url: "https://www.youtube.com/watch?v=FGBhQbmPwH8".into(),
                },
                Song {
                    track: TrackId::new(Source::Youtube, "A2VpR8HahKc"),
                    title: "Title\twith a tab".into(),
                    channel: String::new(),
                    secs: 321,
                    url: "https://www.youtube.com/watch?v=A2VpR8HahKc".into(),
                },
            ]
        );
        // SoundCloud's: the uploader as the channel, its page as the
        // link, and no Go+ previews (exactly 30 s).
        let got = parse_results(
            Source::Soundcloud,
            "482248920\t238.544\tHephestosMusic\thttps://soundcloud.com/hephestosmusic/super-mario-world-game-over\tSuper Mario World Game Over\n\
             1367286193\t30.0\tTaylor Swift\thttps://soundcloud.com/taylorswiftofficial/anti-hero\tAnti-Hero\n\
             FGBhQbmPwH8\t322\tX\tNA\tA YouTube id\n",
        );
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].track, TrackId::new(Source::Soundcloud, "482248920"));
        assert_eq!((got[0].channel.as_str(), got[0].secs), ("HephestosMusic", 238));
        assert_eq!(got[0].url, "https://soundcloud.com/hephestosmusic/super-mario-world-game-over");
        // Those lines are as older versions kept them, without the picture's
        // address; now it's before the title.
        assert_eq!(split_art("Super Mario World Game Over"), (None, "Super Mario World Game Over"));
        assert_eq!(split_art("https://i1.sndcdn.com/a-original.jpg\tGame Over"), (Some("https://i1.sndcdn.com/a-original.jpg"), "Game Over"));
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
}
