//! The Musicmatch-style 3-pane browser: Artist → Album → Tracks.
//!
//! The panes are derived from the library: pick an artist and the album pane
//! shows only that artist's albums, and so on. Each pane has an "All" entry
//! at index 0. We rebuild the lists only when the selection or the search
//! changes, never on every frame.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use std::cmp::Ordering;

use super::{Item, Library, query};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ArtistMode {
    AlbumArtist,
    Artist,
}

/// What the library shows (the sidebar's Library and the entries under
/// it): all the music, album by album (`Music`), the
/// Artist → Album → Tracks browser (Artist or Album Artist, see
/// `ArtistMode`), Album → Tracks, or a single list of tracks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LibView {
    Music,
    Browse,
    Album,
    RecentlyAdded,
    RecentlyPlayed,
    NeverPlayed,
}

impl LibView {
    /// Just a list of tracks: no artist or album pane.
    pub fn is_list(self) -> bool {
        matches!(self, LibView::RecentlyAdded | LibView::RecentlyPlayed | LibView::NeverPlayed)
    }
}

/// One entry in the album pane.
pub struct AlbumEntry {
    pub name: Arc<str>,
    /// The album artist it belongs to. Two different albums both called
    /// "Greatest Hits" stay separate.
    pub album_artist: Arc<str>,
    pub year: Option<u16>,
    pub tracks: usize,
    /// Its first track, in `Library::items`.
    pub first: usize,
}

/// How the album pane is ordered.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AlbumSort {
    /// A to Z by album title.
    Title,
    /// Oldest first, like a discography; title breaks ties.
    Year,
}

/// How the Track pane is ordered: play order (album by album, disc and
/// track number), or by one of the table's columns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrackSort {
    Order,
    Title,
    Artist,
    Album,
    Year,
    Genre,
    Plays,
    Bitrate,
    SampleRate,
    Time,
}

impl TrackSort {
    /// Its name in state.toml.
    pub fn name(self) -> &'static str {
        match self {
            TrackSort::Order => "order",
            TrackSort::Title => "title",
            TrackSort::Artist => "artist",
            TrackSort::Album => "album",
            TrackSort::Year => "year",
            TrackSort::Genre => "genre",
            TrackSort::Plays => "plays",
            TrackSort::Bitrate => "bitrate",
            TrackSort::SampleRate => "sample_rate",
            TrackSort::Time => "time",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let mut sort = TrackSort::Order;
        loop {
            if sort.name() == s {
                return Some(sort);
            }
            sort = sort.next();
            if sort == TrackSort::Order {
                return None;
            }
        }
    }

    /// `o` goes through them in the table's column order.
    fn next(self) -> Self {
        use TrackSort::*;
        match self {
            Order => Title,
            Title => Artist,
            Artist => Album,
            Album => Year,
            Year => Genre,
            Genre => Plays,
            Plays => Bitrate,
            Bitrate => SampleRate,
            SampleRate => Time,
            Time => Order,
        }
    }

    /// Which way it sorts at first: the most played first, the rest A to Z
    /// or smallest first.
    fn desc(self) -> bool {
        self == TrackSort::Plays
    }

    /// What a track sorts by. Tracks with no value (no year, no genre…)
    /// are `None` and go last either way; see `sort_tracks`.
    fn key(self, it: &Item) -> Key<'_> {
        let tr = &it.track;
        match self {
            TrackSort::Order => Key::Num(Some(0)),
            TrackSort::Title => Key::Text(Some(&it.title_key)),
            TrackSort::Artist => Key::Text(Some(&it.artist_key)),
            TrackSort::Album => Key::Text(Some(&it.album_key)),
            TrackSort::Genre => Key::Text(tr.genre.as_deref().filter(|g| !g.is_empty())),
            TrackSort::Year => Key::Num(tr.year.map(u64::from)),
            TrackSort::Plays => Key::Num(Some(tr.play_count as u64)),
            TrackSort::Bitrate => Key::Num(tr.bitrate.map(|b| b as u64)),
            TrackSort::SampleRate => Key::Num(tr.sample_rate.map(|r| r as u64)),
            TrackSort::Time => Key::Num(Some(tr.duration_ms as u64)),
        }
    }
}

