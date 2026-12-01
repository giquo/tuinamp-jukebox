//! The playlist: the tracks you've lined up, in order, and which one is
//! loaded in the player.
//!
//! No drawing or key handling here, just the list logic, so it can be
//! tested on its own (`cargo test`).

pub mod saved;
pub mod shuffle;

use std::{
    collections::{BTreeSet, HashSet},
    ops::Range,
    path::PathBuf,
};

use crate::library::Item;

/// What the playlist needs to show and play one track.
///
/// This is a *copy* of the track's details, not an index into the library:
/// the library is rebuilt and re-sorted after every rescan, which would
/// shift indices so the playlist would suddenly point at other songs.
/// The path is what the player will open once there's real audio.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Identifies the track (no duplicates allowed), and is what the player
    /// will open once there's real audio.
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u32,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
}

impl Entry {
    pub fn from_item(it: &Item) -> Self {
        Self {
            path: it.track.path.clone(),
            title: it.title.clone(),
            artist: it.artist.to_string(),
            album: it.album.to_string(),
            duration_ms: it.track.duration_ms,
            bitrate: it.track.bitrate,
            sample_rate: it.track.sample_rate,
        }
    }

    pub fn secs(&self) -> f64 {
        self.duration_ms as f64 / 1000.0
    }
}

#[derive(Default)]
pub struct Playlist {
    pub entries: Vec<Entry>,
    /// Index of the track loaded in the player; `None` when the playlist
    /// is empty. Always a valid index into `entries` when it's `Some`.
    pub current: Option<usize>,
}

impl Playlist {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn current_entry(&self) -> Option<&Entry> {
        self.current.map(|i| &self.entries[i])
    }

    /// Append entries to the end, skipping tracks already in the playlist.
    /// If nothing was loaded, the first new one gets loaded (but not
    /// started). Returns how many were actually added.
    pub fn add(&mut self, new: impl IntoIterator<Item = Entry>) -> usize {
        let before = self.entries.len();
        // A HashSet answers "is this path in here?" instantly, instead of
        // scanning the whole playlist for every track (which gets slow when
        // adding thousands at once). It borrows nothing from `entries`
        // because the paths are cloned, so we're free to push while using it.
        let mut seen: HashSet<PathBuf> = self.entries.iter().map(|e| e.path.clone()).collect();
        for e in new {
            // `insert` returns false if the path was already there.
            if seen.insert(e.path.clone()) {
                self.entries.push(e);
            }
        }
        if self.current.is_none() && self.entries.len() > before {
            self.current = Some(before);
        }
        self.entries.len() - before
    }

    /// Take out `rows` (indexes; ones past the end are ignored), returning
    /// their entries in list order, for `dd` and VISUAL `d`. If the
    /// loaded track goes, the first one left after it
    /// takes over (or the new last one, at the end).
    pub fn take(&mut self, rows: &BTreeSet<usize>) -> Vec<Entry> {
        let (mut taken, mut kept) = (Vec::new(), Vec::new());
        for (i, e) in std::mem::take(&mut self.entries).into_iter().enumerate() {
            if rows.contains(&i) { taken.push(e) } else { kept.push(e) }
        }
        self.entries = kept;
        // Every row taken from above the loaded one moves it up by one.
        // If it was taken itself, the same count lands on the next one
        // that's left.
        self.current = self.current.and_then(|c| {
            let above = rows.range(..c).count();
            self.entries.len().checked_sub(1).map(|last| (c - above).min(last))
        });
        taken
    }

    /// Put `new` in at row `at` (clamped to the end), skipping tracks that
    /// are already here, for `p` / `P`. The loaded track stays loaded; in
    /// an empty playlist the first new one is loaded, like `add`. Returns
    /// the rows the new ones landed on.
    pub fn insert(&mut self, at: usize, new: Vec<Entry>) -> Range<usize> {
        let at = at.min(self.entries.len());
        let mut seen: HashSet<PathBuf> = self.entries.iter().map(|e| e.path.clone()).collect();
        let new: Vec<Entry> = new.into_iter().filter(|e| seen.insert(e.path.clone())).collect();
        let n = new.len();
        // `splice` swaps the (empty) range at..at for the new entries.
        self.entries.splice(at..at, new);
        self.current = match self.current {
            Some(c) if c >= at => Some(c + n),
            None if n > 0 => Some(at),
            c => c,
        };
        at..at + n
    }

    /// Move each of `rows` one row up (`up`) or down, for `K` / `J`. Not
    /// at all if one is already at that end, so a selection keeps its
    /// shape. The loaded track moves with its row. Returns whether it
    /// moved.
    pub fn shift(&mut self, rows: &BTreeSet<usize>, up: bool) -> bool {
        let (Some(&first), Some(&last)) = (rows.first(), rows.last()) else { return false };
        if (up && first == 0) || (!up && last + 1 >= self.entries.len()) {
            return false;
        }
        // Up: top row first, so each one swaps with a row that has
        // already moved out of the way (or isn't selected). Down: the
        // other way round.
        let order: Vec<usize> = if up { rows.iter().copied().collect() } else { rows.iter().rev().copied().collect() };
        for i in order {
            let j = if up { i - 1 } else { i + 1 };
            self.entries.swap(i, j);
            self.current = match self.current {
                Some(c) if c == i => Some(j),
                Some(c) if c == j => Some(i),
                c => c,
            };
        }
        true
    }

