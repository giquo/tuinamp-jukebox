//! Saved playlists: `.m3u8` files in `~/.local/share/tuinamp/playlists/`.
//!
//! Extended M3U, the format most players read: a `#EXTM3U` header, then
//! for each track an `#EXTINF:<seconds>,<artist> - <title>` line and its
//! path. The file name (without `.m3u8`) is the playlist's name.
//!
//! Only the paths matter when loading: titles and lengths come from the
//! library when the track is in it, and from the `#EXTINF` line otherwise.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use crate::playlist::Entry;

pub const EXT: &str = "m3u8";
/// Longest name accepted, in characters.
const MAX_NAME: usize = 80;

/// A saved playlist, as the Manage tab lists it.
pub struct SavedList {
    pub name: String,
    pub path: PathBuf,
    pub tracks: usize,
    pub secs: u64,
}

/// One track read from a playlist file.
#[derive(Debug, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    /// From `#EXTINF`: seconds, and "artist - title".
    pub secs: Option<u64>,
    pub label: Option<String>,
}

/// Where the playlists live: next to the library database.
pub fn default_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map_or_else(|| PathBuf::from("playlists"), |d| d.join("playlists"))
}

/// Every playlist in `dir`, A to Z (ignoring case). A missing folder is
/// just no playlists yet.
pub fn list(dir: &Path) -> Vec<SavedList> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<SavedList> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT) || e.eq_ignore_ascii_case("m3u")))
        .filter_map(|path| {
            let text = fs::read_to_string(&path).ok()?;
            let items = parse(&text, path.parent().unwrap_or(dir));
            Some(SavedList {
                name: path.file_stem()?.to_string_lossy().into_owned(),
                tracks: items.len(),
                secs: items.iter().filter_map(|i| i.secs).sum(),
                path,
            })
        })
        .collect();
    out.sort_by_key(|s| s.name.to_lowercase());
    out
}

pub fn read(path: &Path) -> io::Result<Vec<Item>> {
    let text = fs::read_to_string(path)?;
    Ok(parse(&text, path.parent().unwrap_or(Path::new("."))))
}

/// The tracks of an M3U file. Relative paths are taken from `dir` (the
/// playlist's folder); web addresses are skipped.
fn parse(text: &str, dir: &Path) -> Vec<Item> {
    let mut out = Vec::new();
    let mut info: Option<(Option<u64>, Option<String>)> = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (secs, label) = rest.split_once(',').unwrap_or((rest, ""));
            let secs = secs.trim().parse::<i64>().ok().filter(|&s| s > 0).map(|s| s as u64);
            let label = Some(label.trim().to_string()).filter(|l| !l.is_empty());
            info = Some((secs, label));
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (secs, label) = info.take().unwrap_or((None, None));
        if line.contains("://") && !line.starts_with("file://") {
            continue;
        }
        let path = PathBuf::from(line.strip_prefix("file://").unwrap_or(line));
        let path = if path.is_absolute() { path } else { dir.join(path) };
        out.push(Item { path, secs, label });
    }
    out
}

/// Write `entries` as `dir/<name>.m3u8`. Written to a temporary file
/// first and then moved into place, so a crash halfway never leaves a
/// half-written playlist.
pub fn write(dir: &Path, name: &str, entries: &[Entry]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let mut text = String::from("#EXTM3U\n");
    for e in entries {
        // "Unknown Artist" is ours, not a tag: leave it out.
        let label = match e.artist.as_str() {
            "" | crate::library::UNKNOWN_ARTIST => e.title.clone(),
            a => format!("{a} - {}", e.title),
        };
        // A line break in a tag would start a new line in the file.
        let label: String = label.chars().filter(|c| !c.is_control()).collect();
        text.push_str(&format!("#EXTINF:{},{label}\n", e.duration_ms / 1000));
        text.push_str(&e.path.to_string_lossy());
        text.push('\n');
    }
    let path = file_for(dir, name);
    let tmp = dir.join(format!(".{name}.{EXT}.tmp"));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, &path)?;
    Ok(path)
}

