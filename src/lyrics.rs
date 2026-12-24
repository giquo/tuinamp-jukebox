//! A song's lyrics, from the first of these that has them:
//!
//! 0. the ones picked by hand (`<data dir>/lyrics/picked/`, see
//!    `ui::lyrics_dialog`), or that there are none;
//! 1. a `.lrc` or `.txt` file next to it, with its name;
//! 2. the lyrics in its tags;
//! 3. the cache: what was found online before (`<data dir>/lyrics/`);
//! 4. [LRCLIB](https://lrclib.net), a free lyrics database with no
//!    account, asked by artist, title, album and length.
//!
//! LRC lyrics ("[01:23.45]a line") carry the time each line is sung, so
//! the view can follow the song; plain ones are scrolled by hand.
//!
//! `load` can wait for the network, so it runs on its own thread (`spawn`).

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
    thread,
    time::Duration,
};

use lofty::{prelude::*, tag::ItemKey};

const SERVER: &str = "https://lrclib.net/api";
/// How far off a search result's length can be and still be timed right.
const SAME_LENGTH_SECS: f64 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// When it's sung, in seconds; `None` in plain lyrics.
    pub at: Option<f64>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Lyrics {
    /// Every line has its time (`synced`), or none does.
    Words { lines: Vec<Line>, synced: bool },
    Instrumental,
    NotFound,
    /// The server couldn't be asked: worth trying again later.
    Offline,
}

/// The song whose lyrics are wanted.
#[derive(Clone, Debug)]
pub struct Song {
    /// The file, or an online song's address.
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub secs: f64,
}

/// `load` on a thread of its own.
pub fn spawn(song: Song, cache: PathBuf) -> Receiver<Lyrics> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let _ = tx.send(load(&song, &cache));
    });
    rx
}

/// Picked by hand: none of the lyrics found are the song's.
const NONE: &str = "[none]";

/// Where the lyrics picked by hand for a song are. Apart from the cache,
/// which only has what can be found again.
fn picked_file(song: &Song, cache: &Path) -> PathBuf {
    let (artist, title) = search_names(song);
    let name = if title.is_empty() { crate::util::file_name(&song.path) } else { title };
    cache.join("picked").join(cache_name(&artist, &name, song.secs))
}

/// Keep `text` as the song's lyrics; `None`, that it has none.
pub fn pick(song: &Song, cache: &Path, text: Option<&str>) -> std::io::Result<()> {
    let file = picked_file(song, cache);
    fs::create_dir_all(cache.join("picked"))?;
    fs::write(file, text.unwrap_or(NONE))
}

/// Forget the ones picked, and the cached ones, so they're looked up again.
pub fn unpick(song: &Song, cache: &Path) -> std::io::Result<()> {
    let (artist, title) = search_names(song);
    for file in [picked_file(song, cache), cache.join(cache_name(&artist, &title, song.secs))] {
        match fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// The artist and title a song is looked up with.
pub fn search_names(song: &Song) -> (String, String) {
    names(&song.artist, &song.title, crate::online::track_of(&song.path).is_some())
}

/// Lyrics to pick from.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 0 when it isn't known.
    pub secs: f64,
    /// As kept: LRC only when it fits the song's length.
    pub text: String,
}

/// Every lyrics LRCLIB has for these words, on a thread of its own. With
/// no artist, the title's words are looked for anywhere.
pub fn search(artist: String, title: String, secs: f64) -> Receiver<Result<Vec<Found>, ()>> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let request = agent().get(&format!("{SERVER}/search"));
        let request = if artist.is_empty() || title.is_empty() {
            request.query("q", format!("{artist} {title}").trim())
        } else {
            request.query("artist_name", &artist).query("track_name", &title)
        };
        let found = get(request).map(|r| r.map_or(Vec::new(), |r| candidates(&r, secs)));
        let _ = tx.send(found);
    });
    rx
}

