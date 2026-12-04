//! Where an online song comes from, and how a song is told apart from
//! any other: its source and that source's id for it (`TrackId`).
//!
//! What differs between sources is here: what yt-dlp is asked to search
//! and download, which ids are valid, and the folder the songs are cached
//! in. Everything else (the downloads, the cache, the threads) is the same
//! for every source.

use std::path::{Path, PathBuf};

/// A site yt-dlp fetches songs from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Youtube,
}

impl Source {
    pub const ALL: [Source; 1] = [Source::Youtube];

    /// The cache's subfolder for this source's songs (see `cache_dir`).
    fn folder(self) -> &'static str {
        match self {
            Source::Youtube => "youtube",
        }
    }

    /// Where this source's songs are kept.
    pub fn cache_dir(self) -> PathBuf {
        super::cache_root().join(self.folder())
    }

    /// The format yt-dlp downloads: one that Symphonia decodes, and that
    /// has its index before the audio, so it plays while it downloads.
    pub(super) fn format(self) -> &'static str {
        match self {
            // Audio-only AAC in MP4 (format 140). Opus/WebM would be
            // smaller, but our decoder doesn't do Opus.
            Source::Youtube => "bestaudio[ext=m4a]/140",
        }
    }

    /// What yt-dlp is given to search for `query`: the first `n` songs.
    pub(super) fn search(self, n: usize, query: &str) -> String {
        match self {
            Source::Youtube => format!("ytsearch{n}:{query}"),
        }
    }

    /// An id this source could have given. Checked before an id goes into
    /// a file name or a command line.
    pub(super) fn valid_id(self, id: &str) -> bool {
        match self {
            // 11 of A-Z a-z 0-9 - _.
            Source::Youtube => id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        }
    }
}

/// One song of one source.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TrackId {
    pub source: Source,
    pub id: String,
}

impl TrackId {
    pub fn new(source: Source, id: impl Into<String>) -> Self {
        Self { source, id: id.into() }
    }

    /// An id its source could have given (see `Source::valid_id`).
    pub(super) fn is_valid(&self) -> bool {
        self.source.valid_id(&self.id)
    }

    /// The file its audio is (or will be) saved as.
    pub fn path(&self) -> PathBuf {
        self.source.cache_dir().join(format!("{}.m4a", self.id))
    }

    /// Its address, for sharing it (and for yt-dlp to fetch it).
    pub fn link(&self) -> String {
        match self.source {
            Source::Youtube => super::youtube::link(&self.id),
        }
    }
}

/// The song `path` is, if it's in one of the sources' caches (see the
/// module docs of `online`).
pub fn track_of(path: &Path) -> Option<TrackId> {
    if path.extension()? != "m4a" {
        return None;
    }
    let dir = path.parent()?;
    let source = Source::ALL.into_iter().find(|s| dir == s.cache_dir())?;
    Some(TrackId::new(source, path.file_stem()?.to_str()?))
}

/// A song fetched from one of the sources, rather than a file of your own.
pub fn is_online(path: &Path) -> bool {
    track_of(path).is_some()
}

/// The song a link points to: one of YouTube's (see
/// `youtube::id_from_link`). `None` if `text` isn't a link to a song.
pub fn track_from_link(text: &str) -> Option<TrackId> {
    super::youtube::id_from_link(text).map(|id| TrackId::new(Source::Youtube, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_round_trip() {
        let t = TrackId::new(Source::Youtube, "FGBhQbmPwH8");
        assert_eq!(track_of(&t.path()), Some(t.clone()));
        assert!(t.path().starts_with(super::super::cache_root().join("youtube")));
        assert!(!is_online(Path::new("/music/FGBhQbmPwH8.m4a")));
        assert!(!is_online(&t.path().with_extension("info")));
    }

    #[test]
    fn checks_ids() {
        assert!(Source::Youtube.valid_id("FGBhQbmPwH8"));
        assert!(!Source::Youtube.valid_id("short"));
        assert!(!Source::Youtube.valid_id("../../etc/x"));
        assert!(!TrackId::new(Source::Youtube, "FGBhQbmPw/8").is_valid());
    }

    #[test]
    fn finds_songs_in_links() {
        assert_eq!(
            track_from_link("https://youtu.be/FGBhQbmPwH8"),
            Some(TrackId::new(Source::Youtube, "FGBhQbmPwH8"))
        );
        assert_eq!(track_from_link("daft punk"), None);
    }
}
