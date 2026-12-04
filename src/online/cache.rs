//! The songs fetched, each source's in a folder of its own
//! (`Source::cache_dir`).
//!
//! Next to each `<id>.m4a` there's an `<id>.info` with its title and
//! channel (two lines), so Settings can say what's there; the folder
//! itself only has ids. When a song was last played is the `.m4a`'s
//! modified time: the app sets it each time the song is loaded (`touch`).
//! That needs no database, and copying the folder elsewhere keeps it.

use super::{Source, TrackId, track_of};
use std::{
    collections::HashSet,
    fs::File,
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// One song in the cache, for Settings.
#[derive(Clone, Debug)]
pub struct Cached {
    pub track: TrackId,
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
    if track_of(path).is_none() {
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
    let Some(track) = track_of(path) else { return };
    let dir = track.source.cache_dir();
    let info = info_path(&dir, &track.id);
    if !info.exists() && !title.is_empty() && std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(&info, format!("{}\n{}\n", one_line(title), one_line(channel)));
    }
}

fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

/// What's in the cache, every source's, last played first.
pub fn cached() -> Vec<Cached> {
    let mut songs: Vec<Cached> = Source::ALL.into_iter().flat_map(|s| cached_in(&s.cache_dir(), s)).collect();
    sort(&mut songs);
    songs
}

fn sort(songs: &mut [Cached]) {
    songs.sort_by(|a, b| b.played.cmp(&a.played).then_with(|| a.track.id.cmp(&b.track.id)));
}

/// The songs in `dir`, `source`'s folder, last played first.
fn cached_in(dir: &Path, source: Source) -> Vec<Cached> {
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
                track: TrackId::new(source, id),
            })
        })
        .collect();
    sort(&mut songs);
    songs
}

/// Delete a song from the cache (it's fetched again if it plays).
pub fn remove(track: &TrackId) -> io::Result<()> {
    remove_in(&track.source.cache_dir(), &track.id)
}

fn remove_in(dir: &Path, id: &str) -> io::Result<()> {
    let _ = std::fs::remove_file(info_path(dir, id));
    std::fs::remove_file(dir.join(format!("{id}.m4a")))
}

/// Delete the songs not played in `days` days, except those in `keep`.
/// Also the leftovers: half-downloaded `.part` files and `.info`s without
/// their song, once they're a day old. Returns how many songs went and
/// how many bytes that freed.
pub fn clean(days: u32, keep: &HashSet<TrackId>) -> (usize, u64) {
    let now = SystemTime::now();
    Source::ALL.into_iter().fold((0, 0), |(n, bytes), s| {
        let (n2, bytes2) = clean_in(&s.cache_dir(), s, days, keep, now);
        (n + n2, bytes + bytes2)
    })
}

fn clean_in(dir: &Path, source: Source, days: u32, keep: &HashSet<TrackId>, now: SystemTime) -> (usize, u64) {
    let day = Duration::from_secs(24 * 60 * 60);
    let older = |t: SystemTime, d: Duration| now.duration_since(t).is_ok_and(|age| age > d);
    let kept = |id: &str| keep.contains(&TrackId::new(source, id));
    let (mut n, mut bytes) = (0, 0);
    if days > 0 {
        for song in cached_in(dir, source) {
            if older(song.played, day * days) && !keep.contains(&song.track) && remove_in(dir, &song.track.id).is_ok() {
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
            Some((id, "info")) => !dir.join(format!("{id}.m4a")).exists() && !kept(id),
            _ => false,
        };
        let id = name.split('.').next().unwrap_or_default();
        if stale && !kept(id) && e.metadata().and_then(|m| m.modified()).is_ok_and(|t| older(t, day)) {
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

    fn ids(songs: &[Cached]) -> Vec<&str> {
        songs.iter().map(|s| s.track.id.as_str()).collect()
    }

    #[test]
    fn lists_the_cache_last_played_first() {
        let dir = cache_dir_for("list");
        let now = SystemTime::now();
        put(&dir, "aaaaaaaaaaa", 5, now);
        put(&dir, "bbbbbbbbbbb", 1, now);
        let songs = cached_in(&dir, Source::Youtube);
        assert_eq!(ids(&songs), ["bbbbbbbbbbb", "aaaaaaaaaaa"]);
        assert_eq!(songs[0].track.source, Source::Youtube);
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
        let keep = HashSet::from([TrackId::new(Source::Youtube, "kept_______")]);
        assert_eq!(clean_in(&dir, Source::Youtube, 0, &keep, now), (0, 0), "0 days: never");
        assert_eq!(clean_in(&dir, Source::Youtube, 30, &keep, now), (1, 100));
        assert_eq!(ids(&cached_in(&dir, Source::Youtube)), ["new________", "kept_______"]);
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
