//! The Musicmatch-style 3-pane browser: Artist → Album → Tracks.
//!
//! The panes are derived from the library: pick an artist and the album pane
//! shows only that artist's albums, and so on. Each pane has an "All" entry
//! at index 0. We rebuild the lists only when the selection or the search
//! changes, never on every frame.

use std::collections::{HashMap, HashSet};

use super::{Library, normalize, query};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ArtistMode {
    AlbumArtist,
    Artist,
}

/// One entry in the album pane.
pub struct AlbumEntry {
    pub name: String,
    /// The album artist it belongs to. Two different albums both called
    /// "Greatest Hits" stay separate.
    pub album_artist: String,
    pub year: Option<u16>,
    pub tracks: usize,
}

/// How the album pane is ordered.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AlbumSort {
    /// A to Z by album title.
    Title,
    /// Oldest first, like a discography; title breaks ties.
    Year,
}

pub struct Browser {
    pub mode: ArtistMode,
    pub album_sort: AlbumSort,
    /// What the user typed after `/`.
    pub query: String,
    /// Pane contents, without the "All" entry.
    pub artists: Vec<String>,
    pub albums: Vec<AlbumEntry>,
    /// Indices into `Library::items`, in play order.
    pub tracks: Vec<usize>,
    /// Selected row per pane. 0 is "All" in the artist and album panes;
    /// in the track pane it's the first track.
    pub sel: [usize; 3],
}

impl Browser {
    pub fn new() -> Self {
        Self {
            mode: ArtistMode::AlbumArtist,
            album_sort: AlbumSort::Title,
            query: String::new(),
            artists: Vec::new(),
            albums: Vec::new(),
            tracks: Vec::new(),
            sel: [0; 3],
        }
    }

    pub fn selected_artist(&self) -> Option<&str> {
        self.sel[0]
            .checked_sub(1)
            .and_then(|i| self.artists.get(i))
            .map(String::as_str)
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
        if self.sel[pane] == index {
            return;
        }
        self.sel[pane] = index;
        // A new artist means a new album list: go back to "All".
        for p in pane + 1..3 {
            self.sel[p] = 0;
        }
        if pane < 2 {
            self.rebuild(lib);
        }
    }

    pub fn toggle_mode(&mut self, lib: &Library) {
        self.mode = match self.mode {
            ArtistMode::AlbumArtist => ArtistMode::Artist,
            ArtistMode::Artist => ArtistMode::AlbumArtist,
        };
        self.sel = [0; 3];
        self.rebuild(lib);
    }

    /// Re-sort the album pane, keeping the selected album selected.
    pub fn set_album_sort(&mut self, lib: &Library, sort: AlbumSort) {
        self.album_sort = sort;
        self.reload(lib);
    }

    pub fn set_query(&mut self, lib: &Library, query: String) {
        self.query = query;
        self.sel = [0; 3];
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
        if let Some(name) = artist {
            if let Some(i) = self.artists.iter().position(|a| *a == name) {
                self.sel[0] = i + 1;
                self.rebuild(lib);
            }
        }
        if let Some((aa, name)) = album {
            if let Some(i) = self
                .albums
                .iter()
                .position(|a| a.album_artist == aa && a.name == name)
            {
                self.sel[1] = i + 1;
                self.rebuild(lib);
                self.sel[2] = track.min(self.tracks.len().saturating_sub(1));
            }
        }
    }

    /// Select library item `item` in the Tracks pane, picking its artist
    /// and album first if it isn't listed (and dropping the search if that
    /// hides it). Returns whether the search had to go; `None` if the item
    /// can't be shown at all.
    pub fn reveal(&mut self, lib: &Library, item: usize) -> Option<bool> {
        if let Some(i) = self.tracks.iter().position(|&t| t == item) {
            self.sel[2] = i;
            return Some(false);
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
            if let Some(i) = self.artists.iter().position(|a| a == artist) {
                self.sel[0] = i + 1;
                self.rebuild(lib);
            }
            if let Some(i) = self
                .albums
                .iter()
                .position(|a| a.album_artist == it.album_artist && a.name == it.album)
            {
                self.sel[1] = i + 1;
                self.rebuild(lib);
            }
            if let Some(i) = self.tracks.iter().position(|&t| t == item) {
                self.sel[2] = i;
                return Some(drop_query);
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

        // 2. Artist pane: unique artist names, sorted ignoring case/accents.
        let artist_of = |i: usize| match self.mode {
            ArtistMode::AlbumArtist => &lib.items[i].album_artist,
            ArtistMode::Artist => &lib.items[i].artist,
        };
        let mut artists: Vec<(String, &String)> = Vec::new();
        let mut seen = HashSet::new();
        for &i in &matching {
            let a = artist_of(i);
            if seen.insert(a) {
                artists.push((normalize(a), a));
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
                .filter(|&i| artist_of(i) == a)
                .collect(),
            None => matching,
        };
        let mut albums: Vec<AlbumEntry> = Vec::new();
        let mut index: HashMap<(&str, &str), usize> = HashMap::new();
        for &i in &by_artist {
            let it = &lib.items[i];
            let key = (it.album_artist.as_str(), it.album.as_str());
            match index.get(&key) {
                Some(&n) => {
                    albums[n].tracks += 1;
                    albums[n].year = albums[n].year.or(it.track.year);
                }
                None => {
                    index.insert(key, albums.len());
                    albums.push(AlbumEntry {
                        name: it.album.clone(),
                        album_artist: it.album_artist.clone(),
                        year: it.track.year,
                        tracks: 1,
                    });
                }
            }
        }
        match self.album_sort {
            AlbumSort::Title => albums
                .sort_by_cached_key(|a| (normalize(&a.name), normalize(&a.album_artist))),
            AlbumSort::Year => albums.sort_by_cached_key(|a| {
                // Albums with no year go last.
                (a.year.is_none(), a.year, normalize(&a.name), normalize(&a.album_artist))
            }),
        }
        self.albums = albums;
        self.sel[1] = self.sel[1].min(self.albums.len());

        // 4. Track pane: tracks of the selected album, already in play order
        //    because the library itself is sorted that way.
        self.tracks = match self.selected_album() {
            Some(al) => by_artist
                .into_iter()
                .filter(|&i| {
                    lib.items[i].album_artist == al.album_artist && lib.items[i].album == al.name
                })
                .collect(),
            None => by_artist,
        };
        self.sel[2] = self.sel[2].min(self.tracks.len().saturating_sub(1));
    }
}
