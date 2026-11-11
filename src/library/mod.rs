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

use std::path::PathBuf;

use model::Track;

pub const UNKNOWN_ARTIST: &str = "Unknown Artist";
pub const UNKNOWN_ALBUM: &str = "Unknown Album";
pub const VARIOUS_ARTISTS: &str = "Various Artists";

/// A track plus values computed once at load time, so browsing and
/// searching don't redo string work on every keypress.
pub struct Item {
    pub track: Track,
    /// Album Artist, falling back to "Various Artists" (compilations),
    /// then Artist, then "Unknown Artist".
    pub album_artist: String,
    /// Track Artist, falling back to "Unknown Artist".
    pub artist: String,
    pub album: String,
    pub title: String,
    /// Lowercase, accent-free "title artist album artist album" for search.
    /// "Sigur Rós" is stored as "sigur ros", so typing either matches.
    pub haystack: String,
    /// Lowercase, accent-free versions for sorting ("Ólafur" next to "Olafur")
    /// and for searching one field (`a:`, `aa:`, `al:`, `t:`).
    album_artist_key: String,
    album_key: String,
    artist_key: String,
    title_key: String,
}

pub struct Library {
    /// Sorted in "play order": album artist → year → album → disc → track.
    pub items: Vec<Item>,
}

impl Library {
    pub fn new(tracks: Vec<Track>) -> Self {
        let mut items: Vec<Item> = tracks.into_iter().map(Item::new).collect();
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
    fn new(track: Track) -> Self {
        let artist = track
            .artist
            .clone()
            .unwrap_or_else(|| UNKNOWN_ARTIST.into());
        let album_artist = match (&track.album_artist, track.compilation) {
            (Some(a), _) => a.clone(),
            (None, true) => VARIOUS_ARTISTS.into(),
            (None, false) => artist.clone(),
        };
        let album = track.album.clone().unwrap_or_else(|| UNKNOWN_ALBUM.into());
        let title = track.display_title();
        let haystack = normalize(&format!("{title} {artist} {album_artist} {album}"));
        Self {
            album_artist_key: normalize(&album_artist),
            album_key: normalize(&album),
            artist_key: normalize(&artist),
            title_key: normalize(&title),
            track,
            album_artist,
            artist,
            album,
            title,
            haystack,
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
