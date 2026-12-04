//! What only SoundCloud has: its links.
//!
//! A SoundCloud link names a song by its page (`soundcloud.com/<artist>/
//! <song>`), not by the number that's its id, so a pasted link is looked
//! up (yt-dlp gives the id) before the song can be fetched. The id is
//! what the cache knows it by (`<id>.m4a`), and yt-dlp fetches it as
//! `api.soundcloud.com/tracks/<id>`.
//!
//! Songs of SoundCloud Go+ (most of the big labels') are only a 30-second
//! preview without a subscription: yt-dlp has no other format for them.
//! Searches leave them out (see `Source::playable`), and fetching one
//! fails with `PREVIEW_ONLY`.

use super::{SongLink, Source, TrackId};

/// The address yt-dlp fetches a song from.
pub(super) fn url(id: &str) -> String {
    format!("https://api.soundcloud.com/tracks/{id}")
}

/// The ids SoundCloud gives its songs: a number.
pub(super) fn valid_id(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

/// The first path parts of soundcloud.com that aren't an artist.
const NOT_ARTISTS: [&str; 10] =
    ["discover", "search", "stream", "you", "charts", "stations", "upload", "settings", "pages", "messages"];

/// The second ones that aren't a song: an artist's other pages.
const NOT_SONGS: [&str; 12] = [
    "sets", "albums", "tracks", "likes", "reposts", "popular-tracks", "following", "followers", "comments",
    "spotlight", "recommended", "playlists",
];

/// A word of a soundcloud.com path: letters, digits, `-` and `_`.
fn valid_part(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The song a SoundCloud link points to: a song's page
/// (soundcloud.com/<artist>/<song>, m.soundcloud.com too), a share link
/// (on.soundcloud.com/<code>, which redirects to one), or the song's
/// address by its id (api.soundcloud.com/tracks/<id>). Without what
/// follows `?` (share and tracking tags). `None` for anything else: an
/// artist, a playlist, a private song's secret link.
pub(super) fn song_link(text: &str) -> Option<SongLink> {
    let text = text.trim();
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
    let (host, path) = rest.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let path = path.split(['?', '#']).next().unwrap_or("");
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let page = |url: String| Some(SongLink { source: Source::Soundcloud, url, track: None });
    match (host.trim_start_matches("www.").trim_start_matches("m."), parts.as_slice()) {
        ("soundcloud.com", [artist, song])
            if valid_part(artist)
                && valid_part(song)
                && !NOT_ARTISTS.contains(artist)
                && !NOT_SONGS.contains(song) =>
        {
            page(format!("https://soundcloud.com/{artist}/{song}"))
        }
        ("on.soundcloud.com", [code]) if valid_part(code) => page(format!("https://on.soundcloud.com/{code}")),
        ("api.soundcloud.com" | "api-v2.soundcloud.com", ["tracks", id]) if valid_id(id) => {
            let track = TrackId::new(Source::Soundcloud, *id);
            Some(SongLink { source: Source::Soundcloud, url: url(id), track: Some(track) })
        }
        _ => None,
    }
}

/// What yt-dlp says when a song has no format but the preview (see the
/// module docs).
pub(super) fn preview_only(error: &str) -> bool {
    error.contains("Requested format is not available")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(text: &str) -> Option<String> {
        song_link(text).filter(|l| l.track.is_none()).map(|l| l.url)
    }

    #[test]
    fn finds_songs_in_links() {
        let song = Some("https://soundcloud.com/hephestosmusic/super-mario-world-game-over".to_string());
        for l in [
            "https://soundcloud.com/hephestosmusic/super-mario-world-game-over",
            "  soundcloud.com/hephestosmusic/super-mario-world-game-over/\n",
            "https://m.soundcloud.com/hephestosmusic/super-mario-world-game-over?si=abc&utm_source=clipboard",
            "http://www.soundcloud.com/hephestosmusic/super-mario-world-game-over#t=1:00",
        ] {
            assert_eq!(page(l), song, "{l}");
        }
        assert_eq!(page("https://on.soundcloud.com/AbC123xyz"), Some("https://on.soundcloud.com/AbC123xyz".into()));
        let by_id = song_link("https://api.soundcloud.com/tracks/482248920").unwrap();
        assert_eq!(by_id.track, Some(TrackId::new(Source::Soundcloud, "482248920")));
        assert_eq!(by_id.url, "https://api.soundcloud.com/tracks/482248920");
        for l in [
            "https://soundcloud.com/hephestosmusic",
            "https://soundcloud.com/hephestosmusic/sets/lofi",
            "https://soundcloud.com/hephestosmusic/likes",
            "https://soundcloud.com/hephestosmusic/song/s-SeCrEt",
            "https://soundcloud.com/discover/sets",
            "https://soundcloud.com/search/sounds?q=lofi",
            "https://soundcloud.com/a/b c",
            "https://api.soundcloud.com/tracks/12ab",
            "https://example.com/hephestosmusic/song",
            "lofi hip hop",
        ] {
            assert!(song_link(l).is_none(), "{l}");
        }
    }

    #[test]
    fn checks_ids() {
        assert!(valid_id("482248920"));
        assert!(!valid_id(""));
        assert!(!valid_id("48224892a"));
        assert!(!valid_id("123456789012345678901"));
    }
}
