//! What only SoundCloud has: its links, and a user's likes and playlists.
//!
//! A SoundCloud link names a song by its page (`soundcloud.com/<artist>/
//! <song>`), not by the number that's its id, so a pasted link is looked
//! up (yt-dlp gives the id) before the song can be fetched. The id is
//! what the cache knows it by (`<id>.m4a`), and yt-dlp fetches it as
//! `api.soundcloud.com/tracks/<id>`.
//!
//! Songs of SoundCloud Go+ (most of the big labels') are only a 30-second
//! preview without a subscription: yt-dlp has no other format for them.
//! Searches leave them out (see `Source::playable`), and fetching one
//! fails with `PREVIEW_ONLY`.
//!
//! A user (Settings → Online, `[soundcloud] user`) is a name as in
//! `soundcloud.com/<name>`: their likes and playlists show in the sidebar.
//! With a YouTube profile that's a browser, yt-dlp also takes your
//! SoundCloud sign-in from it, for your private playlists. Those lists
//! are known by their page (`List::id`).
//!
//! Listing a list's songs quickly (`--flat-playlist`) gives their pages
//! and titles, but not their lengths, which the player needs. Those come
//! from looking up each song, some 0.6 s each: a list's songs come in as
//! they're looked up (`Event::More`), so the first can play right away.
//! Each song looked up is kept (`soundcloud-songs.txt` in the cache), so
//! opening a list again only looks up the songs that weren't there before.

use super::{
    Event, List, ListKind, Online, SONG_LINE, SongLink, Source, TrackId, failure, not_installed, parse_results,
    youtube::{is_file_profile, profile_args},
    yt_dlp,
};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::Stdio,
    sync::atomic::Ordering,
    thread,
};

/// The address yt-dlp fetches a song from.
pub(super) fn url(id: &str) -> String {
    format!("https://api.soundcloud.com/tracks/{id}")
}

