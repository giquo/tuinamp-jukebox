//! The `Track` struct: one audio file and everything we know about it.

use std::path::PathBuf;

/// One audio file in the library.
///
/// Tag fields are `Option` because real-world files are messy: any of them
/// can be missing. The UI decides what to show instead ("Unknown Artist"...).
#[derive(Debug, Clone)]
pub struct Track {
    /// Where the file lives. This is the unique key in the database.
    pub path: PathBuf,
    /// Last-modified time (seconds since 1970) and size in bytes.
    /// If both match what's on disk, the file hasn't changed and we can
    /// skip re-reading its tags on a rescan.
    pub mtime: i64,
    pub size: i64,

    pub title: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u16>,
    pub disc: Option<u32>,
    pub track_no: Option<u32>,
    /// The "part of a compilation" flag (iTunes/foobar/Picard set it).
    pub compilation: bool,

    pub duration_ms: u32,
    /// Bitrate in kbps and sample rate in Hz.
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,

    /// When the file first entered the library (seconds since 1970).
    pub date_added: i64,

    /// How many times it was played, and when last (seconds since 1970).
    /// These belong to *us*, not the file: the scanner never writes them,
    /// so re-tagging a file in Picard keeps its play count.
    pub play_count: u32,
    #[allow(dead_code)] // not shown anywhere yet
    pub last_played: Option<i64>,
}

impl Track {
    /// Title to display: the tag, or the file name without extension.
    pub fn display_title(&self) -> String {
        match &self.title {
            Some(t) => t.clone(),
            None => self
                .path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }
}