/// The search's results that have lyrics, the same ones only once.
fn candidates(found: &serde_json::Value, secs: f64) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for r in found.as_array().into_iter().flatten() {
        let length = r["duration"].as_f64().unwrap_or(0.0);
        let text = text_of(r, (length - secs).abs() <= SAME_LENGTH_SECS).or_else(|| text_of(r, true).map(|t| untimed(&t)));
        let Some(text) = text else { continue };
        let of = |name: &str| r[name].as_str().unwrap_or_default().to_string();
        let one = Found { title: of("trackName"), artist: of("artistName"), album: of("albumName"), secs: length, text };
        if !out.contains(&one) {
            out.push(one);
        }
    }
    out
}

/// LRC lyrics without their times, for a recording of another length.
fn untimed(text: &str) -> String {
    match parse(text) {
        Lyrics::Words { lines, .. } => lines.into_iter().map(|l| l.text).collect::<Vec<_>>().join("\n"),
        _ => text.to_string(),
    }
}

fn load(song: &Song, cache: &Path) -> Lyrics {
    if let Some(text) = read_text(&picked_file(song, cache)) {
        return if text.trim() == NONE { Lyrics::NotFound } else { parse(&text) };
    }
    let online = crate::online::track_of(&song.path).is_some();
    if !online {
        let beside = ["lrc", "txt"].iter().find_map(|ext| read_text(&song.path.with_extension(ext)));
        if let Some(found) = beside.or_else(|| tagged(&song.path)).map(|t| parse(&t)) {
            return found;
        }
    }
    let (artist, title) = names(&song.artist, &song.title, online);
    if artist.is_empty() || title.is_empty() {
        return Lyrics::NotFound;
    }
    let cached = cache.join(cache_name(&artist, &title, song.secs));
    if let Some(text) = read_text(&cached) {
        return parse(&text);
    }
    match fetch(&artist, &title, &song.album, song.secs) {
        Ok(Some(text)) => {
            // Only a cache: not being able to write it is no trouble.
            let _ = fs::create_dir_all(cache).and_then(|()| fs::write(&cached, &text));
            parse(&text)
        }
        Ok(None) => Lyrics::NotFound,
        Err(()) => Lyrics::Offline,
    }
}

/// A text file, UTF-8 or else Latin-1 (old .lrc files often are).
pub fn read_text(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect());
    (!text.trim().is_empty()).then_some(text)
}

fn tagged(path: &Path) -> Option<String> {
    let file = lofty::read_from_path(path).ok()?;
    file.tags()
        .iter()
        .find_map(|tag| tag.get_string(ItemKey::Lyrics).or_else(|| tag.get_string(ItemKey::UnsyncLyrics)))
        .filter(|t| !t.trim().is_empty())
        .map(String::from)
}

/// The artist and title to look up: without the track number some titles
/// start with, and for online songs without "(Official Video)" and the
/// like, taking "Artist - Song" apart.
fn names(artist: &str, title: &str, online: bool) -> (String, String) {
    let mut artist = artist.trim().to_string();
    let mut title = title.trim();
    let digits = title.len() - title.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    // "01 Song", "01. Song", "10-Song", but not "7 Years".
    if digits >= 2 {
        let rest = title[digits..].trim_start_matches([' ', '.', '-', '_']);
        if rest.len() < title.len() - digits && !rest.is_empty() {
            title = rest;
        }
    }
    let mut title = title.strip_suffix(".mp3").unwrap_or(title).to_string();
    if online {
        for (open, close) in [('(', ')'), ('[', ']')] {
            while let Some(from) = title.find(open)
                && let Some(len) = title[from..].find(close)
            {
                title.replace_range(from..=from + len, "");
            }
        }
        if let Some((who, song)) = title.split_once(" - ") {
            artist = who.trim().to_string();
            title = song.to_string();
        }
        artist = artist.trim_end_matches(" - Topic").to_string();
    }
    (artist, title.trim().to_string())
}

