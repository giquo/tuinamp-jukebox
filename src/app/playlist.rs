use crate::app::*;
use crate::ui::widgets::*;
use std::collections::BTreeSet;

use crate::playlist::{Entry, Playlist};
use ratatui::crossterm::event::KeyCode;

impl App {
    /// Enter in the library: add what's selected to the end of the playlist,
    /// skipping tracks it already has.
    /// In the Tracks pane that's one track; in the Artist or Album pane it's
    /// every track the Tracks pane currently shows (all of the album, all of
    /// the artist, or everything matching the search).
    pub(crate) fn add_to_playlist(&mut self, pane: usize) {
        let b = &self.browser;
        let from_visual: Vec<usize>;
        let picked: &[usize] = if pane == 2
            && let Some(v) = &self.visual
        {
            from_visual = v.rows(b.sel[2]).into_iter().filter_map(|r| b.tracks.get(r).copied()).collect();
            &from_visual
        } else if pane == 2 {
            match b.tracks.get(b.sel[2]) {
                Some(i) => std::slice::from_ref(i),
                None => &[],
            }
        } else {
            &b.tracks
        };
        let lib = &self.lib;
        let n = self
            .playlist
            .add(picked.iter().map(|&i| Entry::from_item(&lib.items[i])));
        if self.playlist_state.selected().is_none() {
            self.playlist_state.select(self.playlist.current);
        }
        let skipped = picked.len() - n;
        self.status = match (picked, n) {
            ([], _) => t!("Nothing to add").into(),
            ([i], 1) => t!("Added “{title}”", title = lib.items[*i].title),
            ([i], _) => t!("“{title}” is already in the playlist", title = lib.items[*i].title),
            (_, 0) => t!("All {skipped} tracks are already in the playlist", skipped = skipped),
            (_, n) if skipped > 0 => t!("Added {n} tracks ({skipped} already there)", n = n, skipped = skipped),
            (_, n) => t!("Added {n} tracks", n = n),
        };
        // Step to the next track, so pressing p repeatedly adds a run of
        // songs. Also when it was already there, so you never get stuck.
        // A VISUAL selection is done with once it's added.
        if self.visual.take().is_some() {
        } else if pane == 2 {
            self.browser.move_selection(&self.lib, 2, 1);
        }
    }

    /// The playlist rows a command works on: the VISUAL selection, or
    /// the row under the cursor.
    pub(crate) fn pl_rows(&self) -> BTreeSet<usize> {
        let cursor = self.playlist_state.selected();
        match (&self.pl_visual, cursor) {
            (Some(v), Some(c)) => v.rows(c),
            (None, Some(c)) if c < self.playlist.len() => BTreeSet::from([c]),
            _ => BTreeSet::new(),
        }
    }

    /// `dd` / Delete, or `d` in VISUAL: take the tracks out of the
    /// playlist and keep them for `p` / `P`, so cut and paste moves them.
    /// The track playing keeps going on its own (as when clearing), and
    /// pasting it back puts it in charge again.
    pub(crate) fn cut_playlist(&mut self) {
        let rows = self.pl_rows();
        let Some(&first) = rows.first() else { return };
        if self.playlist.current.is_some_and(|c| rows.contains(&c)) && self.radio_resume.is_none() {
            self.detach_playing();
        }
        self.cut = self.playlist.take(&rows);
        self.pl_visual = None;
        // The cursor stays on the same row, so dd again cuts the next one.
        let len = self.playlist.len();
        self.playlist_state.select((len > 0).then(|| first.min(len - 1)));
        self.status = match self.cut.as_slice() {
            [e] => t!("Cut “{title}” · p pastes it", title = e.title),
            c => t!("Cut {n} tracks · p pastes them", n = c.len()),
        };
    }

    /// `p` (after the cursor) / `P` (before it) in the playlist: put the
    /// cut tracks back in.
    pub(crate) fn paste_playlist(&mut self, after: bool) {
        if self.cut.is_empty() {
            self.status = t!("Nothing to paste: dd cuts a track").into();
            return;
        }
        let at = match self.playlist_state.selected() {
            Some(i) if !self.playlist.is_empty() => i + after as usize,
            _ => self.playlist.len(),
        };
        let cut = std::mem::take(&mut self.cut);
        let total = cut.len();
        let landed = self.playlist.insert(at, cut);
        // The cut track that kept playing on its own: in charge again,
        // so the playlist goes on from its new place.
        if let PlayFrom::Library(q) = &self.play_from
            && q.len() == 1
            && let Some(i) = landed.clone().find(|&i| Some(&self.playlist.entries[i].path) == self.loaded.as_ref())
        {
            self.playlist.current = Some(i);
            self.play_from = PlayFrom::Playlist;
        }
        self.pl_visual = None;
        let n = landed.len();
        self.playlist_state.select((n > 0).then_some(landed.start).or(self.playlist_state.selected()));
        self.status = match (n, total - n) {
            (0, _) => t!("They're all in the playlist again already").into(),
            (1, 0) => t!("Pasted “{title}”", title = self.playlist.entries[landed.start].title),
            (n, 0) => t!("Pasted {n} tracks", n = n),
            (n, skipped) => t!("Pasted {n} tracks ({skipped} were already back in)", n = n, skipped = skipped),
        };
    }

