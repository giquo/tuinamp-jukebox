//! The playlist: the tracks you've lined up, in order, and which one is
//! loaded in the player.
//!
//! No drawing or key handling here, just the list logic, so it can be
//! tested on its own (`cargo test`).

use std::{collections::HashSet, path::PathBuf};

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
            artist: it.artist.clone(),
            album: it.album.clone(),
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

    /// Remove the entry at `i`. Returns `true` if it was the loaded track,
    /// so the caller can stop playback. The track that slides into its
    /// place becomes the loaded one (or the new last one, at the end).
    pub fn remove(&mut self, i: usize) -> bool {
        if i >= self.entries.len() {
            return false;
        }
        self.entries.remove(i);
        match self.current {
            // A track above the playing one went away: it moved up a row.
            Some(c) if c > i => self.current = Some(c - 1),
            Some(c) if c == i => {
                self.current = match self.entries.len() {
                    0 => None,
                    n => Some(i.min(n - 1)),
                };
                return true;
            }
            _ => {}
        }
        false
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
        p.remove(0);
        assert_eq!(p.add([entry("a")]), 1);
        assert_eq!(titles(&p), ["b", "c", "a"]);
    }

    #[test]
    fn removing_above_current_keeps_the_same_track_loaded() {
        let mut p = playlist(&["a", "b", "c"]);
        p.current = Some(2); // "c"
        assert!(!p.remove(0));
        assert_eq!(p.current_entry().unwrap().title, "c");
    }

    #[test]
    fn removing_below_current_changes_nothing() {
        let mut p = playlist(&["a", "b", "c"]);
        assert!(!p.remove(2));
        assert_eq!(p.current, Some(0));
    }

    #[test]
    fn removing_current_loads_the_next_one() {
        let mut p = playlist(&["a", "b", "c"]);
        p.current = Some(1);
        assert!(p.remove(1));
        assert_eq!(p.current_entry().unwrap().title, "c");
        // At the end there's no next, so the new last track is loaded.
        assert!(p.remove(1));
        assert_eq!(p.current_entry().unwrap().title, "a");
        assert!(p.remove(0));
        assert_eq!(p.current, None);
    }

    #[test]
    fn remove_out_of_range_is_ignored() {
        let mut p = playlist(&["a"]);
        assert!(!p.remove(5));
        assert_eq!(p.len(), 1);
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
