//! What only YouTube has: its links, and with a profile (Settings →
//! YouTube) your own likes, Watch later and playlists, your
//! subscriptions' latest videos and your history, and which videos
//! you've liked, for the Player's heart.
//!
//! The profile is how yt-dlp gets your sign-in: a browser you're signed in
//! to YouTube with (it reads that browser's cookies), or a `cookies.txt`
//! exported from one. It's only used to list those; searches and downloads
//! stay signed out (see "the profile" below).

pub use super::{List, ListKind};
use super::{Event, Online, RESULTS, SONG_LINE, Song, Source, failure, not_installed, parse_results, yt_dlp};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    thread,
    time::{Duration, SystemTime},
};

/// A YouTube video id (see `Source::valid_id`).
fn valid_id(id: &str) -> bool {
    Source::Youtube.valid_id(id)
}

/// The address of a video, for sharing it.
pub(super) fn link(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

/// The video id in a YouTube link: youtube.com/watch?v=…, youtu.be/…,
/// /shorts/…, /embed/…, /live/…, music.youtube.com too. `None` if `text`
/// isn't one (a bare id isn't taken: it could be a word to search for).
pub(super) fn id_from_link(text: &str) -> Option<String> {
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

/// The signed-in lists, on `Online`'s threads and channel.
impl Online {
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
        self.stop_loading();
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
        self.stop_loading();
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

/// The ids standing for your subscriptions' feed and your history: not
/// playlists, so they can't be mistaken for one (a playlist id has no `:`).
pub const SUBSCRIPTIONS: &str = ":subscriptions";
pub const HISTORY: &str = ":history";
/// How many videos of those two are listed: they go back for ever.
const FEED_VIDEOS: usize = 100;

/// The lists every account has, shown before its playlists.
pub fn fixed_lists() -> Vec<List> {
    let list = |id: &str, title: &str, kind| List {
        id: id.into(),
        title: title.into(),
        kind,
        owner: String::new(),
        source: Source::Youtube,
        art: None,
    };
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
pub(super) fn is_file_profile(profile: &str) -> bool {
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
pub(super) fn profile_args(profile: &str) -> Vec<String> {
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
                source: Source::Youtube,
                art: None,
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
    Ok(parse_results(Source::Youtube, &String::from_utf8_lossy(&out.stdout)))
}

/// Playlists matching `query`: youtube.com's search with its "Playlists"
/// filter (`sp=EgIQAw==`), signed out like the songs' search.
fn run_search_lists(query: &str) -> Result<Vec<List>, String> {
    let url = format!("https://www.youtube.com/results?search_query={}&sp=EgIQAw%3D%3D", url_encode(query));
    let out = yt_dlp()
        .args(["--flat-playlist", "--no-warnings", "--playlist-end", &RESULTS.to_string()])
        .args(["--print", "%(id)s\t%(channel)s\t%(thumbnails.-1.url)s\t%(title)s"])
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
            let mut f = line.splitn(4, '\t');
            let (id, owner, art, title) = (f.next()?, f.next()?, f.next()?, f.next()?);
            valid_list_id(id).then(|| List {
                id: id.into(),
                title: title.trim().into(),
                kind: ListKind::Playlist,
                owner: if owner == "NA" { String::new() } else { owner.into() },
                source: Source::Youtube,
                art: super::thumb::video_of(art),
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
    super::cache_root().join("youtube-liked.txt")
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

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn parses_your_playlists() {
        let got = parse_lists("LL\tLiked videos\nPLabc_DEF-12\tRoad trip \nbad id\tNope\nWL\tWatch later\n");
        assert_eq!(got, vec![List { id: "PLabc_DEF-12".into(), title: "Road trip".into(), kind: ListKind::Playlist, owner: String::new(), source: Source::Youtube, art: None }]);
    }

    #[test]
    fn parses_found_playlists() {
        let got = parse_found_lists(
            "PLWvahZRxLnLPV5ECCHvmLuus6Tjmv4Oir\tGodrules\thttps://i.ytimg.com/vi/FGBhQbmPwH8/hq720.jpg?sqp=x\tBest Of\n\
             bad id\tx\tNA\ty\nPL089D8AFA5E9ADEC1\tNA\tNA\tSongs \n",
        );
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].owner.as_str(), got[0].title.as_str()), ("Godrules", "Best Of"));
        assert_eq!((got[1].owner.as_str(), got[1].title.as_str()), ("", "Songs"));
        assert_eq!(got[0].art.as_ref().map(|a| a.id.as_str()), Some("FGBhQbmPwH8"));
        assert_eq!(got[1].art, None);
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
}