/// The ids SoundCloud gives its songs: a number.
pub(super) fn valid_id(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// The first path parts of soundcloud.com that aren't an artist.
const NOT_ARTISTS: [&str; 10] =
    ["discover", "search", "stream", "you", "charts", "stations", "upload", "settings", "pages", "messages"];

/// The second ones that aren't a song: an artist's other pages.
const NOT_SONGS: [&str; 12] = [
    "sets", "albums", "tracks", "likes", "reposts", "popular-tracks", "following", "followers", "comments",
    "spotlight", "recommended", "playlists",
];

/// A word of a soundcloud.com path: letters, digits, `-` and `_`.
fn valid_part(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The song a SoundCloud link points to: a song's page
/// (soundcloud.com/<artist>/<song>, m.soundcloud.com too), a share link
/// (on.soundcloud.com/<code>, which redirects to one), or the song's
/// address by its id (api.soundcloud.com/tracks/<id>). Without what
/// follows `?` (share and tracking tags). `None` for anything else: an
/// artist, a playlist, a private song's secret link.
pub(super) fn song_link(text: &str) -> Option<SongLink> {
    let text = text.trim();
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let path = path.split(['?', '#']).next().unwrap_or("");
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let page = |url: String| Some(SongLink { source: Source::Soundcloud, url, track: None });
    match (host.trim_start_matches("www.").trim_start_matches("m."), parts.as_slice()) {
        ("soundcloud.com", [artist, song])
            if valid_part(artist)
                && valid_part(song)
                && !NOT_ARTISTS.contains(artist)
                && !NOT_SONGS.contains(song) =>
        {
            page(format!("https://soundcloud.com/{artist}/{song}"))
        }
        ("on.soundcloud.com", [code]) if valid_part(code) => page(format!("https://on.soundcloud.com/{code}")),
        ("api.soundcloud.com" | "api-v2.soundcloud.com", ["tracks", id]) if valid_id(id) => {
            let track = TrackId::new(Source::Soundcloud, *id);
            Some(SongLink { source: Source::Soundcloud, url: url(id), track: Some(track) })
        }
        _ => None,
    }
}

/// What yt-dlp says when a song has no format but the preview (see the
/// module docs).
pub(super) fn preview_only(error: &str) -> bool {
    error.contains("Requested format is not available")
}

/// Check what was typed as the user: a name (`hephestosmusic`) or a
/// link to their page (`soundcloud.com/hephestosmusic/likes`). Gives the
/// name, or empty for none.
pub fn check_user(text: &str) -> Result<String, String> {
    let text = text.trim();
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
    let host = rest.split('/').next().unwrap_or_default().to_ascii_lowercase();
    let name = if host.trim_start_matches("www.").trim_start_matches("m.") == "soundcloud.com" {
        rest.split('/').nth(1).unwrap_or_default()
    } else {
        rest.trim_start_matches('@')
    };
    let name = name.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    if name.is_empty() && !text.contains('/') {
        return Ok(String::new());
    }
    if valid_part(&name) && !NOT_ARTISTS.contains(&name.as_str()) {
        Ok(name)
    } else {
        Err(t!("Not a SoundCloud user: {name} (the name in soundcloud.com/name)", name = text))
    }
}

/// `user`'s likes, before their playlists.
pub fn likes(user: &str) -> List {
    List {
        id: format!("https://soundcloud.com/{user}/likes"),
        title: t!("Likes").into(),
        kind: ListKind::Likes,
        owner: String::new(),
        source: Source::Soundcloud,
        art: None,
    }
}

/// A list's page, as `List::id` keeps it: one of soundcloud.com's, so
/// it can't be taken for one of yt-dlp's options.
fn valid_list(url: &str) -> bool {
    let Some(path) = url.strip_prefix("https://soundcloud.com/") else { return false };
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        [user, "likes"] => valid_part(user),
        [user, "sets", set] => valid_part(user) && valid_part(set),
        _ => false,
    }
}

/// A song among a list's: its page (`soundcloud.com/<artist>/<song>`),
/// or past a set's first five, only its id (`api-v2.soundcloud.com/
/// tracks/<id>`). Likes have liked playlists in them too, which are left
/// out.
fn song_page(url: &str) -> bool {
    if let Some(id) = url.strip_prefix("https://api-v2.soundcloud.com/tracks/") {
        return valid_id(id);
    }
    url.strip_prefix("https://soundcloud.com/")
        .is_some_and(|path| matches!(path.split('/').collect::<Vec<_>>().as_slice(), [a, s] if valid_part(a) && valid_part(s) && !NOT_SONGS.contains(s)))
}

/// What yt-dlp says when there's no such user (or list).
fn not_found(e: String, user: &str) -> String {
    if e.contains("404") {
        t!("There's no SoundCloud user called {user}", user = user)
    } else {
        e
    }
}

/// A SoundCloud user's lists, and a list's songs, on `Online`'s threads.
impl Online {
    /// `user`'s playlists (signed in with `profile`, if it's a browser).
    /// They come back as `ScLists`, without the likes (`likes`).
    pub fn sc_lists(&self, profile: &str, user: &str) {
        let (tx, user, profile) = (self.tx.clone(), user.to_string(), sign_in(profile));
        thread::spawn(move || {
            let result = run_lists(&profile, &user);
            let _ = tx.send(Event::ScLists { user, result });
        });
    }

    /// The songs of the list at `url`: they come back as they're looked
    /// up (`More`), then all of them in a `Found` with `query`, like a
    /// search's. It stops if other results are asked for meanwhile.
    pub fn open_sc_list(&self, profile: &str, query: &str, url: &str) {
        let now = self.stop_loading();
        let (tx, asked) = (self.tx.clone(), self.asked.clone());
        let (profile, query, url) = (sign_in(profile), query.to_string(), url.to_string());
        thread::spawn(move || {
            let wanted = || asked.load(Ordering::SeqCst) == now;
            let result = run_list(&profile, &url, wanted, |songs, done, of| {
                let _ = tx.send(Event::More { query: query.clone(), songs, done, of });
            });
            if wanted() {
                let _ = tx.send(Event::Found { query, result });
            }
        });
    }
}

/// The YouTube profile, if it's a browser: SoundCloud's sign-in is in
/// it too. A cookies file isn't used: it's YouTube's, and yt-dlp writes
/// it back when it's done, which two at once could mix up.
fn sign_in(profile: &str) -> String {
    if profile.is_empty() || is_file_profile(profile) { String::new() } else { profile.to_string() }
}

fn run_lists(profile: &str, user: &str) -> Result<Vec<List>, String> {
    if !valid_part(user) {
        return Err(t!("Not a SoundCloud user: {name} (the name in soundcloud.com/name)", name = user));
    }
    let out = yt_dlp()
        .args(profile_args(profile))
        .args(["--flat-playlist", "--no-warnings", "--print", "%(url)s\t%(title)s"])
        .arg(format!("https://soundcloud.com/{user}/sets"))
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(not_found(failure(&out), user));
    }
    Ok(parse_lists(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_lists(text: &str) -> Vec<List> {
    text.lines()
        .filter_map(|line| {
            let (url, title) = line.split_once('\t')?;
            valid_list(url).then(|| List {
                id: url.into(),
                title: title.trim().into(),
                kind: ListKind::Playlist,
                owner: String::new(),
                source: Source::Soundcloud,
                art: None,
            })
        })
        .collect()
}

/// The songs of the list at `url`: first its songs' pages, quickly, then
/// each one looked up for its length (see the module's docs), handed to
/// `more` as they come, with how many are done of how many. Stops when
/// it's no longer `wanted`. Go+ songs (`Source::playable`) are left out.
fn run_list(
    profile: &str,
    url: &str,
    wanted: impl Fn() -> bool,
    mut more: impl FnMut(Vec<super::Song>, usize, usize),
) -> Result<Vec<super::Song>, String> {
    if !valid_list(url) {
        return Err(t!("not a SoundCloud list: {url}", url = url));
    }
    let user = url.trim_start_matches("https://soundcloud.com/").split('/').next().unwrap_or_default();
    let out = yt_dlp()
        .args(profile_args(profile))
        .args(["--flat-playlist", "--no-warnings", "--print", "%(url)s"])
        .arg(url)
        .output()
        .map_err(not_installed)?;
    if !out.status.success() {
        return Err(not_found(failure(&out), user));
    }
    let pages: Vec<String> =
        String::from_utf8_lossy(&out.stdout).lines().filter(|l| song_page(l)).map(String::from).collect();
    if pages.is_empty() || !wanted() {
        return Ok(Vec::new());
    }
    let total = pages.len();
    // Each page's place in the list, to put the songs back in that order.
    let place: HashMap<&str, usize> = pages.iter().enumerate().map(|(i, p)| (p.as_str(), i)).collect();
    // The songs looked up before come first, without asking yt-dlp again
    // (see `known_lines`): only the others are looked up.
    let known = known_lines();
    let mut found: Vec<(usize, super::Song)> = Vec::new();
    let mut todo = Vec::new();
    let mut done = 0;
    for (i, page) in pages.iter().enumerate() {
        match known.get(page) {
            Some(line) => {
                done += 1;
                found.extend(parse_results(Source::Soundcloud, line).into_iter().map(|s| (i, s)));
            }
            None => todo.push(page.as_str()),
        }
    }
    if done > 0 {
        more(found.iter().map(|(_, s)| s.clone()).collect(), done, total);
    }
    if todo.is_empty() || !wanted() {
        return Ok(in_order(found));
    }
    // Each song looked up, in order, its line printed as it's done.
    // `formats=…` that matches none skips asking for its formats: that
    // takes half the time, and only its length is wanted here.
    // Its stderr goes nowhere: unread, it'd fill up and stall yt-dlp. A
    // song that fails (taken down) is just left out.
    let mut child = yt_dlp()
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .args(profile_args(profile))
        .args(["--no-warnings", "--ignore-errors", "--ignore-no-formats-error", "--skip-download"])
        .args(["--extractor-args", "soundcloud:formats=none", "--batch-file", "-", "--print", SONG_LINE])
        .spawn()
        .map_err(not_installed)?;
    if let Some(mut stdin) = child.stdin.take() {
        let list = todo.join("\n") + "\n";
        thread::spawn(move || {
            let _ = stdin.write_all(list.as_bytes());
        });
    }
    for line in BufReader::new(child.stdout.take().expect("piped")).lines() {
        let Ok(line) = line else { break };
        if !wanted() {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(in_order(found));
        }
        // A Go+ song's line counts as done, though it's left out. Either
        // way it's remembered, so it isn't looked up again.
        if line.split('\t').count() >= 5 {
            done += 1;
            remember_line(&line);
        }
        let at = line.split('\t').nth(3).and_then(|url| place.get(url)).copied().unwrap_or(usize::MAX);
        let songs = parse_results(Source::Soundcloud, &line);
        found.extend(songs.iter().cloned().map(|s| (at, s)));
        more(songs, done.min(total), total);
    }
    let _ = child.wait();
    Ok(in_order(found))
}

/// The songs in the order of their list (those of no known place last).
fn in_order(mut found: Vec<(usize, super::Song)>) -> Vec<super::Song> {
    found.sort_by_key(|(at, _)| *at);
    found.into_iter().map(|(_, song)| song).collect()
}

/// Where the lines of the songs looked up are kept, one per line (see
/// `remember_line`): a list of 400 songs takes minutes to look up, and
/// most of them don't change between two openings of it.
fn known_path() -> PathBuf {
    super::cache_root().join("soundcloud-songs.txt")
}

/// The songs looked up before, by their page: each one's `SONG_LINE`, as
/// yt-dlp printed it. Only lines with all their fields count.
fn known_lines() -> HashMap<String, String> {
    let Ok(text) = std::fs::read_to_string(known_path()) else { return HashMap::new() };
    text.lines()
        .filter(|l| l.split('\t').count() >= 5)
        .filter_map(|l| Some((l.split('\t').nth(3)?.to_string(), l.to_string())))
        .collect()
}

/// The address of a song's artwork, if its line was kept with it.
pub(super) fn known_art(id: &str) -> Option<String> {
    let text = std::fs::read_to_string(known_path()).ok()?;
    let line = text.lines().rev().find(|l| l.split('\t').next() == Some(id))?;
    super::split_art(line.splitn(5, '\t').nth(4)?).0.map(String::from)
}

/// Keep a song's `SONG_LINE` (see `known_lines`). A song looked up is kept
/// as it is, even if it can't be played (a Go+ preview): it's not asked
/// about again either way.
fn remember_line(line: &str) {
    let path = known_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(text: &str) -> Option<String> {
        song_link(text).filter(|l| l.track.is_none()).map(|l| l.url)
    }

    #[test]
    fn reads_the_user() {
        assert_eq!(check_user("hephestosmusic"), Ok("hephestosmusic".into()));
        assert_eq!(check_user(" HephestosMusic "), Ok("hephestosmusic".into()));
        assert_eq!(check_user("https://soundcloud.com/hephestosmusic/likes?ref=x"), Ok("hephestosmusic".into()));
        assert_eq!(check_user("m.soundcloud.com/lofi_girl"), Ok("lofi_girl".into()));
        assert_eq!(check_user(""), Ok(String::new()));
        assert!(check_user("two words").is_err());
        assert!(check_user("soundcloud.com/discover").is_err());
        assert!(check_user("https://youtube.com/@someone").is_err());
        assert!(check_user("--exec=rm").is_err());
    }

    #[test]
    fn puts_songs_back_in_their_list_order() {
        let song = |id: &str| super::super::Song {
            track: TrackId::new(Source::Soundcloud, id),
            title: id.into(),
            channel: String::new(),
            secs: 100,
            url: String::new(),
        };
        let found = vec![(2, song("c")), (usize::MAX, song("x")), (0, song("a"))];
        let ids: Vec<String> = in_order(found).into_iter().map(|s| s.track.id).collect();
        assert_eq!(ids, ["a", "c", "x"]);
    }

    #[test]
    fn knows_lists_and_songs_by_their_page() {
        assert_eq!(likes("hephestosmusic").id, "https://soundcloud.com/hephestosmusic/likes");
        assert!(valid_list("https://soundcloud.com/hephestosmusic/likes"));
        assert!(valid_list("https://soundcloud.com/hephestosmusic/sets/modern-comfort-album"));
        assert!(!valid_list("https://soundcloud.com/hephestosmusic"));
        assert!(!valid_list("--batch-file=/etc/passwd"));
        assert!(song_page("https://soundcloud.com/stonesthrow/kiefer-what-a-day"));
        // A set's songs past its first five.
        assert!(song_page("https://api-v2.soundcloud.com/tracks/411759153"));
        assert!(!song_page("https://api-v2.soundcloud.com/tracks/x;rm"));
        // A liked playlist, among the likes.
        assert!(!song_page("https://soundcloud.com/aethershop/sets/supernasty-808"));
        let lists = parse_lists(
            "https://soundcloud.com/hephestosmusic/sets/puzzled-album\tPuzzled (Album)\nNA\tbroken\n",
        );
        assert_eq!(lists.len(), 1);
        assert_eq!((lists[0].title.as_str(), lists[0].source), ("Puzzled (Album)", Source::Soundcloud));
    }

    #[test]
    fn finds_songs_in_links() {
        let song = Some("https://soundcloud.com/hephestosmusic/super-mario-world-game-over".to_string());
        for l in [
            "https://soundcloud.com/hephestosmusic/super-mario-world-game-over",
            "  soundcloud.com/hephestosmusic/super-mario-world-game-over/\n",
            "https://m.soundcloud.com/hephestosmusic/super-mario-world-game-over?si=abc&utm_source=clipboard",
            "http://www.soundcloud.com/hephestosmusic/super-mario-world-game-over#t=1:00",
        ] {
            assert_eq!(page(l), song, "{l}");
        }
        assert_eq!(page("https://on.soundcloud.com/AbC123xyz"), Some("https://on.soundcloud.com/AbC123xyz".into()));
        let by_id = song_link("https://api.soundcloud.com/tracks/482248920").unwrap();
        assert_eq!(by_id.track, Some(TrackId::new(Source::Soundcloud, "482248920")));
        assert_eq!(by_id.url, "https://api.soundcloud.com/tracks/482248920");
        for l in [
            "https://soundcloud.com/hephestosmusic",
            "https://soundcloud.com/hephestosmusic/sets/lofi",
            "https://soundcloud.com/hephestosmusic/likes",
            "https://soundcloud.com/hephestosmusic/song/s-SeCrEt",
            "https://soundcloud.com/discover/sets",
            "https://soundcloud.com/search/sounds?q=lofi",
            "https://soundcloud.com/a/b c",
            "https://api.soundcloud.com/tracks/12ab",
            "https://example.com/hephestosmusic/song",
            "lofi hip hop",
        ] {
            assert!(song_link(l).is_none(), "{l}");
        }
    }

    #[test]
    fn checks_ids() {
        assert!(valid_id("482248920"));
        assert!(!valid_id(""));
        assert!(!valid_id("48224892a"));
        assert!(!valid_id("123456789012345678901"));
    }
}