/// The cache's file for a song, readable so a wrong one can be found and
/// deleted.
fn cache_name(artist: &str, title: &str, secs: f64) -> String {
    let safe: String = format!("{artist} - {title}")
        .chars()
        .map(|c| if c.is_alphanumeric() || " -'".contains(c) { c } else { '_' })
        .take(60)
        .collect();
    format!("{safe} ({}).lrc", secs.round() as u64)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("tuinamp/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// The server's answer; `None` when it has nothing.
fn get(request: ureq::Request) -> Result<Option<serde_json::Value>, ()> {
    match request.call() {
        Ok(r) => r
            .into_string()
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .map(Some)
            .ok_or(()),
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(_) => Err(()),
    }
}

/// The lyrics' text on LRCLIB: the exact song first, else a search.
fn fetch(artist: &str, title: &str, album: &str, secs: f64) -> Result<Option<String>, ()> {
    let agent = agent();
    if !album.is_empty() && secs > 0.0 {
        let exact = agent
            .get(&format!("{SERVER}/get"))
            .query("artist_name", artist)
            .query("track_name", title)
            .query("album_name", album)
            .query("duration", &format!("{}", secs.round()));
        if let Some(text) = get(exact)?.and_then(|r| text_of(&r, true)) {
            return Ok(Some(text));
        }
    }
    let search = agent.get(&format!("{SERVER}/search")).query("artist_name", artist).query("track_name", title);
    let Some(found) = get(search)? else { return Ok(None) };
    Ok(best(found.as_array().map_or(&[], Vec::as_slice), secs))
}

/// The search result to take: a synced one as long as the song, else any
/// one's plain words (its timing would be off).
fn best(found: &[serde_json::Value], secs: f64) -> Option<String> {
    let same = |r: &&serde_json::Value| r["duration"].as_f64().is_some_and(|d| (d - secs).abs() <= SAME_LENGTH_SECS);
    found
        .iter()
        .filter(same)
        .find(|r| r["syncedLyrics"].is_string())
        .and_then(|r| text_of(r, true))
        .or_else(|| found.iter().filter(same).find_map(|r| text_of(r, true)))
        .or_else(|| found.iter().find_map(|r| text_of(r, false)))
}

/// A result's lyrics, `timed` ones if it has them and they're wanted.
fn text_of(r: &serde_json::Value, timed: bool) -> Option<String> {
    if r["instrumental"].as_bool() == Some(true) {
        return timed.then(|| "[instrumental]".to_string());
    }
    let field = |name: &str| r[name].as_str().filter(|s| !s.trim().is_empty()).map(String::from);
    field("syncedLyrics").filter(|_| timed).or_else(|| field("plainLyrics"))
}

/// LRC or plain text.
pub fn parse(text: &str) -> Lyrics {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim() == "[instrumental]" {
        return Lyrics::Instrumental;
    }
    // [offset:+n] moves every line n milliseconds earlier.
    let offset = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("[offset:")?.strip_suffix(']')?.trim().parse::<f64>().ok())
        .map_or(0.0, |ms| ms / 1000.0);
    let mut timed = Vec::new();
    let mut plain = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        // A line sung more than once has a time for each.
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            match time(tag) {
                Some(at) => times.push(at),
                // [ar:…], [ti:…] and the like.
                None if tag.split_once(':').is_some_and(|(k, _)| k.len() <= 6 && k.chars().all(|c| c.is_ascii_alphabetic())) => {}
                // "[Chorus]" is part of the words.
                None => break,
            }
            rest = after.trim_start();
        }
        let words = strip_word_times(rest);
        for at in &times {
            timed.push(Line { at: Some((at - offset).max(0.0)), text: words.clone() });
        }
        if times.is_empty() && !(words.is_empty() && line.trim().starts_with('[')) {
            plain.push(Line { at: None, text: words });
        }
    }
    let synced = !timed.is_empty();
    let mut lines = if synced { timed } else { plain };
    lines.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
    while lines.last().is_some_and(|l| l.text.is_empty() && !synced) {
        lines.pop();
    }
    if lines.iter().all(|l| l.text.is_empty()) {
        return Lyrics::NotFound;
    }
    Lyrics::Words { lines, synced }
}

/// "01:23.45" in seconds.
fn time(tag: &str) -> Option<f64> {
    let (m, s) = tag.split_once(':')?;
    let m: u32 = m.parse().ok()?;
    let s: f64 = s.parse().ok().filter(|s: &f64| s.is_finite() && *s >= 0.0)?;
    Some(m as f64 * 60.0 + s)
}

