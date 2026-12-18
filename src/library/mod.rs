//! The music library.
//!
//! - `model`:  the `Track` struct.
//! - `scan`:   find files on disk and read their tags (background thread).
//! - `db`:     save/load tracks to SQLite so startup is instant.
//! - `browse`: the 3-pane Album Artist / Album / Tracks view and search.
//! - `query`:  parse a search like `aa:daft al:"random access"`.
//!
//! The whole library lives in memory as a `Vec`. Even 50,000 tracks are only
//! a few dozen MB, and looping over all of them takes about a millisecond,
//! so filtering on every keystroke is fast enough without a search index.

pub mod browse;
pub mod db;
pub mod model;
pub mod query;
pub mod scan;
pub mod tag_pattern;

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use model::Track;

pub const UNKNOWN_ARTIST: &str = "Unknown Artist";
pub const UNKNOWN_ALBUM: &str = "Unknown Album";
pub const VARIOUS_ARTISTS: &str = "Various Artists";

/// A track plus values computed once at load time, so browsing and
/// searching don't redo string work on every keypress.
///
/// The artist and album texts are shared (`Arc<str>`) between the tracks
/// that have the same one, so an album's twelve tracks hold one copy of
/// its name, not twelve.
pub struct Item {
    pub track: Track,
    /// Album Artist, falling back to "Various Artists" (compilations),
    /// then the album's main artist (see `untagged_album_artists`), then
    /// Artist, then "Unknown Artist".
    pub album_artist: Arc<str>,
    /// Track Artist, falling back to "Unknown Artist".
    pub artist: Arc<str>,
    pub album: Arc<str>,
    pub title: String,
    /// Lowercase, accent-free versions for sorting ("Ólafur" next to "Olafur")
    /// and for searching (`a:`, `aa:`, `al:`, `t:`, or any of them).
    /// "Sigur Rós" is stored as "sigur ros", so typing either matches.
    album_artist_key: Arc<str>,
    album_key: Arc<str>,
    artist_key: Arc<str>,
    title_key: String,
}

/// One shared copy of each artist and album text (and of its key) while
/// the library is built.
#[derive(Default)]
struct Shared {
    texts: HashMap<String, (Arc<str>, Arc<str>)>,
}

impl Shared {
    /// The shared text and its sort/search key.
    fn get(&mut self, s: String) -> (Arc<str>, Arc<str>) {
        if let Some(pair) = self.texts.get(&s) {
            return pair.clone();
        }
        let key: Arc<str> = normalize(&s).into();
        let pair = (Arc::<str>::from(s.as_str()), key);
        self.texts.insert(s, pair.clone());
        pair
    }
}

pub struct Library {
    /// Sorted in "play order": album artist → year → album → disc → track.
    pub items: Vec<Item>,
}

impl Library {
    pub fn new(tracks: Vec<Track>) -> Self {
        let mut shared = Shared::default();
        let by_album = untagged_album_artists(&tracks);
        let mut items: Vec<Item> = tracks
            .into_iter()
            .map(|t| {
                let main = untagged_album(&t).and_then(|k| by_album.get(&k)).cloned();
                Item::with(t, main, &mut shared)
            })
            .collect();
        items.sort_by(|a, b| {
            (
                &a.album_artist_key,
                a.track.year,
                &a.album_key,
                a.track.disc,
                a.track.track_no,
            )
                .cmp(&(
                    &b.album_artist_key,
                    b.track.year,
                    &b.album_key,
                    b.track.disc,
                    b.track.track_no,
                ))
                .then_with(|| a.track.path.cmp(&b.track.path))
        });
        Self { items }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }
}

impl Item {
    #[cfg(test)]
    fn new(track: Track) -> Self {
        Self::with(track, None, &mut Shared::default())
    }

    /// `main`: the artist of its album, when the tags don't say.
    fn with(track: Track, main: Option<String>, shared: &mut Shared) -> Self {
        let (artist, artist_key) = shared.get(track.artist.clone().unwrap_or_else(|| UNKNOWN_ARTIST.into()));
        let (album_artist, album_artist_key) = match (&track.album_artist, track.compilation) {
            (Some(a), _) => shared.get(a.clone()),
            (None, true) => shared.get(VARIOUS_ARTISTS.into()),
            (None, false) => match main {
                Some(a) => shared.get(a),
                None => (artist.clone(), artist_key.clone()),
            },
        };
        let (album, album_key) = shared.get(track.album.clone().unwrap_or_else(|| UNKNOWN_ALBUM.into()));
        let title = track.display_title();
        Self {
            title_key: normalize(&title),
            album_artist_key,
            album_key,
            artist_key,
            track,
            album_artist,
            artist,
            album,
            title,
        }
    }
}

