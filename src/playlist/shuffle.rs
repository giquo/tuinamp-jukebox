//! Shuffle for the playlist: every track plays once, in a random order,
//! before any of them comes up again. Previous walks back through what
//! actually played, and Next after that replays it forward again, like a
//! browser's back and forward buttons.
//!
//! Tracks are remembered by path, not row: the playlist can be edited
//! (tracks cut, pasted, moved, added) while shuffling, and a path still
//! finds its track wherever it went. Ones that left are just skipped.
//!
//! No `rand` crate for one random number per track: a small xorshift
//! generator seeded from the clock is plenty for picking songs.

use std::{collections::HashSet, path::PathBuf};

use crate::playlist::Entry;

pub struct Shuffle {
    /// What played this round, in order. Starts again when every track
    /// has played (with repeat on).
    history: Vec<PathBuf>,
    /// Where in `history` the track loaded now is.
    pos: usize,
    rng: u64,
}

impl Shuffle {
    pub fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Self::with_seed(nanos)
    }

    /// A fixed seed, for tests. Xorshift can't start from 0.
    pub fn with_seed(seed: u64) -> Self {
        Self { history: Vec::new(), pos: 0, rng: seed | 1 }
    }

    /// Files were renamed: follow them.
    pub fn rename(&mut self, moves: &std::collections::HashMap<PathBuf, PathBuf>) {
        for p in &mut self.history {
            if let Some(to) = moves.get(p) {
                *p = to.clone();
            }
        }
    }

    /// Forget what played: a fresh round (shuffle turned on or off).
    pub fn reset(&mut self) {
        self.history.clear();
        self.pos = 0;
    }

    /// A track was loaded (whichever way: Next, Previous, Enter on a
    /// row). Unless it's the one history is already on, it becomes the
    /// newest entry, and the "forward" part of history is dropped, as a
    /// browser does when you follow a new link after going back.
    pub fn record(&mut self, path: &PathBuf) {
        if self.history.get(self.pos) == Some(path) {
            return;
        }
        self.history.truncate(self.pos + 1);
        self.history.push(path.clone());
        self.pos = self.history.len() - 1;
    }

    /// The row to play next: forward through history if we went back,
    /// else a random track that hasn't played this round. When every one
    /// has, a new round starts. (Whether to stop there instead, without
    /// repeat, is `done`'s question, asked before.) `None`: empty playlist.
    pub fn next(&mut self, entries: &[Entry]) -> Option<usize> {
        while self.pos + 1 < self.history.len() {
            self.pos += 1;
            if let Some(i) = find(entries, &self.history[self.pos]) {
                return Some(i);
            }
        }
        let mut left = self.unplayed(entries);
        if left.is_empty() && !entries.is_empty() {
            // New round. The track that just played sits this pick out,
            // so it isn't heard twice in a row.
            let last = self.history.get(self.pos).cloned();
            self.reset();
            self.history.extend(last.clone());
            left = self.unplayed(entries);
            if left.is_empty() {
                left = (0..entries.len()).collect(); // a one-track playlist
            }
        }
        if left.is_empty() {
            return None;
        }
        let pick = self.random() as usize % left.len();
        Some(left[pick])
    }

    /// The row that played before the current one, skipping tracks that
    /// have left the playlist since. `None` at the start of history.
    pub fn prev(&mut self, entries: &[Entry]) -> Option<usize> {
        while self.pos > 0 {
            self.pos -= 1;
            if let Some(i) = find(entries, &self.history[self.pos]) {
                return Some(i);
            }
        }
        None
    }

    /// Every track has played this round and there's nothing ahead in
    /// history: where a playlist without repeat ends.
    pub fn done(&self, entries: &[Entry]) -> bool {
        let ahead = self.history[(self.pos + 1).min(self.history.len())..]
            .iter()
            .any(|p| find(entries, p).is_some());
        !ahead && self.unplayed(entries).is_empty()
    }

    fn unplayed(&self, entries: &[Entry]) -> Vec<usize> {
        let played: HashSet<&PathBuf> = self.history.iter().collect();
        (0..entries.len()).filter(|&i| !played.contains(&entries[i].path)).collect()
    }

    /// Put `items` in a random order (Fisher–Yates), for shuffling what's
    /// played from the library, where the snapshot itself is reordered.
    pub fn mix<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.random() as usize % (i + 1);
            items.swap(i, j);
        }
    }

    /// Xorshift64: three shifts and XORs make the next number.
    fn random(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x
    }
}

