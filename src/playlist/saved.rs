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

/// What `import` did.
#[derive(Debug)]
pub struct Imported {
    /// The new playlist's name.
    pub name: String,
    pub tracks: usize,
    /// Tracks whose file isn't there.
    pub missing: Vec<PathBuf>,
    /// Web addresses, which playlists don't play.
    pub web: usize,
    /// A playlist of that name was written over (`--replace`).
    pub replaced: bool,
}

/// `tuinamp import`: copy the playlist in `file` into `dir`. Relative paths
/// are made absolute (they'd be read from `dir` otherwise), and an old
/// Latin-1 file is rewritten as UTF-8. A playlist of the same name is kept
/// and the new one gets a number, unless `replace` writes over it.
pub fn import(file: &Path, dir: &Path, replace: bool) -> Result<Imported, String> {
    if !file.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT) || e.eq_ignore_ascii_case("m3u")) {
        return Err(t!("Not a .m3u or .m3u8 file").into());
    }
    let bytes = fs::read(file).map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect());
    let file = std::path::absolute(file).map_err(|e| e.to_string())?;
    let base = file.parent().unwrap_or(Path::new("/"));
    let mut out = String::new();
    let mut web = 0;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            out.push_str(line);
        } else if line.contains("://") && !line.starts_with("file://") {
            web += 1;
            out.push_str(line);
        } else {
            out.push_str(&resolve(line, base).to_string_lossy());
        }
        out.push('\n');
    }
    let items = parse(&out, dir);
    if items.is_empty() {
        return Err(t!("No tracks in it").into());
    }
    let stem = clean_name(&file.file_stem().unwrap_or_default().to_string_lossy())?;
    // The file that has this name, if one does.
    let taken = |name: &str| {
        [file_for(dir, name), dir.join(format!("{name}.m3u"))].into_iter().find(|p| p.exists())
    };
    let mut name = stem.clone();
    let existing = if replace { taken(&stem) } else { None };
    let replaced = existing.is_some();
    if !replace {
        for n in 2.. {
            if taken(&name).is_none() {
                break;
            }
            name = format!("{stem} ({n})");
        }
    }
    let target = existing.unwrap_or_else(|| file_for(dir, &name));
    // Moved into place whole, as `write` does.
    let tmp = dir.join(format!(".{name}.{EXT}.tmp"));
    fs::create_dir_all(dir)
        .and_then(|()| fs::write(&tmp, out))
        .and_then(|()| fs::rename(&tmp, &target))
        .map_err(|e| e.to_string())?;
    let tracks = items.len();
    let missing =
        items.into_iter().map(|i| i.path).filter(|p| !p.exists() && !crate::online::is_online(p)).collect();
    Ok(Imported { name, tracks, missing, web, replaced })
}

/// `tuinamp export`: copy the playlist called `name` into the folder `to`,
/// without writing over a file there. Returns the copy's path.
pub fn export(name: &str, dir: &Path, to: &Path) -> Result<PathBuf, String> {
    let lists = list(dir);
    // The file's name works too.
    let found = lists
        .iter()
        .find(|l| l.name == name)
        .or_else(|| lists.iter().find(|l| l.path.file_name().is_some_and(|f| f == name)))
        .ok_or_else(|| t!("No playlist named {name}", name = name))?;
    let ext = found.path.extension().unwrap_or_default().to_string_lossy().into_owned();
    let mut copy = to.join(format!("{}.{ext}", found.name));
    for n in 2.. {
        if !copy.exists() {
            break;
        }
        copy = to.join(format!("{} ({n}).{ext}", found.name));
    }
    fs::copy(&found.path, &copy).map_err(|e| e.to_string())?;
    Ok(copy)
}

/// A playlist's line as an absolute path: a `file://` address decoded, a
/// relative path taken from `base`, without `.` and `..` (the library
/// knows each file by one path).
fn resolve(line: &str, base: &Path) -> PathBuf {
    let mut text = match line.strip_prefix("file://") {
        Some(address) => percent_decode(address),
        None => line.to_string(),
    };
    // Written on Windows: folders split with "\".
    if cfg!(unix) && text.contains('\\') && !base.join(&text).exists() {
        text = text.replace('\\', "/");
    }
    let mut out = PathBuf::new();
    for part in base.join(text).components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// "%20" and the like, back to the bytes they stand for.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match code {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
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

    #[test]
    fn imports_from_another_folder() {
        let root = std::env::temp_dir().join(format!("tuinamp-import-{}", std::process::id()));
        let (music, dir) = (root.join("music"), root.join("playlists"));
        fs::create_dir_all(music.join("lists")).unwrap();
        fs::write(music.join("Canción.mp3"), "").unwrap();
        fs::write(music.join("a b.mp3"), "").unwrap();
        let file = music.join("lists/mine.m3u");
        // Latin-1, a relative path with "..", a file:// address, one that
        // isn't there and a web one.
        let mut text = b"#EXTM3U\r\n../Canci\xf3n.mp3\r\n".to_vec();
        let address = music.join("a%20b.mp3");
        text.extend(format!("file://{}\r\ngone.mp3\r\nhttp://x/y.mp3\r\n", address.display()).bytes());
        fs::write(&file, text).unwrap();

        let done = import(&file, &dir, false).unwrap();
        assert_eq!((done.name.as_str(), done.tracks, done.web), ("mine", 3, 1));
        assert_eq!(done.missing, [music.join("lists/gone.mp3")]);
        let paths: Vec<PathBuf> = read(&file_for(&dir, "mine")).unwrap().into_iter().map(|i| i.path).collect();
        assert_eq!(paths, [music.join("Canción.mp3"), music.join("a b.mp3"), music.join("lists/gone.mp3")]);
        // Again: the first one stays.
        assert_eq!(import(&file, &dir, false).unwrap().name, "mine (2)");
        assert!(import(&music.join("a b.mp3"), &dir, false).is_err());
        // --replace writes over it.
        fs::write(&file, "../a b.mp3\n").unwrap();
        let again = import(&file, &dir, true).unwrap();
        assert_eq!((again.name.as_str(), again.tracks, again.replaced), ("mine", 1, true));
        assert_eq!(read(&file_for(&dir, "mine")).unwrap().len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_without_writing_over() {
        let root = std::env::temp_dir().join(format!("tuinamp-export-{}", std::process::id()));
        let (dir, to) = (root.join("playlists"), root.join("out"));
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(dir.join("My mix.m3u8"), "#EXTM3U\n/a.mp3\n").unwrap();
        assert_eq!(export("My mix", &dir, &to).unwrap(), to.join("My mix.m3u8"));
        assert_eq!(export("My mix.m3u8", &dir, &to).unwrap(), to.join("My mix (2).m3u8"));
        assert!(export("other", &dir, &to).is_err());
        fs::remove_dir_all(root).unwrap();
    }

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