/// A folder and an album title in it.
type FolderAlbum = (PathBuf, String);

/// The track's folder and album, if its tags leave the album artist open:
/// none given, and not marked as a compilation.
fn untagged_album(t: &Track) -> Option<FolderAlbum> {
    if t.album_artist.is_some() || t.compilation {
        return None;
    }
    Some((t.path.parent()?.to_path_buf(), t.album.clone()?))
}

/// Who each album with no album artist goes under, when its tracks have
/// different artists (soundtracks, mostly): the artist of more than half
/// of them, else "Various Artists". Without this, such an album splits
/// into one per artist. Only tracks in the same folder count as an album,
/// so two "Greatest Hits" stay apart. Tracks with no artist don't count.
fn untagged_album_artists(tracks: &[Track]) -> HashMap<FolderAlbum, String> {
    let mut counts: HashMap<FolderAlbum, HashMap<&str, usize>> = HashMap::new();
    for t in tracks {
        if let (Some(key), Some(artist)) = (untagged_album(t), &t.artist) {
            *counts.entry(key).or_default().entry(artist).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|(key, artists)| {
            let total: usize = artists.values().sum();
            let main = artists.into_iter().find(|&(_, n)| n * 2 > total).map_or(VARIOUS_ARTISTS, |(a, _)| a);
            (key, main.to_string())
        })
        .collect()
}

/// "Sigur Rós" → "sigur ros". `deunicode` turns accented and non-Latin
/// characters into their closest ASCII.
pub fn normalize(s: &str) -> String {
    deunicode::deunicode(s).to_lowercase()
}

/// Where the database lives: `~/.local/share/tuinamp/library.db` on Linux.
pub fn default_db_path() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("tuinamp")
        .join("library.db")
}

/// The folder to scan when none is given: the XDG music dir (usually ~/Music).
pub fn default_music_dir() -> PathBuf {
    dirs::audio_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(path: &str, artist: Option<&str>, album: Option<&str>) -> Track {
        Track {
            path: path.into(),
            mtime: 0,
            size: 0,
            title: None,
            artist: artist.map(Into::into),
            album_artist: None,
            album: album.map(Into::into),
            genre: None,
            year: None,
            disc: None,
            track_no: None,
            compilation: false,
            duration_ms: 0,
            bitrate: None,
            sample_rate: None,
            date_added: 0,
            play_count: 0,
            last_played: None,
        }
    }

    /// The album artist each track ends up under, by path.
    fn album_artists(tracks: Vec<Track>) -> Vec<String> {
        let mut items = Library::new(tracks).items;
        items.sort_by(|a, b| a.track.path.cmp(&b.track.path));
        items.iter().map(|i| i.album_artist.to_string()).collect()
    }

    #[test]
    fn mixed_artists_are_one_album() {
        let got = album_artists(vec![
            track("/r4/1", Some("Kohta"), Some("R4")),
            track("/r4/2", Some("Sanodg"), Some("R4")),
            track("/r4/3", Some("Kohta"), Some("R4")),
            track("/r4/4", Some("ESTi"), Some("R4")),
        ]);
        assert_eq!(got, [VARIOUS_ARTISTS; 4]);
    }

    #[test]
    fn a_guest_stays_in_the_main_artists_album() {
        let got = album_artists(vec![
            track("/a/1", Some("Main"), Some("X")),
            track("/a/2", Some("Guest"), Some("X")),
            track("/a/3", Some("Main"), Some("X")),
            track("/a/4", None, Some("X")),
        ]);
        assert_eq!(got, ["Main"; 4]);
    }

    #[test]
    fn same_title_in_other_folders_and_no_album_stay_apart() {
        let got = album_artists(vec![
            track("/x/1", Some("Band X"), Some("Greatest Hits")),
            track("/y/1", Some("Band Y"), Some("Greatest Hits")),
            track("/z/1", Some("One"), None),
            track("/z/2", Some("Two"), None),
            track("/z/3", None, None),
        ]);
        assert_eq!(got, ["Band X", "Band Y", "One", "Two", UNKNOWN_ARTIST]);
    }

    #[test]
    fn tags_win() {
        let mut tagged = track("/a/1", Some("One"), Some("X"));
        tagged.album_artist = Some("Label".into());
        let mut comp = track("/a/2", Some("Two"), Some("X"));
        comp.compilation = true;
        let got = album_artists(vec![tagged, comp, track("/a/3", Some("Three"), Some("X"))]);
        assert_eq!(got, ["Label", VARIOUS_ARTISTS, "Three"]);
    }
}