enum Key<'a> {
    Text(Option<&'a str>),
    Num(Option<u64>),
}

impl Key<'_> {
    fn is_none(&self) -> bool {
        matches!(self, Key::Text(None) | Key::Num(None))
    }

    /// Ignoring case (genres aren't normalized like the other fields).
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Key::Text(Some(a)), Key::Text(Some(b))) => {
                let low = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<Vec<_>>();
                if a.is_ascii() && b.is_ascii() {
                    a.bytes()
                        .map(|c| c.to_ascii_lowercase())
                        .cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
                } else {
                    low(a).cmp(&low(b))
                }
            }
            (Key::Num(a), Key::Num(b)) => a.cmp(b),
            _ => Ordering::Equal,
        }
    }
}

pub struct Browser {
    pub view: LibView,
    /// In `Browse`: an artist was opened (Enter), so the album view of the
    /// selected artist shows instead of the artist list.
    pub artist_open: bool,
    /// In `Album`: an album was opened (Enter), so its tracks show instead
    /// of the covers.
    pub album_open: bool,
    pub mode: ArtistMode,
    pub album_sort: AlbumSort,
    pub track_sort: TrackSort,
    /// The Track pane sorts the other way round.
    pub track_desc: bool,
    /// What the user typed after `/`.
    pub query: String,
    /// Pane contents, without the "All" entry.
    pub artists: Vec<Arc<str>>,
    pub albums: Vec<AlbumEntry>,
    /// Indices into `Library::items`, in play order or as `track_sort` says.
    pub tracks: Vec<usize>,
    /// Goes up each time `tracks` is made or reordered, so what's worked
    /// out from them can be kept until then.
    pub generation: u64,
    /// Selected row per pane. 0 is "All" in the artist and album panes;
    /// in the track pane it's the first track.
    pub sel: [usize; 3],
}

impl Browser {
    pub fn new() -> Self {
        Self {
            view: LibView::Browse,
            artist_open: false,
            album_open: false,
            mode: ArtistMode::AlbumArtist,
            album_sort: AlbumSort::Title,
            track_sort: TrackSort::Order,
            track_desc: false,
            query: String::new(),
            artists: Vec::new(),
            albums: Vec::new(),
            tracks: Vec::new(),
            generation: 0,
            sel: [0; 3],
        }
    }

    pub fn selected_artist(&self) -> Option<&str> {
        self.sel[0]
            .checked_sub(1)
            .and_then(|i| self.artists.get(i))
            .map(|a| &**a)
    }

    pub fn selected_album(&self) -> Option<&AlbumEntry> {
        self.sel[1].checked_sub(1).and_then(|i| self.albums.get(i))
    }

    /// Number of rows in a pane, counting "All".
    pub fn pane_len(&self, pane: usize) -> usize {
        match pane {
            0 => self.artists.len() + 1,
            1 => self.albums.len() + 1,
            _ => self.tracks.len(),
        }
    }

    /// Move the selection in `pane` by `delta` rows (clamped), then refresh
    /// the panes to its right.
    pub fn move_selection(&mut self, lib: &Library, pane: usize, delta: isize) {
        let len = self.pane_len(pane);
        if len == 0 {
            return;
        }
        let new = (self.sel[pane] as isize + delta).clamp(0, len as isize - 1) as usize;
        self.select(lib, pane, new);
    }

    pub fn select(&mut self, lib: &Library, pane: usize, index: usize) {
        // The covers have no "All".
        let index = if pane == 1 && self.view == LibView::Album { index.max(1) } else { index };
        if self.sel[pane] == index {
            return;
        }
        self.sel[pane] = index;
        // A new artist means a new album list: go back to "All".
        for p in pane + 1..3 {
            self.sel[p] = 0;
        }
        // A new artist changes the albums and tracks; a new album, only
        // the tracks.
        match pane {
            0 => self.rebuild(lib),
            1 => self.rebuild_tracks(lib),
            _ => {}
        }
    }

