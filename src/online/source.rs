//! Where an online song comes from, and how a song is told apart from
//! any other: its source and that source's id for it (`TrackId`).
//!
//! What differs between sources is here: what yt-dlp is asked to search
//! and download, which ids are valid, the folder the songs are cached in,
//! and how a link is read. Everything else (the downloads, the cache, the
//! threads) is the same for every source.

use std::path::{Path, PathBuf};

/// A site yt-dlp fetches songs from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Youtube,
    Soundcloud,
}

impl Source {
    pub const ALL: [Source; 2] = [Source::Youtube, Source::Soundcloud];

    /// The site's name, as it writes it (not translated).
    pub fn name(self) -> &'static str {
        match self {
            Source::Youtube => "YouTube",
            Source::Soundcloud => "SoundCloud",
        }
    }

    /// The cache's subfolder for this source's songs (see `cache_dir`).
    fn folder(self) -> &'static str {
        match self {
            Source::Youtube => "youtube",
            Source::Soundcloud => "soundcloud",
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
            // AAC-LC in fragmented MP4, over HLS: SoundCloud has nothing
            // else now (no more MP3 or Opus). Named exactly, so a Go+
            // song, whose only formats are `…_preview` ones, fails rather
            // than play 30 seconds (see `soundcloud`).
            Source::Soundcloud => "hls_aac_160k/hls_aac_96k",
        }
    }

    /// What else yt-dlp needs to fetch a song to its stdout.
    pub(super) fn fetch_args(self) -> &'static [&'static str] {
        match self {
            Source::Youtube => &[],
            // yt-dlp's own HLS downloader joins the pieces as they come,
            // so it needs no ffmpeg. Its output starts with the index
            // (`moov`), so it plays while it downloads, like YouTube's.
            Source::Soundcloud => &["--downloader", "native"],
        }
    }

    /// What yt-dlp is given to search for `query`: the first `n` songs.
    pub(super) fn search(self, n: usize, query: &str) -> String {
        match self {
            Source::Youtube => format!("ytsearch{n}:{query}"),
            Source::Soundcloud => format!("scsearch{n}:{query}"),
        }
    }

    /// A search result `secs` long that can be played. YouTube's live
    /// streams have no length (and are left out before this);
    /// SoundCloud's Go+ songs are exactly 30 s: all there is is the
    /// preview (see `soundcloud`).
    pub(super) fn playable(self, secs: f64) -> bool {
        match self {
            Source::Youtube => secs > 0.0,
            Source::Soundcloud => secs > 0.0 && secs != 30.0,
        }
    }

    /// An id this source could have given. Checked before an id goes into
    /// a file name or a command line.
    pub(super) fn valid_id(self, id: &str) -> bool {
        match self {
            // 11 of A-Z a-z 0-9 - _.
            Source::Youtube => id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            Source::Soundcloud => super::soundcloud::valid_id(id),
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

    /// The address yt-dlp fetches it from. YouTube's is the one to share
    /// too; SoundCloud's isn't a page (see `link_of` for that).
    pub(super) fn url(&self) -> String {
        match self.source {
            Source::Youtube => super::youtube::link(&self.id),
            Source::Soundcloud => super::soundcloud::url(&self.id),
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

/// A link to a song, pasted or typed.
#[derive(Clone, Debug, PartialEq)]
pub struct SongLink {
    pub source: Source,
    /// The address, tidied up: what's looked up, and shown meanwhile.
    pub url: String,
    /// The song, if the link says which: YouTube's do; SoundCloud's name
    /// its page, so it's known once that's looked up.
    pub track: Option<TrackId>,
}

/// The song a link points to (see `youtube::id_from_link` and
/// `soundcloud::song_link`). `None` if `text` isn't a link to a song.
pub fn song_link(text: &str) -> Option<SongLink> {
    if let Some(id) = super::youtube::id_from_link(text) {
        let track = TrackId::new(Source::Youtube, id);
        return Some(SongLink { source: Source::Youtube, url: track.url(), track: Some(track) });
    }
    super::soundcloud::song_link(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_round_trip() {
        let t = TrackId::new(Source::Youtube, "FGBhQbmPwH8");
        assert_eq!(track_of(&t.path()), Some(t.clone()));
        assert!(t.path().starts_with(super::super::cache_root().join("youtube")));
        let s = TrackId::new(Source::Soundcloud, "482248920");
        assert_eq!(track_of(&s.path()), Some(s.clone()));
        assert!(s.path().starts_with(super::super::cache_root().join("soundcloud")));
        assert!(!is_online(Path::new("/music/FGBhQbmPwH8.m4a")));
        assert!(!is_online(&t.path().with_extension("info")));
    }

    #[test]
    fn checks_ids() {
        assert!(Source::Youtube.valid_id("FGBhQbmPwH8"));
        assert!(!Source::Youtube.valid_id("short"));
        assert!(!Source::Youtube.valid_id("../../etc/x"));
        assert!(!TrackId::new(Source::Youtube, "FGBhQbmPw/8").is_valid());
        assert!(Source::Soundcloud.valid_id("482248920"));
        assert!(!Source::Soundcloud.valid_id("FGBhQbmPwH8"));
    }

    #[test]
    fn leaves_out_previews() {
        assert!(Source::Soundcloud.playable(238.544));
        assert!(!Source::Soundcloud.playable(30.0));
        assert!(Source::Youtube.playable(30.0));
        assert!(!Source::Youtube.playable(0.0));
    }

    #[test]
    fn finds_songs_in_links() {
        let yt = song_link("https://youtu.be/FGBhQbmPwH8").unwrap();
        assert_eq!(yt.track, Some(TrackId::new(Source::Youtube, "FGBhQbmPwH8")));
        assert_eq!(yt.url, "https://www.youtube.com/watch?v=FGBhQbmPwH8");
        let sc = song_link("https://soundcloud.com/lofi_girl/4-am-studysession").unwrap();
        assert_eq!((sc.source, sc.track), (Source::Soundcloud, None));
        assert_eq!(song_link("daft punk"), None);
    }
}
