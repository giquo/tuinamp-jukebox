//! The pictures of online songs: a YouTube video's thumbnail, a
//! SoundCloud song's artwork. Each is kept next to the songs as
//! `<id>.art` (a JPEG or PNG), whether the song was downloaded or not;
//! cleaning the cache takes those left without their song (see `cache`).
//!
//! YouTube's address is made from the video's id. SoundCloud's isn't, but
//! yt-dlp gives it with each song it lists: those are remembered while
//! Tuinamp runs (`note_address`), and a song that came another way (from a
//! saved playlist) is looked up.

use super::{Source, TrackId, soundcloud, yt_dlp};
use std::{
    collections::HashMap,
    io::Read,
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::Duration,
};

/// No picture is anywhere near this big.
const MAX_BYTES: u64 = 10 * 1024 * 1024;

/// Where SoundCloud's artworks are, by song id.
static ADDRESSES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);

/// yt-dlp said the artwork of `track` is at `url`.
pub(super) fn note_address(track: &TrackId, url: &str) {
    if track.source == Source::Soundcloud && url.starts_with("https://") {
        ADDRESSES.lock().unwrap().insert(track.id.clone(), url.to_string());
    }
}

fn path(track: &TrackId) -> PathBuf {
    track.source.cache_dir().join(format!("{}.art", track.id))
}

/// Whether the picture is on disk already.
pub fn is_cached(track: &TrackId) -> bool {
    path(track).exists()
}

/// The picture's bytes, from the cache or else fetched (and kept). Only
/// for a background thread: it can wait for the network.
pub fn load(track: &TrackId) -> Option<Vec<u8>> {
    if !track.is_valid() {
        return None;
    }
    let path = path(track);
    if let Ok(bytes) = std::fs::read(&path) {
        return Some(bytes);
    }
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("tuinamp/", env!("CARGO_PKG_VERSION")))
        .build();
    let bytes = addresses(track).iter().find_map(|url| get(&agent, url))?;
    // Saved whole or not at all: another thread may be after the same one.
    static SAVED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SAVED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let part = path.with_extension(format!("{}-{n}.part", std::process::id()));
    let saved = std::fs::create_dir_all(track.source.cache_dir())
        .and_then(|()| std::fs::write(&part, &bytes))
        .and_then(|()| std::fs::rename(&part, &path));
    if saved.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    Some(bytes)
}

fn get(agent: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    let resp = agent.get(url).call().ok()?;
    let mut bytes = Vec::new();
    resp.into_reader().take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
    // Not a page saying it's gone.
    image::guess_format(&bytes).ok()?;
    Some(bytes)
}

/// Where the picture may be, the best first.
fn addresses(track: &TrackId) -> Vec<String> {
    match track.source {
        // Not every video has the big one; all have the other.
        Source::Youtube => ["maxresdefault", "hqdefault"]
            .map(|name| format!("https://i.ytimg.com/vi/{}/{name}.jpg", track.id))
            .into(),
        Source::Soundcloud => {
            let noted = ADDRESSES.lock().unwrap().get(&track.id).cloned();
            noted.or_else(|| soundcloud::known_art(&track.id)).or_else(|| look_up(track)).map_or(Vec::new(), |url| sizes(&url))
        }
    }
}

/// SoundCloud's 500 × 500 copy of an artwork, then the one uploaded, which
/// can be of any size.
fn sizes(url: &str) -> Vec<String> {
    let mut all = vec![url.to_string()];
    if url.contains("-original.") {
        all.insert(0, url.replace("-original.", "-t500x500."));
    }
    all
}

fn look_up(track: &TrackId) -> Option<String> {
    let out = yt_dlp()
        .args(["--no-playlist", "--no-warnings", "--skip-download", "--ignore-no-formats-error"])
        .args(["--extractor-args", "soundcloud:formats=none", "--print", "%(thumbnails.-1.url)s"])
        .arg(track.url())
        .output()
        .ok()?;
    let url = String::from_utf8_lossy(&out.stdout).lines().next()?.to_string();
    note_address(track, &url);
    url.starts_with("https://").then_some(url)
}

/// The video whose thumbnail `url` is, for playlists: theirs is one of
/// their videos'.
pub(super) fn video_of(url: &str) -> Option<TrackId> {
    let id = url.strip_prefix("https://i.ytimg.com/vi/")?.split('/').next()?;
    Some(TrackId::new(Source::Youtube, id)).filter(TrackId::is_valid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_addresses() {
        let video = TrackId::new(Source::Youtube, "FGBhQbmPwH8");
        assert_eq!(addresses(&video)[0], "https://i.ytimg.com/vi/FGBhQbmPwH8/maxresdefault.jpg");
        assert_eq!(video_of("https://i.ytimg.com/vi/FGBhQbmPwH8/hq720.jpg?sqp=x&rs=y"), Some(video));
        assert_eq!(video_of("https://i.ytimg.com/pl_c/PLabc/studio_square_thumbnail.jpg"), None);
        assert_eq!(video_of("NA"), None);
        let song = TrackId::new(Source::Soundcloud, "88335161");
        note_address(&song, "https://i1.sndcdn.com/artworks-000045765973-c2x8ko-original.jpg");
        assert_eq!(
            addresses(&song),
            [
                "https://i1.sndcdn.com/artworks-000045765973-c2x8ko-t500x500.jpg",
                "https://i1.sndcdn.com/artworks-000045765973-c2x8ko-original.jpg",
            ]
        );
    }
}