    pub fn toggle_mode(&mut self, lib: &Library) {
        self.mode = match self.mode {
            ArtistMode::AlbumArtist => ArtistMode::Artist,
            ArtistMode::Artist => ArtistMode::AlbumArtist,
        };
        self.sel = [0; 3];
        self.artist_open = false;
        self.album_open = false;
        self.rebuild(lib);
    }

    /// Show another view (and, for `Browse`, by artist or album artist),
    /// from the top.
    pub fn set_view(&mut self, lib: &Library, view: LibView, mode: ArtistMode) {
        if self.view == view && self.mode == mode {
            return;
        }
        self.view = view;
        self.mode = mode;
        self.artist_open = false;
        self.album_open = false;
        self.sel = [0; 3];
        self.rebuild(lib);
    }

    /// Re-sort the album pane, keeping the selected album selected.
    pub fn set_album_sort(&mut self, lib: &Library, sort: AlbumSort) {
        self.album_sort = sort;
        self.reload(lib);
    }

    /// `o`: sort the Track pane by the next column.
    pub fn next_track_sort(&mut self, lib: &Library) {
        let sort = self.track_sort.next();
        self.set_track_sort(lib, sort, sort.desc());
    }

    /// `O`: sort the Track pane the other way round.
    pub fn flip_track_sort(&mut self, lib: &Library) {
        self.set_track_sort(lib, self.track_sort, !self.track_desc);
    }

    /// Re-sort the Track pane, the selected track staying selected.
    fn set_track_sort(&mut self, lib: &Library, sort: TrackSort, desc: bool) {
        let item = self.tracks.get(self.sel[2]).copied();
        self.track_sort = sort;
        self.track_desc = desc;
        self.rebuild_tracks(lib);
        if let Some(i) = item.and_then(|item| self.tracks.iter().position(|&t| t == item)) {
            self.sel[2] = i;
        }
    }

    /// Put the Track pane in the chosen order. The sort is stable and
    /// `tracks` comes in play order, so ties stay in play order.
    ///
    /// With every album shown (no album picked, outside the list views)
    /// the tracks stay grouped by album, the albums in the album pane's
    /// order, and the chosen order applies inside each album: that's what
    /// the album view draws.
    fn sort_tracks(&mut self, lib: &Library) {
        // Every change to `tracks` ends here.
        self.generation += 1;
        let (by, desc) = (self.track_sort, self.track_desc);
        let group: Option<HashMap<(&str, &str), usize>> = (!self.view.is_list() && self.sel[1] == 0).then(|| {
            self.albums
                .iter()
                .enumerate()
                .map(|(n, a)| ((&*a.album_artist, &*a.name), n))
                .collect()
        });
        let group_of = |i: usize| {
            group.as_ref().map(|g| {
                let it = &lib.items[i];
                g.get(&(&*it.album_artist, &*it.album)).copied().unwrap_or(usize::MAX)
            })
        };
        if group.is_none() && by == TrackSort::Order {
            if desc {
                self.tracks.reverse();
            }
            return;
        }
        self.tracks.sort_by(|&a, &b| {
            group_of(a).cmp(&group_of(b)).then_with(|| {
                if by == TrackSort::Order {
                    let o = a.cmp(&b);
                    return if desc { o.reverse() } else { o };
                }
                let (ka, kb) = (by.key(&lib.items[a]), by.key(&lib.items[b]));
                // No value goes last, whichever way it sorts.
                ka.is_none().cmp(&kb.is_none()).then_with(|| {
                    let o = ka.cmp(&kb);
                    if desc { o.reverse() } else { o }
                })
            })
        });
    }

    pub fn set_query(&mut self, lib: &Library, query: String) {
        self.query = query;
        self.sel = [0; 3];
        self.album_open = false;
        self.rebuild(lib);
    }