    /// `J` / `K` in the playlist: move the track, or the VISUAL selection,
    /// a row down / up.
    pub(crate) fn move_in_playlist(&mut self, up: bool) {
        let rows = self.pl_rows();
        if !self.playlist.shift(&rows, up) {
            return;
        }
        let step = |r: usize| if up { r - 1 } else { r + 1 };
        if let Some(c) = self.playlist_state.selected() {
            self.playlist_state.select(Some(step(c)));
        }
        // The selection moves along with its tracks.
        if let Some(v) = &mut self.pl_visual {
            v.anchor = v.anchor.map(step);
            v.picked = v.picked.iter().copied().map(step).collect();
        }
    }

    /// Ctrl+d / Ctrl+u: half the focused panel's height, in rows.
    pub(crate) fn half_page(&self) -> isize {
        let height = self
            .hits
            .iter()
            .find(|(_, h)| matches!(h, Hit::Panel(f) if *f == self.focus))
            .map_or(20, |(r, _)| r.height);
        // Minus the borders, title and bottom rows.
        (height.saturating_sub(4) / 2).max(1) as isize
    }

    /// `g c`: show the current track where it's playing from: its row in
    /// the playlist, or in the Tracks pane when played from the library.
    pub(crate) fn go_to_current(&mut self) {
        let path = match &self.play_from {
            PlayFrom::Playlist => {
                let Some(cur) = self.playlist.current else {
                    self.status = t!("Nothing playing").into();
                    return;
                };
                self.focus = Focus::Playlist;
                self.playlist_tab = 0;
                self.playlist_state.select(Some(cur));
                return;
            }
            PlayFrom::Library(q) => match q.current_entry() {
                Some(e) => e.path.clone(),
                None => return,
            },
            // Playing a track marked to play next: Now Playing shows it.
            PlayFrom::Queue => {
                self.side.now_playing = true;
                self.side.playlists = false;
                self.focus = Focus::Player;
                return;
            }
        };
        if let Some(track) = crate::online::track_of(&path) {
            return self.go_to_current_song(track);
        }
        let Some(item) = self.lib.items.iter().position(|it| it.track.path == path) else {
            self.status = t!("The current track isn't in the library any more").into();
            return;
        };
        match self.browser.reveal(&self.lib, item) {
            Some(dropped_search) => {
                self.main_tab = 0;
                self.focus = Focus::Library(2);
                if dropped_search {
                    self.status = t!("Search cleared to show the current track").into();
                }
            }
            None => self.status = t!("Can't find the current track in the library").into(),
        }
    }

    /// `g c` on a YouTube song: its row in the Youtube tab's results (the
    /// open list or the search it was played from). A filter hiding it
    /// is cleared.
    pub(crate) fn go_to_current_song(&mut self, track: crate::online::TrackId) {
        if !self.yt_results.iter().any(|s| s.track == track) {
            if !self.yt_all.iter().any(|s| s.track == track) {
                self.status = t!("The current song isn't in the Youtube tab's results any more").into();
                return;
            }
            self.yt_filter.clear();
            self.filter_yt_songs();
            self.status = t!("Filter cleared to show the current song").into();
        }
        let at = self.yt_results.iter().position(|s| s.track == track);
        self.main_tab = 2;
        self.focus = Focus::Library(self.last_lib_pane);
        self.yt_typing = false;
        self.yt_filtering = false;
        self.yt_state.select(at);
    }

    /// `Space p c`: empty the playlist. A track playing from it keeps
    /// going on its own, and playback stops when it ends.
    pub(crate) fn clear_playlist(&mut self) {
        let n = self.playlist.len();
        if n == 0 {
            self.status = t!("The playlist is already empty").into();
            return;
        }
        self.detach_playing();
        self.playlist = Playlist::default();
        self.playlist_state.select(None);
        *self.playlist_state.offset_mut() = 0;
        self.status = t!("Cleared the playlist ({n} tracks)", n = n);
    }