/// Files were renamed: point the saved playlists that have them at the new
/// names. Returns how many playlists changed.
pub fn rename_paths(dir: &Path, moves: &HashMap<PathBuf, PathBuf>) -> usize {
    let mut changed = 0;
    for list in list(dir) {
        let Ok(text) = fs::read_to_string(&list.path) else { continue };
        let base = list.path.parent().unwrap_or(dir);
        let mut hit = false;
        let lines: Vec<String> = text
            .lines()
            .map(|line| {
                let l = line.trim().trim_start_matches('\u{feff}');
                if l.is_empty() || l.starts_with('#') || l.contains("://") && !l.starts_with("file://") {
                    return line.to_string();
                }
                let path = PathBuf::from(l.strip_prefix("file://").unwrap_or(l));
                let path = if path.is_absolute() { path } else { base.join(path) };
                match moves.get(&path) {
                    Some(to) => {
                        hit = true;
                        to.to_string_lossy().into_owned()
                    }
                    None => line.to_string(),
                }
            })
            .collect();
        if !hit {
            continue;
        }
        let tmp = base.join(format!(".{}.{EXT}.tmp", list.name));
        let mut out = lines.join("\n");
        out.push('\n');
        if fs::write(&tmp, out).and_then(|()| fs::rename(&tmp, &list.path)).is_ok() {
            changed += 1;
        }
    }
    changed
}

pub fn file_for(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.{EXT}"))
}

/// Check a name typed for a playlist; returns it trimmed. It becomes a
/// file name, so no slashes and nothing hidden.
pub fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(t!("Type a name").into());
    }
    if name.contains(['/', '\\']) {
        return Err(t!("A name can't have / or \\ in it").into());
    }
    if name.starts_with('.') {
        return Err(t!("A name can't start with a dot").into());
    }
    if name.chars().any(char::is_control) {
        return Err(t!("A name can't have control characters").into());
    }
    if name.chars().count() > MAX_NAME {
        return Err(t!("Keep it under {max} characters", max = MAX_NAME));
    }
    Ok(name.to_string())
}

/// "artist - title" from `#EXTINF`, split back up (for tracks that
/// aren't in the library).
pub fn split_label(label: &str) -> (String, String) {
    match label.split_once(" - ") {
        Some((a, t)) => (a.trim().to_string(), t.trim().to_string()),
        None => (String::new(), label.trim().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, title: &str, artist: &str, secs: u32) -> Entry {
        Entry {
            path: path.into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration_ms: secs * 1000,
            bitrate: None,
            sample_rate: None,
        }
    }

    #[test]
    fn parses_extended_m3u() {
        let text = "\u{feff}#EXTM3U\r\n#EXTINF:215,Daft Punk - Contact\r\n/music/contact.flac\r\n\
                    # a comment\nrelative/song.mp3\nhttp://radio.example/stream\n#EXTINF:-1,\n/x.ogg\n";
        let items = parse(text, Path::new("/lists"));
        assert_eq!(
            items,
            vec![
                Item { path: "/music/contact.flac".into(), secs: Some(215), label: Some("Daft Punk - Contact".into()) },
                Item { path: "/lists/relative/song.mp3".into(), secs: None, label: None },
                Item { path: "/x.ogg".into(), secs: None, label: None },
            ]
        );
    }

    #[test]
    fn write_then_list_and_read() {
        let dir = std::env::temp_dir().join(format!("tuinamp-saved-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let entries = [entry("/m/a.mp3", "A", "Art", 60), entry("/m/b.mp3", "B", "", 90)];
        write(&dir, "Mix", &entries).unwrap();
        let lists = list(&dir);
        assert_eq!(lists.len(), 1);
        assert_eq!((lists[0].name.as_str(), lists[0].tracks, lists[0].secs), ("Mix", 2, 150));
        let items = read(&lists[0].path).unwrap();
        assert_eq!(items[0].label.as_deref(), Some("Art - A"));
        assert_eq!(items[1].label.as_deref(), Some("B"));
        // No temporary file left behind.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names() {
        assert_eq!(clean_name("  Road trip "), Ok("Road trip".into()));
        assert!(clean_name("").is_err());
        assert!(clean_name("a/b").is_err());
        assert!(clean_name(".hidden").is_err());
    }

    #[test]
    fn labels() {
        assert_eq!(split_label("Daft Punk - Contact"), ("Daft Punk".into(), "Contact".into()));
        assert_eq!(split_label("Untitled"), (String::new(), "Untitled".into()));
    }
}