    /// Drop the search (Esc) but keep whatever is selected in each pane:
    /// the same artist, album and track, now among the whole library.
    pub fn clear_query(&mut self, lib: &Library) {
        if self.query.is_empty() {
            return;
        }
        let item = self.tracks.get(self.sel[2]).copied();
        self.query.clear();
        self.reload(lib);
        if let Some(i) = item.and_then(|item| self.tracks.iter().position(|&t| t == item)) {
            self.sel[2] = i;
        }
    }

    /// Swap in a freshly scanned library, keeping the selected artist and
    /// album if they still exist (so a background rescan doesn't make the
    /// cursor jump).
    pub fn reload(&mut self, lib: &Library) {
        let artist = self.selected_artist().map(str::to_owned);
        let album = self
            .selected_album()
            .map(|a| (a.album_artist.clone(), a.name.clone()));
        let track = self.sel[2];
        self.sel = [0; 3];
        self.rebuild(lib);
        if let Some(name) = artist
            && let Some(i) = self.artists.iter().position(|a| **a == *name)
        {
            self.sel[0] = i + 1;
            self.rebuild(lib);
        }
        if let Some((aa, name)) = album
            && let Some(i) = self.albums.iter().position(|a| a.album_artist == aa && a.name == name)
        {
            self.sel[1] = i + 1;
            self.rebuild(lib);
            self.sel[2] = track.min(self.tracks.len().saturating_sub(1));
        } else {
            // The album opened is gone: back to the covers.
            self.album_open = false;
        }
    }

    /// Select library item `item` in the Tracks pane, picking its artist
    /// and album first if it isn't listed (and dropping the search if that
    /// hides it). Returns whether the search had to go; `None` if the item
    /// can't be shown at all.
    pub fn reveal(&mut self, lib: &Library, item: usize) -> Option<bool> {
        if let Some(i) = self.tracks.iter().position(|&t| t == item) {
            self.sel[2] = i;
            self.artist_open = self.view == LibView::Browse;
            self.album_open = self.view == LibView::Album;
            return Some(false);
        }
        if self.view == LibView::Album {
            return self.reveal_album(lib, item);
        }
        // Not in this list: look for it in the browser instead.
        if self.view != LibView::Browse {
            self.view = LibView::Browse;
        }
        let it = &lib.items[item];
        let artist = match self.mode {
            ArtistMode::AlbumArtist => &it.album_artist,
            ArtistMode::Artist => &it.artist,
        };
        for drop_query in [false, true] {
            if drop_query {
                if self.query.is_empty() {
                    break;
                }
                self.query.clear();
            }
            self.sel = [0; 3];
            self.rebuild(lib);
            if let Some(i) = self.artists.iter().position(|a| **a == **artist) {
                self.sel[0] = i + 1;
                self.rebuild(lib);
            }
            // No album picked: the album view shows them all.
            if let Some(i) = self.tracks.iter().position(|&t| t == item) {
                self.sel[2] = i;
                self.artist_open = true;
                return Some(drop_query);
            }
        }
        None
    }

    /// `reveal` in the Album view: open the item's album.
    fn reveal_album(&mut self, lib: &Library, item: usize) -> Option<bool> {
        let it = &lib.items[item];
        for drop_query in [false, true] {
            if drop_query {
                if self.query.is_empty() {
                    break;
                }
                self.query.clear();
                self.sel = [0; 3];
                self.rebuild(lib);
            }
            if let Some(n) = self.albums.iter().position(|a| a.album_artist == it.album_artist && a.name == it.album) {
                self.select(lib, 1, n + 1);
                if let Some(i) = self.tracks.iter().position(|&t| t == item) {
                    self.sel[2] = i;
                    self.album_open = true;
                    return Some(drop_query);
                }
            }
        }
        None
    }