    /// `Space p x`: close the playlist: empty it and go back to Untitled,
    /// so what you add next doesn't end up in the saved one. Unlike
    /// `Space p c`, which empties it but keeps it the same saved playlist.
    /// Asks first if that loses unsaved changes (`confirmed` once it has).
    pub(crate) fn close_playlist(&mut self, confirmed: bool) {
        if self.playlist.is_empty() && self.playlist_name.is_none() {
            self.status = t!("No playlist to close").into();
            return;
        }
        if !confirmed && self.playlist_dirty() && !self.playlist.is_empty() {
            self.confirm = Some(Confirm::Close);
            return;
        }
        self.detach_playing();
        self.playlist = Playlist::default();
        self.playlist_saved.clear();
        self.playlist_state.select(None);
        *self.playlist_state.offset_mut() = 0;
        let name = self.playlist_name.take().unwrap_or_else(|| t!("Untitled").into());
        self.status = t!("Closed “{name}”", name = name);
    }

    /// Before the playlist is replaced: a track playing from it keeps
    /// going on its own, and playback stops when it ends.
    pub(crate) fn detach_playing(&mut self) {
        if let PlayFrom::Playlist = self.play_from
            && let Some(e) = self.playlist.current_entry()
            && Some(&e.path) == self.loaded.as_ref()
        {
            let mut q = Playlist::default();
            q.add([e.clone()]);
            q.current = Some(0);
            self.play_from = PlayFrom::Library(q);
        }
    }

    /// `/` in the playlist: find a track by title, artist or album, like
    /// vim's search: the cursor jumps to the first match as you type, and
    /// `n` / `N` go on to the next / previous one afterwards. Unlike the
    /// library's search, nothing is hidden.
    pub(crate) fn start_pl_search(&mut self) {
        self.pl_searching = Some(self.playlist_state.selected());
        self.pl_query.clear();
    }

    pub(crate) fn on_pl_search_key(&mut self, code: KeyCode) {
        let Some(start) = self.pl_searching else { return };
        match code {
            KeyCode::Enter => {
                self.pl_searching = None;
                if !self.pl_query.is_empty() {
                    self.status = self.match_count();
                }
                return;
            }
            // Back where it was, no search kept.
            KeyCode::Esc => {
                self.pl_searching = None;
                self.pl_query.clear();
                self.playlist_state.select(start);
                return;
            }
            KeyCode::Backspace => {
                self.pl_query.pop();
            }
            KeyCode::Char(c) => self.pl_query.push(c),
            _ => return,
        }
        // Each key searches again from where the search started.
        let from = start.unwrap_or(0);
        match self.find_in_playlist(from, true, true) {
            Some(i) => self.playlist_state.select(Some(i)),
            None => self.playlist_state.select(start),
        }
    }

    /// Whether playlist row `i` matches the search: its title, artist or
    /// album contains it, ignoring case and accents.
    pub(crate) fn pl_matches(&self, i: usize, needle: &str) -> bool {
        let e = &self.playlist.entries[i];
        [&e.title, &e.artist, &e.album].iter().any(|f| crate::library::normalize(f).contains(needle))
    }

    /// The first match from row `from`, going down (or up), wrapping
    /// around. `here` counts `from` itself.
    pub(crate) fn find_in_playlist(&self, from: usize, down: bool, here: bool) -> Option<usize> {
        let n = self.playlist.len();
        let needle = crate::library::normalize(&self.pl_query);
        if n == 0 || needle.is_empty() {
            return None;
        }
        let first = if here { 0 } else { 1 };
        (first..n + first)
            .map(|k| if down { (from + k) % n } else { (from + n * 2 - k) % n })
            .find(|&i| self.pl_matches(i, &needle))
    }

    /// `n` / `N`: the next / previous match of the playlist search.
    pub(crate) fn next_match(&mut self, down: bool) {
        if self.pl_query.is_empty() {
            self.status = t!("Nothing to repeat: / in the playlist searches it").into();
            return;
        }
        let from = self.playlist_state.selected().unwrap_or(0);
        match self.find_in_playlist(from, down, false) {
            Some(i) => {
                self.focus = Focus::Playlist;
                self.playlist_tab = 0;
                self.playlist_state.select(Some(i));
                self.status = self.match_count();
            }
            None => self.status = t!("No match for “{query}”", query = self.pl_query),
        }
    }

    /// "Match 2 of 5", for the row the cursor is on.
    pub(crate) fn match_count(&self) -> String {
        let needle = crate::library::normalize(&self.pl_query);
        let matches: Vec<usize> = (0..self.playlist.len()).filter(|&i| self.pl_matches(i, &needle)).collect();
        let at = self.playlist_state.selected().and_then(|c| matches.iter().position(|&m| m == c));
        match (at, matches.len()) {
            (_, 0) => t!("No match for “{query}”", query = self.pl_query),
            (Some(k), n) => t!("Match {k} of {n} for “{query}”", k = k + 1, n = n, query = self.pl_query),
            (None, n) => t!("{n} matches for “{query}”", n = n, query = self.pl_query),
        }
    }