/// Without the `<00:12.34>` times some files put before each word.
fn strip_word_times(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, after)) = rest.split_once('<') {
        out.push_str(before);
        match after.split_once('>') {
            Some((tag, after)) if time(tag).is_some() => rest = after,
            _ => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(l: Lyrics) -> (Vec<(Option<f64>, String)>, bool) {
        match l {
            Lyrics::Words { lines, synced } => (lines.into_iter().map(|l| (l.at, l.text)).collect(), synced),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reads_lrc() {
        let lrc = "[ar:Someone]\n[offset:500]\n[00:12.00][01:00.50]chorus\n[00:05.00]<00:05.00>one <00:06.00>two\n";
        let (lines, synced) = words(parse(lrc));
        assert!(synced);
        assert_eq!(lines, [(Some(4.5), "one two".into()), (Some(11.5), "chorus".into()), (Some(60.0), "chorus".into())]);
    }

    #[test]
    fn reads_plain_text() {
        let (lines, synced) = words(parse("[Verse]\nfirst\n\nsecond\n\n"));
        assert!(!synced);
        let text: Vec<&str> = lines.iter().map(|l| l.1.as_str()).collect();
        assert_eq!(text, ["[Verse]", "first", "", "second"]);
        assert_eq!(parse("[instrumental]"), Lyrics::Instrumental);
        assert_eq!(parse("[ar:x]\n"), Lyrics::NotFound);
    }

    #[test]
    fn tidies_names_for_the_search() {
        assert_eq!(names("A", "01 Song", false).1, "Song");
        assert_eq!(names("A", "10-Song.mp3", false).1, "Song");
        assert_eq!(names("A", "7 Years", false).1, "7 Years");
        assert_eq!(names("A", "1999", false).1, "1999");
        assert_eq!(
            names("Channel", "Who - Song (Official Video) [HD]", true),
            ("Who".into(), "Song".into())
        );
        assert_eq!(names("Who - Topic", "Song", true), ("Who".into(), "Song".into()));
    }

    #[test]
    fn picked_lyrics_win_until_forgotten() {
        let dir = std::env::temp_dir().join(format!("tuinamp-picked-{}", std::process::id()));
        let cache = dir.join("lyrics");
        fs::create_dir_all(&cache).unwrap();
        let song = Song {
            path: dir.join("song.mp3"),
            title: "Santo".into(),
            artist: "Someone".into(),
            album: String::new(),
            secs: 200.0,
        };
        // Beside the song, so nothing here asks the network.
        fs::write(dir.join("song.txt"), "wrong").unwrap();
        assert_eq!(load(&song, &cache), parse("wrong"));
        pick(&song, &cache, Some("right")).unwrap();
        assert_eq!(load(&song, &cache), parse("right"));
        pick(&song, &cache, None).unwrap();
        assert_eq!(load(&song, &cache), Lyrics::NotFound);
        unpick(&song, &cache).unwrap();
        unpick(&song, &cache).unwrap();
        assert_eq!(load(&song, &cache), parse("wrong"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn times_only_fit_a_song_as_long() {
        let r = serde_json::json!([
            { "trackName": "a", "duration": 200.0, "syncedLyrics": "[00:01.00]one", "plainLyrics": "one" },
            { "trackName": "a", "duration": 200.0, "syncedLyrics": "[00:01.00]one", "plainLyrics": "one" },
            { "trackName": "b", "duration": 300.0, "syncedLyrics": "[00:01.00]two", "plainLyrics": null },
            { "trackName": "c", "duration": 200.0, "syncedLyrics": null, "plainLyrics": null },
        ]);
        let texts: Vec<String> = candidates(&r, 201.0).into_iter().map(|f| f.text).collect();
        assert_eq!(texts, ["[00:01.00]one", "two"]);
    }

    #[test]
    fn takes_the_search_result_that_fits() {
        let found = serde_json::json!([
            { "duration": 300.0, "syncedLyrics": "[00:01.00]long", "plainLyrics": "long" },
            { "duration": 201.0, "syncedLyrics": "[00:01.00]right", "plainLyrics": "right" },
        ]);
        let found = found.as_array().unwrap();
        assert_eq!(best(found, 200.0).as_deref(), Some("[00:01.00]right"));
        // None as long as the song: the words alone.
        assert_eq!(best(found, 100.0).as_deref(), Some("long"));
    }
}