    /// Recompute all three panes from the library, the query and the
    /// current selection.
    pub fn rebuild(&mut self, lib: &Library) {
        // 1. Tracks matching the search. Every term must match, so
        //    "daft disc" finds Daft Punk's Discovery, and "aa:daft t:one"
        //    finds One More Time. See `query` for the syntax.
        let terms = query::parse(&self.query);
        let matching: Vec<usize> = (0..lib.items.len())
            .filter(|&i| terms.iter().all(|t| t.matches(&lib.items[i])))
            .collect();

        // A list of tracks: no artists, no albums.
        if self.view.is_list() {
            return self.rebuild_list(lib, matching);
        }

        // 2. Artist pane: unique artist names, sorted ignoring case/accents.
        let artist_of = |i: usize| match self.mode {
            ArtistMode::AlbumArtist => &lib.items[i].album_artist,
            ArtistMode::Artist => &lib.items[i].artist,
        };
        // Sorted by the keys the library already holds, normalized once,
        // not on every rebuild.
        let key_of = |i: usize| match self.mode {
            ArtistMode::AlbumArtist => &lib.items[i].album_artist_key,
            ArtistMode::Artist => &lib.items[i].artist_key,
        };
        let mut artists: Vec<(&Arc<str>, &Arc<str>)> = Vec::new();
        let mut seen = HashSet::new();
        for &i in &matching {
            let a = artist_of(i);
            if seen.insert(a) {
                artists.push((key_of(i), a));
            }
        }
        artists.sort();
        self.artists = artists.into_iter().map(|(_, a)| a.clone()).collect();
        self.sel[0] = self.sel[0].min(self.artists.len());
        let artist = self.selected_artist().map(str::to_owned);

        // 3. Album pane: albums of the selected artist (or all of them).
        let by_artist: Vec<usize> = match &artist {
            Some(a) => matching
                .into_iter()
                .filter(|&i| **artist_of(i) == **a)
                .collect(),
            None => matching,
        };
        // Each album with its sort keys (album, album artist), taken from
        // its first track.
        let mut albums: Vec<(AlbumEntry, &str, &str)> = Vec::new();
        let mut index: HashMap<(&str, &str), usize> = HashMap::new();
        for &i in &by_artist {
            let it = &lib.items[i];
            let key = (&*it.album_artist, &*it.album);
            match index.get(&key) {
                Some(&n) => {
                    let a = &mut albums[n].0;
                    a.tracks += 1;
                    a.year = a.year.or(it.track.year);
                }
                None => {
                    index.insert(key, albums.len());
                    let entry = AlbumEntry {
                        name: it.album.clone(),
                        album_artist: it.album_artist.clone(),
                        year: it.track.year,
                        tracks: 1,
                        first: i,
                    };
                    albums.push((entry, &it.album_key, &it.album_artist_key));
                }
            }
        }
        match self.album_sort {
            AlbumSort::Title => albums.sort_by(|a, b| (a.1, a.2).cmp(&(b.1, b.2))),
            // Albums with no year go last.
            AlbumSort::Year => albums.sort_by(|a, b| {
                (a.0.year.is_none(), a.0.year, a.1, a.2).cmp(&(b.0.year.is_none(), b.0.year, b.1, b.2))
            }),
        }
        self.albums = albums.into_iter().map(|(a, _, _)| a).collect();
        self.sel[1] = self.sel[1].min(self.albums.len());
        if self.view == LibView::Album && !self.albums.is_empty() {
            self.sel[1] = self.sel[1].max(1);
        }

        // 4. Track pane: tracks of the selected album, already in play order
        //    because the library itself is sorted that way, then in the
        //    chosen order.
        self.tracks = match self.selected_album() {
            Some(al) => by_artist
                .into_iter()
                .filter(|&i| {
                    lib.items[i].album_artist == al.album_artist && lib.items[i].album == al.name
                })
                .collect(),
            None => by_artist,
        };
        self.sort_tracks(lib);
        self.sel[2] = self.sel[2].min(self.tracks.len().saturating_sub(1));
    }