    pub(crate) fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Playlist => Repeat::Single,
            Repeat::Single => Repeat::Off,
            Repeat::Off => Repeat::Playlist,
        }
    }

    // ───────────────────────────── play queue ─────────────────────────────

    /// Playing a queued track right now (it's the queue's first one).
    pub(crate) fn queue_playing(&self) -> bool {
        matches!(self.play_from, PlayFrom::Queue)
    }

    /// `e`: add what's selected to the end of the queue. Like `p`, but it
    /// plays next, before the playlist goes on, and leaves once played.
    pub(crate) fn enqueue(&mut self) {
        let b = &self.browser;
        let lib = &self.lib;
        let from_lib = |rows: Vec<usize>| -> Vec<Entry> {
            rows.into_iter().map(|i| Entry::from_item(&lib.items[i])).collect()
        };
        let mut step_down = false;
        let entries = match self.focus {
            Focus::Library(_) if self.main_tab == 2 => {
                step_down = true;
                self.selected_song_entry().into_iter().collect()
            }
            Focus::Library(_) if self.main_tab != 0 => return,
            Focus::Library(2) => match &self.visual {
                Some(v) => from_lib(v.rows(b.sel[2]).into_iter().filter_map(|r| b.tracks.get(r).copied()).collect()),
                None => {
                    step_down = true;
                    from_lib(b.tracks.get(b.sel[2]).copied().into_iter().collect())
                }
            },
            Focus::Library(_) => from_lib(b.tracks.clone()),
            Focus::Playlist if self.playlist_tab == 0 => {
                step_down = self.pl_visual.is_none();
                self.pl_rows().into_iter().filter_map(|i| self.playlist.entries.get(i)).cloned().collect()
            }
            Focus::Playlist if self.playlist_tab == 1 => {
                let Some(path) = self.selected_saved().map(|s| s.path.clone()) else { return };
                match self.read_saved(&path) {
                    Ok((entries, _)) => entries,
                    Err(e) => {
                        self.status = t!("Couldn't read the playlist: {e}", e = e);
                        return;
                    }
                }
            }
            _ => {
                self.status = t!("Nothing to play next here").into();
                return;
            }
        };
        // revamp-ui: "play next". The queue is no longer shown; it's what
        // plays before the rest goes on. These go after the ones marked
        // already, so marking tracks one after the other keeps their
        // order; ones marked already stay where they are.
        let total = entries.len();
        let first = entries.first().map(|e| e.title.clone());
        // `add` makes the first track "current" in an empty list; in the
        // queue only the track playing from it is.
        let current = self.play_queue.current;
        self.prefetch(&entries);
        let n = self.play_queue.add(entries);
        self.play_queue.current = current;
        self.status = match (total, n, first) {
            (0, _, _) => t!("Nothing to play next").into(),
            (1, 0, Some(t)) => t!("“{t}” is marked to play next already", t = t),
            (_, 0, _) => t!("All of them are marked to play next already").into(),
            (1, _, Some(t)) => t!("Plays next: “{t}”", t = t),
            (_, n, _) => t!("{n} tracks play next", n = n),
        };
        self.visual = None;
        self.pl_visual = None;
        if step_down {
            match self.focus {
                Focus::Library(_) if self.main_tab == 2 => {
                    move_table(&mut self.yt_state, self.yt_results.len(), 1)
                }
                Focus::Library(2) => self.browser.move_selection(&self.lib, 2, 1),
                _ => move_table(&mut self.playlist_state, self.playlist.len(), 1),
            }
        }
    }

    /// Enter on the Queue tab: play that one now. The queued track that
    /// was playing counts as played (it leaves); the rest keep their order.
    pub(crate) fn play_queued(&mut self, i: usize) {
        if i >= self.play_queue.len() {
            return;
        }
        if self.queue_playing() {
            if i == 0 {
                return self.toggle_play();
            }
            self.play_queue.entries.remove(0);
            let e = self.play_queue.entries.remove(i - 1);
            self.play_queue.entries.insert(0, e);
        } else {
            let e = self.play_queue.entries.remove(i);
            self.play_queue.entries.insert(0, e);
            self.resume_from = Some(std::mem::replace(&mut self.play_from, PlayFrom::Queue));
        }
        self.queue_state.select(Some(0));
        self.play_queued_first(true);
    }

    /// `␣ q c` / Clear: empty the queue. A queued track that's playing
    /// finishes first.
    pub(crate) fn clear_queue(&mut self) {
        let keep = self.queue_playing() as usize;
        let n = self.play_queue.len().saturating_sub(keep);
        if n == 0 {
            self.status = t!("The queue is already empty").into();
            return;
        }
        self.play_queue.entries.truncate(keep);
        self.queue_state.select((keep > 0).then_some(0));
        self.status = if n == 1 {
            t!("Cleared the queue (1 track)").to_string()
        } else {
            t!("Cleared the queue ({n} tracks)", n = n)
        };
    }
}
