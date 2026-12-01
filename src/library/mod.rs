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
    /// then Artist, then "Unknown Artist".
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
        let mut items: Vec<Item> = tracks.into_iter().map(|t| Item::with(t, &mut shared)).collect();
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
        Self::with(track, &mut Shared::default())
    }

    fn with(track: Track, shared: &mut Shared) -> Self {
        let (artist, artist_key) = shared.get(track.artist.clone().unwrap_or_else(|| UNKNOWN_ARTIST.into()));
        let (album_artist, album_artist_key) = match (&track.album_artist, track.compilation) {
            (Some(a), _) => shared.get(a.clone()),
            (None, true) => shared.get(VARIOUS_ARTISTS.into()),
            (None, false) => (artist.clone(), artist_key.clone()),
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