    /// Load the next track, wrapping around at the end.
    pub fn next(&mut self) {
        if let Some(c) = self.current {
            self.current = Some((c + 1) % self.entries.len());
        }
    }

    /// Load the previous track, wrapping around at the start.
    pub fn prev(&mut self) {
        if let Some(c) = self.current {
            let n = self.entries.len();
            self.current = Some((c + n - 1) % n);
        }
    }

    pub fn total_ms(&self) -> u64 {
        self.entries.iter().map(|e| e.duration_ms as u64).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str) -> Entry {
        Entry {
            path: format!("/music/{title}.flac").into(),
            title: title.into(),
            artist: String::new(),
            album: String::new(),
            duration_ms: 1000,
            bitrate: None,
            sample_rate: None,
        }
    }

    fn playlist(titles: &[&str]) -> Playlist {
        let mut p = Playlist::default();
        p.add(titles.iter().map(|t| entry(t)));
        p
    }

    fn titles(p: &Playlist) -> Vec<&str> {
        p.entries.iter().map(|e| e.title.as_str()).collect()
    }

    #[test]
    fn first_add_loads_a_track() {
        let mut p = Playlist::default();
        assert_eq!(p.current, None);
        assert_eq!(p.add([entry("a"), entry("b")]), 2);
        assert_eq!(p.current, Some(0));
        // Adding more doesn't change what's loaded.
        p.next();
        p.add([entry("c")]);
        assert_eq!(p.current, Some(1));
        assert_eq!(titles(&p), ["a", "b", "c"]);
    }

    #[test]
    fn no_duplicates() {
        let mut p = playlist(&["a", "b"]);
        assert_eq!(p.add([entry("b"), entry("c"), entry("a"), entry("c")]), 1);
        assert_eq!(titles(&p), ["a", "b", "c"]);
        // Once removed, it can be added again.
        p.take(&rows(&[0]));
        assert_eq!(p.add([entry("a")]), 1);
        assert_eq!(titles(&p), ["b", "c", "a"]);
    }

    fn rows(r: &[usize]) -> BTreeSet<usize> {
        r.iter().copied().collect()
    }

    #[test]
    fn take_keeps_the_loaded_track() {
        let mut p = playlist(&["a", "b", "c", "d", "e"]);
        p.current = Some(3); // "d"
        let taken = p.take(&rows(&[0, 2, 9]));
        assert_eq!(taken.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(titles(&p), ["b", "d", "e"]);
        assert_eq!(p.current_entry().unwrap().title, "d");
    }

    #[test]
    fn take_the_loaded_track_loads_the_next_one_left() {
        let mut p = playlist(&["a", "b", "c", "d"]);
        p.current = Some(1); // "b"
        p.take(&rows(&[1, 2]));
        assert_eq!(p.current_entry().unwrap().title, "d");
        // At the end: the new last one.
        p.take(&rows(&[1]));
        assert_eq!(p.current_entry().unwrap().title, "a");
        p.take(&rows(&[0]));
        assert_eq!(p.current, None);
    }

    #[test]
    fn insert_moves_the_loaded_index_along() {
        let mut p = playlist(&["a", "b", "c"]);
        p.current = Some(1); // "b"
        assert_eq!(p.insert(1, vec![entry("x"), entry("c"), entry("y")]), 1..3);
        assert_eq!(titles(&p), ["a", "x", "y", "b", "c"]);
        assert_eq!(p.current_entry().unwrap().title, "b");
        // After the loaded one: it stays put. Past the end: appended.
        p.insert(99, vec![entry("z")]);
        assert_eq!(titles(&p), ["a", "x", "y", "b", "c", "z"]);
        assert_eq!(p.current_entry().unwrap().title, "b");
    }

    #[test]
    fn insert_into_empty_loads_the_first() {
        let mut p = Playlist::default();
        p.insert(0, vec![entry("a"), entry("b")]);
        assert_eq!(p.current, Some(0));
    }

    #[test]
    fn shift_moves_a_selection_and_the_loaded_track() {
        let mut p = playlist(&["a", "b", "c", "d", "e"]);
        p.current = Some(1); // "b"
        assert!(p.shift(&rows(&[1, 3]), false));
        assert_eq!(titles(&p), ["a", "c", "b", "e", "d"]);
        assert_eq!(p.current_entry().unwrap().title, "b");
        // Neighbours in the selection move together.
        assert!(p.shift(&rows(&[1, 2]), true));
        assert_eq!(titles(&p), ["c", "b", "a", "e", "d"]);
        // Already at the top: nothing moves.
        assert!(!p.shift(&rows(&[0, 3]), true));
        assert_eq!(titles(&p), ["c", "b", "a", "e", "d"]);
        assert!(!p.shift(&rows(&[4]), false));
    }

    #[test]
    fn next_and_prev_wrap() {
        let mut p = playlist(&["a", "b"]);
        p.prev();
        assert_eq!(p.current, Some(1));
        p.next();
        assert_eq!(p.current, Some(0));
        // On an empty playlist they do nothing (and don't divide by zero).
        let mut empty = Playlist::default();
        empty.next();
        empty.prev();
        assert_eq!(empty.current, None);
    }
}