    /// The Track pane of a list view: the tracks that belong in it, newest
    /// first (Recently Added / Played) or in play order (Never Played),
    /// unless sorted by a column.
    fn rebuild_list(&mut self, lib: &Library, mut matching: Vec<usize>) {
        self.artists.clear();
        self.albums.clear();
        self.sel[0] = 0;
        self.sel[1] = 0;
        let track = |i: usize| &lib.items[i].track;
        match self.view {
            LibView::RecentlyAdded => matching.sort_by_key(|&i| std::cmp::Reverse(track(i).date_added)),
            LibView::RecentlyPlayed => {
                matching.retain(|&i| track(i).last_played.is_some());
                matching.sort_by_key(|&i| std::cmp::Reverse(track(i).last_played));
            }
            LibView::NeverPlayed => matching.retain(|&i| track(i).play_count == 0),
            LibView::Music | LibView::Browse | LibView::Album => {}
        }
        self.tracks = matching;
        self.sort_tracks(lib);
        self.sel[2] = self.sel[2].min(self.tracks.len().saturating_sub(1));
    }

    /// Just the Track pane, for a new album: the artist and album panes
    /// stay as they are. The same tracks `rebuild` would pick.
    fn rebuild_tracks(&mut self, lib: &Library) {
        if self.view.is_list() {
            return self.rebuild(lib);
        }
        let terms = query::parse(&self.query);
        let artist = self.selected_artist();
        let album = self.selected_album();
        let tracks = (0..lib.items.len())
            .filter(|&i| {
                let it = &lib.items[i];
                let artist_ok = artist.is_none_or(|a| match self.mode {
                    ArtistMode::AlbumArtist => *it.album_artist == *a,
                    ArtistMode::Artist => *it.artist == *a,
                });
                artist_ok
                    && album.is_none_or(|al| it.album_artist == al.album_artist && it.album == al.name)
                    && terms.iter().all(|t| t.matches(it))
            })
            .collect();
        self.tracks = tracks;
        self.sort_tracks(lib);
        self.sel[2] = self.sel[2].min(self.tracks.len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{model::Track, normalize};

    fn library() -> Library {
        let tracks = (0..300u32)
            .map(|i| Track {
                path: format!("/m/{i}.flac").into(),
                mtime: 0,
                size: 0,
                title: Some(format!("Canción {i}")),
                artist: Some(["Björk", "bjork", "Ólafur", "Abba", "zz"][i as usize % 5].into()),
                album_artist: Some(["Sigur Rós", "sigur ros", "Air", "Émilie"][i as usize % 4].into()),
                album: Some(format!("Álbum {}", i % 13)),
                genre: None,
                year: (i % 7 != 0).then_some(1990 + (i % 9) as u16),
                disc: None,
                track_no: Some(i),
                compilation: false,
                duration_ms: 0,
                bitrate: None,
                sample_rate: None,
                date_added: 0,
                play_count: 0,
                last_played: None,
            })
            .collect();
        Library::new(tracks)
    }

    /// Picking an album only rebuilds the Track pane: the same tracks a
    /// full rebuild picks, in every mode and with a search.
    #[test]
    fn album_move_matches_full_rebuild() {
        let lib = library();
        for mode in [ArtistMode::AlbumArtist, ArtistMode::Artist] {
            for query in ["", "1", "al:4"] {
                let mut b = Browser::new();
                b.mode = mode;
                b.set_query(&lib, query.into());
                for artist in 0..b.pane_len(0) {
                    b.select(&lib, 0, artist);
                    for album in 0..b.pane_len(1) {
                        b.select(&lib, 1, album);
                        let quick = b.tracks.clone();
                        b.rebuild(&lib);
                        assert_eq!(quick, b.tracks);
                    }
                }
            }
        }
    }

    /// The panes sort ignoring case and accents, as by `normalize`.
    #[test]
    fn sorted_by_normalized_names() {
        let lib = library();
        for sort in [AlbumSort::Title, AlbumSort::Year] {
            let mut b = Browser::new();
            b.album_sort = sort;
            b.rebuild(&lib);
            let keys: Vec<String> = b.artists.iter().map(|a| normalize(a)).collect();
            assert!(keys.is_sorted(), "{:?}", b.artists);
            let albums: Vec<_> = b
                .albums
                .iter()
                .map(|a| {
                    let year = if sort == AlbumSort::Year { (a.year.is_none(), a.year) } else { (false, None) };
                    (year, normalize(&a.name), normalize(&a.album_artist))
                })
                .collect();
            assert!(albums.is_sorted());
        }
    }

    /// Sorting the Track pane by a column: either way, tracks without a
    /// value go last, ties keep play order, and the selection follows.
    #[test]
    fn grouped_by_album() {
        let lib = library();
        let mut b = Browser::new();
        b.rebuild(&lib);
        for _ in 0..4 {
            b.next_track_sort(&lib);
        }
        // Every album's tracks together, the albums in the album pane's order.
        let album = |i: usize| (lib.items[i].album_artist.clone(), lib.items[i].album.clone());
        let mut seen: Vec<(Arc<str>, Arc<str>)> = Vec::new();
        for &i in &b.tracks {
            if seen.last() != Some(&album(i)) {
                assert!(!seen.contains(&album(i)), "an album split in two");
                seen.push(album(i));
            }
        }
        let panes: Vec<_> = b.albums.iter().map(|a| (a.album_artist.clone(), a.name.clone())).collect();
        assert_eq!(seen, panes);
    }

    #[test]
    fn album_view_always_has_an_album() {
        let lib = library();
        let mut b = Browser::new();
        b.set_view(&lib, LibView::Album, ArtistMode::AlbumArtist);
        let n = b.albums.len();
        assert!(n > 1);
        assert_eq!(b.sel[1], 1);
        b.move_selection(&lib, 1, -1);
        assert_eq!(b.sel[1], 1, "no All over the first one");
        // Every album's `first` is its first track.
        for i in 1..=n {
            b.select(&lib, 1, i);
            assert_eq!(b.tracks[0], b.albums[i - 1].first);
        }
        // `g c`: the track's album opens, here and not in Browse.
        let item = b.albums[0].first;
        assert_eq!(b.reveal(&lib, item), Some(false));
        assert!(b.album_open && b.view == LibView::Album);
        assert_eq!((b.sel[1], b.tracks[b.sel[2]]), (1, item));
        // A search goes back to the covers; one hiding the track is dropped.
        b.set_query(&lib, "nothing at all like this".into());
        assert!(!b.album_open && b.albums.is_empty());
        assert_eq!(b.reveal(&lib, item), Some(true));
        assert!(b.album_open);
        // The other views have their "All".
        b.set_view(&lib, LibView::Music, ArtistMode::AlbumArtist);
        assert_eq!((b.sel[1], b.tracks.len()), (0, lib.len()));
    }

    #[test]
    fn track_sort() {
        let lib = library();
        let mut b = Browser::new();
        // A list view: the whole list sorts as one (see `grouped_by_album`).
        b.view = LibView::NeverPlayed;
        b.rebuild(&lib);
        let order = b.tracks.clone();
        b.sel[2] = 5;
        let picked = b.tracks[5];
        for _ in 0..4 {
            b.next_track_sort(&lib);
        }
        assert_eq!(b.track_sort, TrackSort::Year);
        assert_eq!(b.tracks[b.sel[2]], picked);
        for desc in [false, true] {
            if b.track_desc != desc {
                b.flip_track_sort(&lib);
            }
            let years: Vec<_> = b.tracks.iter().map(|&i| lib.items[i].track.year).collect();
            let known = years.iter().take_while(|y| y.is_some()).count();
            assert!(years[known..].iter().all(Option::is_none));
            let mut sorted = years[..known].to_vec();
            sorted.sort();
            if desc {
                sorted.reverse();
            }
            assert_eq!(years[..known], sorted[..]);
            // Ties in play order.
            for w in b.tracks.windows(2) {
                if lib.items[w[0]].track.year == lib.items[w[1]].track.year {
                    let pos = |t| order.iter().position(|&o| o == t).unwrap();
                    assert!(pos(w[0]) < pos(w[1]));
                }
            }
        }
        // Back to play order after the last column; every one has a name
        // for state.toml.
        while b.track_sort != TrackSort::Order {
            assert_eq!(TrackSort::parse(b.track_sort.name()), Some(b.track_sort));
            b.next_track_sort(&lib);
        }
        assert_eq!(TrackSort::parse("nope"), None);
        assert_eq!(b.tracks, order);
    }
}