fn find(entries: &[Entry], path: &PathBuf) -> Option<usize> {
    entries.iter().position(|e| &e.path == path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(n: usize) -> Vec<Entry> {
        (0..n)
            .map(|i| Entry {
                path: format!("/music/{i}.flac").into(),
                title: i.to_string(),
                artist: String::new(),
                album: String::new(),
                duration_ms: 1000,
                bitrate: None,
                sample_rate: None,
            })
            .collect()
    }

    /// Play from `start` until shuffle says it's done, recording each one.
    fn play_round(s: &mut Shuffle, e: &[Entry], start: usize) -> Vec<usize> {
        s.record(&e[start].path);
        let mut played = vec![start];
        while !s.done(e) {
            let i = s.next(e).unwrap();
            s.record(&e[i].path);
            played.push(i);
        }
        played
    }

    #[test]
    fn every_track_once_per_round() {
        let e = entries(20);
        let mut s = Shuffle::with_seed(42);
        let mut played = play_round(&mut s, &e, 3);
        assert!(s.done(&e));
        played.sort();
        assert_eq!(played, (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn back_and_forward_replay_history() {
        let e = entries(10);
        let mut s = Shuffle::with_seed(7);
        s.record(&e[0].path);
        let a = s.next(&e).unwrap();
        s.record(&e[a].path);
        let b = s.next(&e).unwrap();
        s.record(&e[b].path);
        assert_eq!(s.prev(&e), Some(a));
        assert_eq!(s.prev(&e), Some(0));
        assert_eq!(s.prev(&e), None);
        // Forward again: the same tracks, not new picks.
        assert_eq!(s.next(&e), Some(a));
        assert_eq!(s.next(&e), Some(b));
    }

    #[test]
    fn follows_tracks_that_moved_and_skips_removed_ones() {
        let mut e = entries(5);
        let mut s = Shuffle::with_seed(3);
        s.record(&e[1].path);
        s.record(&e[4].path);
        // Track 1 moves to the end, track 4 (current) stays.
        let moved = e.remove(1);
        e.push(moved);
        assert_eq!(s.prev(&e), Some(4)); // "1" is now the last row
        // Gone from the playlist: skipped, so back finds nothing before.
        let mut s2 = Shuffle::with_seed(3);
        s2.record(&e[0].path);
        s2.record(&e[2].path);
        e.remove(0);
        assert_eq!(s2.prev(&e), None);
    }

    #[test]
    fn wraps_into_a_new_round_without_repeating_the_last_track() {
        let e = entries(4);
        let mut s = Shuffle::with_seed(11);
        let played = play_round(&mut s, &e, 0);
        let last = *played.last().unwrap();
        let next = s.next(&e).unwrap();
        assert_ne!(next, last);
        assert!(!s.done(&e));
    }

    #[test]
    fn mix_keeps_every_item() {
        let mut s = Shuffle::with_seed(9);
        let mut v: Vec<usize> = (0..50).collect();
        s.mix(&mut v);
        assert_ne!(v, (0..50).collect::<Vec<_>>());
        v.sort();
        assert_eq!(v, (0..50).collect::<Vec<_>>());
    }

    #[test]
    fn one_track_wraps_onto_itself() {
        let e = entries(1);
        let mut s = Shuffle::with_seed(5);
        s.record(&e[0].path);
        assert!(s.done(&e));
        assert_eq!(s.next(&e), Some(0));
        assert_eq!(s.next(&entries(0)), None);
    }
}
