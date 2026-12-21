use crate::app::*;
use crate::ui::widgets::*;
use crate::util::*;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use crate::playlist::{Entry, Playlist};
use crate::ui::settings_dialog::SettingsDialog;
use ratatui::crossterm::event::KeyCode;

/// A YouTube song as a playlist entry.
pub(crate) fn song_entry(song: &crate::online::Song) -> Entry {
    Entry {
        path: song.track.path(),
        title: song.title.clone(),
        artist: song.channel.clone(),
        album: String::new(),
        duration_ms: song.secs * 1000,
        bitrate: None,
        sample_rate: None,
    }
}

impl App {
    /// Every frame: take in search results, and play a song that was
    /// waiting to be fetched. True if anything came in (to redraw).
    pub(crate) fn poll_youtube(&mut self) -> bool {
        // Your playlists, the first time the Youtube tab shows.
        let ask = self.main_tab == 2 && !self.yt_lists_asked && !self.yt_profile.is_empty();
        if ask {
            self.load_yt_lists();
        }
        // The SoundCloud user's playlists, likewise.
        let ask_sc = self.main_tab == 2 && !self.sc_lists_asked && !self.sc_user.is_empty();
        if ask_sc {
            self.load_sc_lists();
        }
        // Which videos you've liked, once a run (and on `␣ y u`).
        if !self.yt_liked_asked && !self.yt_profile.is_empty() {
            self.yt_liked_asked = true;
            self.yt.liked(&self.yt_profile);
        }
        let events = self.yt.poll();
        let any = ask || ask_sc || !events.is_empty();
        for event in events {
            match event {
                crate::online::Event::Found { query, result } => {
                    // An older search finishing after a newer one started.
                    if query != self.yt_query {
                        continue;
                    }
                    self.yt_searching = false;
                    self.yt_failed = result.as_ref().err().cloned();
                    // Its songs came in one by one: they're shown already.
                    let streamed = self.yt_loading.take().is_some();
                    match result {
                        Ok(songs) => {
                            self.status = match (songs.len(), self.open_list_title()) {
                                (0, Some(list)) => t!("Nothing playable in “{list}”", list = list),
                                (n, Some(list)) => t!("{n} songs in “{list}”", n = n, list = list),
                                (0, None) => t!("Nothing found for “{query}”", query = query),
                                (n, None) => t!("{n} results for “{query}”", n = n, query = query),
                            };
                            if !streamed {
                                self.yt_state.select(None);
                                *self.yt_state.offset_mut() = 0;
                            }
                            // Liked videos, just loaded: the newest likes.
                            if self.yt_open.as_deref() == Some("LL")
                                && let Some(liked) = &mut self.yt_liked
                            {
                                liked.extend(songs.iter().map(|s| s.track.id.clone()));
                            }
                            self.yt_all = songs;
                            self.filter_yt_songs();
                            if self.yt_play_found.take().is_some() {
                                self.play_song();
                            }
                        }
                        Err(e) if self.yt_play_found.take().is_some() => {
                            self.status = t!("Can't play that link: {e}", e = e)
                        }
                        Err(e) if self.yt_open.is_some() => {
                            self.clear_yt_results();
                            self.status = t!("Couldn't load the list: {e}", e = e)
                        }
                        Err(e) => self.status = t!("{source} search failed: {e}", source = self.yt_query_source.name(), e = e),
                    }
                }
                crate::online::Event::More { query, songs, done, of } => {
                    if query != self.yt_query {
                        continue;
                    }
                    self.yt_loading = Some((done, of));
                    if let Some(list) = self.open_list_title() {
                        self.status = t!("Loading “{title}”… {done}/{of}", title = list, done = done, of = of);
                    }
                    if !songs.is_empty() {
                        self.yt_all.extend(songs);
                        self.filter_yt_songs();
                    }
                }
                crate::online::Event::ScLists { user, result } => {
                    // Asked for a user changed since.
                    if user != self.sc_user {
                        continue;
                    }
                    self.sc_lists_loading = false;
                    let mut lists = vec![crate::online::soundcloud::likes(&self.sc_user)];
                    match result {
                        Ok(sets) => lists.extend(sets),
                        Err(e) => {
                            self.status = t!("Couldn't load {user}'s SoundCloud playlists: {e}", user = self.sc_user, e = e);
                            self.sc_lists_error = Some(e);
                        }
                    }
                    self.sc_lists = lists;
                }
                crate::online::Event::Lists { profile, result } => {
                    // Asked with a profile changed since.
                    if profile != self.yt_profile {
                        continue;
                    }
                    self.yt_lists_loading = false;
                    let mut lists = crate::online::youtube::fixed_lists();
                    match result {
                        Ok(mine) => {
                            // The playlist shown isn't among these (another
                            // account's, or deleted): it goes too.
                            if let Some(open) = &self.yt_open
                                && self.yt_query_source == crate::online::Source::Youtube
                                && !mine.iter().any(|l| &l.id == open)
                                && !lists.iter().any(|l| &l.id == open)
                            {
                                self.close_yt_list();
                            }
                            lists.extend(mine);
                        }
                        Err(e) => self.yt_lists_error = Some(e),
                    }
                    self.yt_lists_all = lists;
                }
                crate::online::Event::FoundLists { query, result } => {
                    if !self.yt_query_lists || query != self.yt_query || self.yt_open.is_some() {
                        continue;
                    }
                    self.yt_searching = false;
                    self.yt_failed = result.as_ref().err().cloned();
                    match result {
                        Ok(lists) => {
                            self.status = if lists.is_empty() {
                                t!("No playlists found for “{query}”", query = query)
                            } else {
                                t!("{n} playlists for “{query}”", n = lists.len(), query = query)
                            };
                            self.yt_state.select((!lists.is_empty()).then_some(0));
                            *self.yt_state.offset_mut() = 0;
                            self.yt_found = lists;
                        }
                        Err(e) => self.status = t!("{source} search failed: {e}", source = "YouTube", e = e),
                    }
                }
                crate::online::Event::Liked { profile, result } => {
                    if profile != self.yt_profile {
                        continue;
                    }
                    match result {
                        Ok(ids) => self.yt_liked = Some(ids),
                        // Keep last run's, if any: the heart may be a bit
                        // behind rather than gone.
                        Err(e) if self.yt_liked.is_none() => {
                            self.status = t!("Couldn't load your liked videos: {e}", e = e)
                        }
                        Err(_) => {}
                    }
                }
                crate::online::Event::Fetched { track, result } => match result {
                    // The waveform couldn't be read while the file wasn't
                    // there: try again now that it is.
                    Ok(()) => {
                        let path = track.path();
                        if self.wave_failed.as_ref() == Some(&path) {
                            self.wave_failed = None;
                        }
                        self.bpm_failed.remove(&path);
                    }
                    Err(e) => self.status = t!("Couldn't fetch a {source} song: {e}", source = track.source.name(), e = e),
                },
                crate::online::Event::Named { track, title, channel } => {
                    if let Some(d) = &mut self.settings_dialog
                        && let Some(list) = &mut d.yt_cache
                        && let Some(song) = list.iter_mut().find(|s| s.track == track)
                    {
                        song.title = title;
                        song.channel = channel;
                    }
                }
            }
        }
        self.tick_yt_stream();
        any
    }

    /// Every frame, for the song streaming as it downloads: hand it to the
    /// player once enough is decoded to play without stuttering, and say
    /// if it fails.
    pub(crate) fn tick_yt_stream(&mut self) {
        let Some(y) = &mut self.yt_stream else { return };
        if let Some(e) = y.stream.error() {
            // Once: the stream goes. If it was playing, the song ends there
            // and the next track plays.
            let source = crate::online::track_of(&y.path).map_or("yt-dlp", |t| t.source.name());
            self.status = t!("{source}: {e}", source = source, e = e);
            self.yt_stream = None;
            return;
        }
        if y.attached || !y.stream.ready() {
            return;
        }
        let (Some(audio), Some(src)) = (&self.audio, y.stream.source()) else { return };
        audio.load_song(src);
        if y.start {
            audio.play();
        }
        y.attached = true;
        self.playing = y.start;
        self.loaded = Some(y.path.clone());
        self.status.clear();
    }

    /// Start downloading the online songs among `entries`, so they're
    /// ready by the time they play.
    pub(crate) fn prefetch(&mut self, entries: &[Entry]) {
        for e in entries {
            if let Some(track) = crate::online::track_of(&e.path) {
                crate::online::touch(&e.path, &e.title, &e.artist);
                self.yt.fetch(&track);
            }
        }
    }

    /// The result selected in the Youtube tab, as a playlist entry.
    pub(crate) fn selected_song_entry(&self) -> Option<Entry> {
        self.yt_results.get(self.yt_state.selected()?).map(song_entry)
    }

    /// The online songs that mustn't be deleted from the cache: the one
    /// loaded (or streaming), and those downloading.
    pub(crate) fn yt_in_use(&self) -> HashSet<crate::online::TrackId> {
        let loaded = [self.loaded.as_ref(), self.yt_stream.as_ref().map(|y| &y.path)];
        let mut tracks: HashSet<_> = loaded.into_iter().flatten().filter_map(|p| crate::online::track_of(p)).collect();
        tracks.extend(self.yt.fetching());
        if let Some(e) = self.queue().current_entry()
            && let Some(track) = crate::online::track_of(&e.path)
        {
            tracks.insert(track);
        }
        tracks
    }

    /// What's in the YouTube cache, for Settings. Songs fetched before
    /// their titles were kept (no `.info`) get theirs from the playlist,
    /// the queue or a saved playlist that has them, and keep it. (The
    /// rest are looked up with yt-dlp, see `Online::name`.)
    pub(crate) fn read_yt_cache(&self) -> Vec<crate::online::Cached> {
        let mut songs = crate::online::cached();
        if songs.iter().all(|s| !s.title.is_empty()) {
            return songs;
        }
        let mut known: HashMap<PathBuf, Entry> = HashMap::new();
        let saved = self.saved.iter().filter_map(|l| self.read_saved(&l.path).ok()).flat_map(|(e, _)| e);
        let open = self.playlist.entries.iter().chain(&self.play_queue.entries).cloned();
        for e in open.chain(saved) {
            if crate::online::is_online(&e.path) && !e.title.is_empty() {
                known.entry(e.path.clone()).or_insert(e);
            }
        }
        for song in songs.iter_mut().filter(|s| s.title.is_empty()) {
            if let Some(e) = known.get(&song.track.path()) {
                crate::online::remember(&e.path, &e.title, &e.artist);
                song.title = e.title.clone();
                song.channel = e.artist.clone();
            }
        }
        songs
    }

    /// At startup: delete the cached online songs not played in
    /// `yt_clean_days` days.
    pub(crate) fn clean_yt_cache(&mut self) {
        let (n, bytes) = crate::online::clean(self.yt_clean_days, &self.yt_in_use());
        if n > 0 {
            let days = self.yt_clean_days;
            let size = crate::online::size(bytes);
            self.status = if n == 1 {
                t!("Cleaned up a downloaded song not played in {days} days ({size})", days = days, size = size)
            } else {
                t!("Cleaned up {n} downloaded songs not played in {days} days ({size})", n = n, days = days, size = size)
            };
        }
    }

    /// `-` / `+` on "Clean up": step through `crate::config::settings::CLEAN_DAYS`.
    pub(crate) fn change_clean_days(&mut self, delta: isize) {
        let steps = crate::config::settings::CLEAN_DAYS;
        let at = steps.iter().position(|&d| d >= self.yt_clean_days).unwrap_or(steps.len() - 1) as isize;
        self.yt_clean_days = steps[(at + delta).clamp(0, steps.len() as isize - 1) as usize];
        self.status = match self.yt_clean_days {
            0 => t!("Downloaded songs stay in the cache until you delete them").into(),
            _ => t!("Downloaded songs {when} are deleted at startup", when = crate::ui::settings_dialog::clean_days(self.yt_clean_days)),
        };
    }

    /// `d` on a cached song in Settings: delete it.
    pub(crate) fn delete_cached(&mut self) {
        let in_use = self.yt_in_use();
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(song) = d.yt_selected().cloned() else { return };
        if in_use.contains(&song.track) {
            d.error = Some(t!("That one is playing; it stays").into());
            return;
        }
        match crate::online::remove(&song.track) {
            Ok(()) => {
                let name = if song.title.is_empty() { song.track.id.clone() } else { song.title.clone() };
                self.status = t!("Deleted “{name}” from the cache ({size})", name = name, size = crate::online::size(song.bytes));
                if let Some(list) = &mut d.yt_cache {
                    list.retain(|s| s.track != song.track);
                }
                d.move_yt(0);
            }
            Err(e) => d.error = Some(t!("Can't delete it: {e}", e = e)),
        }
    }

    /// `y` after `D`: empty the cache, but for what's in use.
    pub(crate) fn clear_yt_cache(&mut self) {
        let in_use = self.yt_in_use();
        let Some(d) = &mut self.settings_dialog else { return };
        d.confirm_clear = false;
        let (mut n, mut bytes) = (0, 0);
        for song in d.yt_cache.take().unwrap_or_default() {
            if !in_use.contains(&song.track) && crate::online::remove(&song.track).is_ok() {
                n += 1;
                bytes += song.bytes;
            }
        }
        d.yt_row = crate::ui::settings_dialog::CLEAN;
        d.yt_top = 0;
        let size = crate::online::size(bytes);
        self.status = if n == 1 {
            t!("Deleted a song from the cache ({size})", size = size)
        } else {
            t!("Deleted {n} songs from the cache ({size})", n = n, size = size)
        };
    }

    /// Ask for your playlists (again), with the profile.
    pub(crate) fn load_yt_lists(&mut self) {
        self.yt_lists_asked = true;
        if self.yt_profile.is_empty() {
            return;
        }
        self.yt_lists_loading = true;
        self.yt_lists_error = None;
        self.yt.lists(&self.yt_profile);
    }

    /// The profile changed: start My YouTube over.
    pub(crate) fn reset_yt_lists(&mut self) {
        self.yt_lists_all = if self.yt_profile.is_empty() { Vec::new() } else { crate::online::youtube::fixed_lists() };
        self.yt_lists_asked = false;
        self.yt_lists_loading = false;
        self.yt_lists_error = None;
    }

    /// The title of the list the results come from, if they do.
    pub(crate) fn open_list_title(&self) -> Option<String> {
        let id = self.yt_open.as_ref()?;
        let list = self.yt_lists_all.iter().chain(&self.sc_lists).chain(&self.yt_found).find(|l| &l.id == id);
        Some(list.map_or_else(|| id.clone(), |l| l.title.clone()))
    }

    /// Show one of your lists' songs in the results.
    pub(crate) fn open_list(&mut self, list: crate::online::youtube::List) {
        self.yt_typing = false;
        self.yt_play_found = None;
        self.yt_open = Some(list.id.clone());
        // Like a search's, so an older search or list coming in late is
        // told apart.
        self.yt_query = format!("list:{}", list.id);
        self.yt_query_source = list.source;
        self.yt_searching = true;
        self.clear_yt_results();
        self.status = t!("Loading “{title}”…", title = list.title);
        match list.source {
            crate::online::Source::Youtube => self.yt.open_list(&self.yt_profile, &self.yt_query, &list.id),
            crate::online::Source::Soundcloud => self.yt.open_sc_list(&self.yt_profile, &self.yt_query, &list.id),
        }
    }

    /// One of the lists in the sidebar (YouTube's or SoundCloud's), by id.
    pub(crate) fn find_list(&self, id: &str) -> Option<crate::online::List> {
        self.yt_lists_all.iter().chain(&self.sc_lists).find(|l| l.id == id).cloned()
    }

    /// Ask for the SoundCloud user's playlists (again).
    pub(crate) fn load_sc_lists(&mut self) {
        self.sc_lists_asked = true;
        if self.sc_user.is_empty() {
            return;
        }
        self.sc_lists_loading = true;
        self.sc_lists_error = None;
        self.yt.sc_lists(&self.yt_profile, &self.sc_user);
    }

    /// Enter in Settings → Online's SoundCloud field.
    pub(crate) fn set_sc_user(&mut self) {
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(field) = &d.adding else { return };
        let user = match crate::online::soundcloud::check_user(&field.text) {
            Ok(u) => u,
            Err(e) => return d.error = Some(e),
        };
        d.adding = None;
        d.error = None;
        self.use_sc_user(user);
    }

    /// Show `user`'s SoundCloud likes and playlists (empty: none).
    pub(crate) fn use_sc_user(&mut self, user: String) {
        if user == self.sc_user {
            return;
        }
        self.sc_user = user;
        self.sc_lists = if self.sc_user.is_empty() { Vec::new() } else { vec![crate::online::soundcloud::likes(&self.sc_user)] };
        self.sc_lists_asked = false;
        self.sc_lists_loading = false;
        self.sc_lists_error = None;
        // The list shown was the other user's.
        if self.yt_open.is_some() && self.yt_query_source == crate::online::Source::Soundcloud {
            self.close_yt_list();
        }
        self.status = if self.sc_user.is_empty() {
            t!("No SoundCloud user").into()
        } else {
            self.load_sc_lists();
            t!("SoundCloud user: {user} · their likes and playlists are under Online in the sidebar", user = self.sc_user)
        };
    }

    /// Enter on the SoundCloud user in the sidebar: type another, without
    /// the rest of Settings.
    pub(crate) fn quick_sc_user(&mut self) {
        let mut d = SettingsDialog::new(self.theme);
        d.show(crate::ui::settings_dialog::YOUTUBE);
        d.yt_row = crate::ui::settings_dialog::SC_USER;
        d.adding = Some(Field::new(&self.sc_user));
        d.quick = true;
        self.settings_dialog = Some(d);
    }

    /// Enter in Settings → YouTube's profile field.
    pub(crate) fn set_yt_profile(&mut self) {
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(field) = &d.adding else { return };
        let profile = match crate::online::youtube::check_profile(&field.text) {
            Ok(p) => p,
            Err(e) => return d.error = Some(e),
        };
        d.adding = None;
        self.use_yt_profile(profile);
    }

    /// Sign in to My YouTube with `profile` (empty: none). The one used
    /// until now goes first in the ones `P` switches between.
    pub(crate) fn use_yt_profile(&mut self, profile: String) {
        let profile = crate::online::youtube::pin_profile(&profile, &crate::online::youtube::browser_profiles());
        let old = std::mem::replace(&mut self.yt_profile, profile);
        if !old.is_empty() && old != self.yt_profile {
            self.yt_recent.retain(|p| *p != old);
            self.yt_recent.insert(0, old.clone());
        }
        self.yt_recent.retain(|p| *p != self.yt_profile);
        self.yt_recent.truncate(crate::config::settings::RECENT_PROFILES);
        self.profile_changed(old);
    }

    /// `␣ y n`: the next of the profiles used, round and round.
    pub(crate) fn next_yt_profile(&mut self) {
        if self.yt_recent.is_empty() {
            self.status = "Only one YouTube profile so far: choose another with ␣ y p \
                           and ␣ y n switches between them"
                .into();
            return;
        }
        let next = self.yt_recent.remove(0);
        let old = std::mem::replace(&mut self.yt_profile, next);
        if !old.is_empty() {
            self.yt_recent.push(old.clone());
        }
        self.profile_changed(old);
    }

    /// After the profile changed from `old`: start My YouTube over, and
    /// say so.
    pub(crate) fn profile_changed(&mut self, old: String) {
        self.yt_profile_label = crate::online::youtube::profile_label(&self.yt_profile, &crate::online::youtube::browser_profiles());
        self.status = if self.yt_profile.is_empty() {
            t!("No YouTube profile: My YouTube stays empty").into()
        } else if self.yt_recent.is_empty() {
            t!("YouTube profile: {profile} · your lists are under Online in the sidebar (g y)", profile = self.yt_profile_label)
        } else {
            let n = self.yt_recent.len() + 1;
            t!("YouTube profile: {profile} · ␣ y n switches ({n} profiles)", profile = self.yt_profile_label, n = n)
        };
        if old == self.yt_profile {
            return;
        }
        self.reset_yt_lists();
        // The list shown was the other account's.
        if self.yt_open.is_some() {
            self.close_yt_list();
        }
    }

    /// Empty the results of the list shown from My YouTube.
    pub(crate) fn close_yt_list(&mut self) {
        self.yt.stop_loading();
        self.yt_loading = None;
        self.yt_open = None;
        self.clear_yt_results();
        self.yt_query.clear();
        self.yt_searching = false;
        self.yt_failed = None;
    }

    /// The playlists a search found are shown (no list open).
    pub(crate) fn yt_showing_found(&self) -> bool {
        self.yt_open.is_none() && self.yt_query_lists
    }

    /// Enter on a playlist a search found: its songs, like one of yours.
    /// Esc comes back to the playlists (see `back_to_found`).
    pub(crate) fn open_found(&mut self) {
        let Some(i) = self.yt_state.selected() else { return };
        let Some(list) = self.yt_found.get(i).cloned() else { return };
        self.yt_found_sel = Some(i);
        // Opened with the profile, if there's one, like your own lists
        // (signed out is enough for a public one).
        let query = std::mem::take(&mut self.yt_query);
        self.open_list(list);
        self.yt_found_query = query;
    }

    /// Esc on the songs of a playlist a search found: back to the
    /// playlists, the same one picked. False if that's not where they
    /// came from.
    pub(crate) fn back_to_found(&mut self) -> bool {
        let Some(sel) = self.yt_found_sel else { return false };
        if self.yt_open.is_none() || self.yt_found.is_empty() {
            return false;
        }
        self.yt_open = None;
        self.clear_yt_results();
        self.yt_searching = false;
        self.yt_failed = None;
        self.yt_query = std::mem::take(&mut self.yt_found_query);
        self.yt_query_source = crate::online::Source::Youtube;
        self.yt_query_lists = true;
        self.yt_found_sel = None;
        self.yt_state.select(Some(sel));
        self.status = t!("{n} playlists for “{query}”", n = self.yt_found.len(), query = self.yt_query);
        true
    }

    /// No results (and no filter on them).
    pub(crate) fn clear_yt_results(&mut self) {
        self.yt_loading = None;
        self.yt_all.clear();
        self.yt_results.clear();
        self.yt_filter.clear();
        self.yt_state.select(None);
    }

    /// Show the songs matching the filter, keeping the same one selected
    /// if it's still there.
    pub(crate) fn filter_yt_songs(&mut self) {
        let sel = self.yt_state.selected().and_then(|i| self.yt_results.get(i)).map(|s| s.track.clone());
        let words = filter_words(&self.yt_filter);
        self.yt_results = self
            .yt_all
            .iter()
            .filter(|s| matches_words(&words, &format!("{} {}", s.title, s.channel)))
            .cloned()
            .collect();
        let at = sel.and_then(|t| self.yt_results.iter().position(|s| s.track == t)).unwrap_or(0);
        self.yt_state.select((!self.yt_results.is_empty()).then_some(at));
    }

    /// `/` in the Youtube tab: on an open list's songs, filter them;
    /// otherwise search YouTube.
    pub(crate) fn start_yt_filter(&mut self) {
        if self.yt_open.is_some() && !self.yt_searching {
            self.yt_filtering = true;
        } else {
            self.start_yt_search();
        }
    }

    /// Keys while typing a Youtube tab filter: it filters as you type,
    /// Enter keeps it, Esc clears it.
    pub(crate) fn on_yt_filter_key(&mut self, code: KeyCode) {
        if !self.yt_filtering {
            return;
        }
        let filter = &mut self.yt_filter;
        match code {
            KeyCode::Enter => self.yt_filtering = false,
            KeyCode::Esc => {
                self.yt_filtering = false;
                filter.clear();
            }
            KeyCode::Backspace => {
                filter.pop();
            }
            KeyCode::Char(c) => filter.push(c),
            _ => return,
        }
        self.filter_yt_songs();
    }

    /// Esc in the Youtube tab: drop the focused pane's filter.
    /// Then, with no filter, back to the playlists a search found, if
    /// the list came from there.
    pub(crate) fn clear_yt_filter(&mut self) {
        if !self.yt_filter.is_empty() {
            self.yt_filter.clear();
            self.filter_yt_songs();
        } else {
            self.back_to_found();
        }
    }

    /// `␣ y p`: the profile picker straight away, without the rest of
    /// Settings: it closes once a profile is chosen.
    pub(crate) fn quick_yt_profile(&mut self) {
        let mut d = SettingsDialog::new(self.theme);
        d.show(crate::ui::settings_dialog::YOUTUBE);
        d.picker = Some(crate::ui::settings_dialog::ProfilePicker::new(&self.yt_profile));
        d.quick = true;
        self.settings_dialog = Some(d);
    }

    /// The Settings dialog opened by `␣ y p` is done with: close it.
    pub(crate) fn end_quick_settings(&mut self) {
        if self.settings_dialog.as_ref().is_some_and(|d| d.quick && d.picker.is_none() && d.adding.is_none()) {
            self.settings_dialog = None;
        }
    }

    /// `␣ y u`: load My YouTube's lists again, from any tab.
    pub(crate) fn reload_yt_lists(&mut self) {
        if self.yt_profile.is_empty() {
            self.status = t!("No YouTube profile: ␣ y p chooses one").into();
            return;
        }
        self.load_yt_lists();
        self.yt_liked_asked = false;
        self.status = t!("Loading your YouTube lists again…").into();
    }

    /// Enter in the profile picker.
    pub(crate) fn choose_yt_profile(&mut self) {
        use crate::ui::settings_dialog::Pick;
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(picker) = d.picker.take() else { return };
        match picker.pick(picker.row) {
            Pick::Found(i) => self.use_yt_profile(picker.found[i].profile.clone()),
            Pick::File => {
                let start = if self.yt_profile.contains('/') && !self.yt_profile.contains(':') {
                    crate::ui::settings_dialog::shown_profile(&self.yt_profile)
                } else {
                    "~/".into()
                };
                d.adding = Some(Field::new(&start));
            }
            Pick::Type => d.adding = Some(Field::new(&crate::ui::settings_dialog::shown_profile(&self.yt_profile))),
            Pick::None => self.use_yt_profile(String::new()),
        }
    }

    /// `/` in the Youtube tab: type a search.
    pub(crate) fn start_yt_search(&mut self) {
        self.main_tab = 2;
        self.focus = Focus::Library(self.last_lib_pane);
        self.yt_typing = true;
        // A new search, like vim's `/`; Esc keeps the old one.
        self.yt_input.clear();
    }

    pub(crate) fn on_yt_search_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Enter => {
                self.yt_typing = false;
                let q = self.yt_input.trim().to_string();
                if q.is_empty() {
                    return;
                }
                if let Some(link) = crate::online::song_link(&q) {
                    return self.play_link(link);
                }
                self.yt_play_found = None;
                self.yt_open = None;
                self.yt_filter.clear();
                self.yt_query = q;
                self.yt_searching = true;
                self.yt_found.clear();
                self.yt_found_sel = None;
                self.clear_yt_results();
                self.yt_query_source = self.yt_search_source;
                self.yt_query_lists = self.yt_search_lists;
                if self.yt_search_lists {
                    self.status = t!("Searching YouTube's playlists for “{query}”…", query = self.yt_query);
                    self.yt.search_lists(&self.yt_query);
                } else {
                    let source = self.yt_search_source;
                    self.status = t!("Searching {source} for “{query}”…", source = source.name(), query = self.yt_query);
                    self.yt.search(source, &self.yt_query);
                }
            }
            KeyCode::Tab => (self.yt_search_source, self.yt_search_lists) = self.next_search(),
            KeyCode::Esc => self.yt_typing = false,
            KeyCode::Backspace => {
                self.yt_input.pop();
            }
            KeyCode::Char(c) => self.yt_input.push(c),
            _ => {}
        }
    }

    /// What `Tab` while typing a search switches to: YouTube's songs,
    /// then its playlists, then SoundCloud's songs (it has no playlist
    /// search), and round again.
    pub(crate) fn next_search(&self) -> (crate::online::Source, bool) {
        use crate::online::Source;
        match (self.yt_search_source, self.yt_search_lists) {
            (Source::Youtube, false) => (Source::Youtube, true),
            (Source::Youtube, true) => (Source::Soundcloud, false),
            (Source::Soundcloud, _) => (Source::Youtube, false),
        }
    }

    /// Play a link to a song: look it up (its title and length; a YouTube
    /// video starts downloading meanwhile), show it in the Youtube tab as
    /// the only result, and play it once it's in.
    pub(crate) fn play_link(&mut self, link: crate::online::SongLink) {
        self.main_tab = 2;
        self.focus = Focus::Library(self.last_lib_pane);
        self.yt_typing = false;
        self.yt_filtering = false;
        self.yt_open = None;
        self.yt_filter.clear();
        self.yt_query = link.url.clone();
        self.yt_query_source = link.source;
        self.yt_query_lists = false;
        self.yt_searching = true;
        self.yt_play_found = Some(self.yt_query.clone());
        self.status = t!("Looking up the {source} link…", source = link.source.name());
        // A SoundCloud link names its page: which song it is (so what to
        // fetch) is known once it's looked up.
        if let Some(track) = &link.track {
            self.yt.fetch(track);
        }
        self.yt.lookup(&self.yt_query, &link);
    }

    /// Ctrl+v: play the YouTube link on the clipboard.
    pub(crate) fn play_clipboard(&mut self) {
        match crate::system::clipboard::paste() {
            Ok(text) => match crate::online::song_link(&text) {
                Some(link) => self.play_link(link),
                None => self.status = t!("There's no YouTube or SoundCloud link on the clipboard").into(),
            },
            Err(e) => self.status = t!("Clipboard: {e}", e = e),
        }
    }

    /// `y`: copy the YouTube link of the selected song (a result, a
    /// playlist or queue row), or of the playing one from the Player.
    pub(crate) fn copy_link(&mut self) {
        let (path, title) = match self.focus {
            Focus::Library(_) if self.main_tab == 2 => match self.yt_state.selected().and_then(|i| self.yt_results.get(i)) {
                // A result knows its page.
                Some(song) => {
                    let (url, title) = (song.url.clone(), song.title.clone());
                    return self.copy(&url, title);
                }
                None => return self.status = t!("Nothing to copy").into(),
            },
            Focus::Playlist if self.playlist_tab != 1 => {
                let (list, sel) = if self.playlist_tab == 0 {
                    (&self.playlist, self.playlist_state.selected())
                } else {
                    (&self.play_queue, self.queue_state.selected())
                };
                match sel.and_then(|i| list.entries.get(i)) {
                    Some(e) => (e.path.clone(), e.title.clone()),
                    None => return self.status = t!("Nothing to copy").into(),
                }
            }
            _ => match self.queue().current_entry() {
                Some(e) if self.radio_resume.is_none() => (e.path.clone(), e.title.clone()),
                _ => return self.status = t!("Nothing to copy").into(),
            },
        };
        let Some(link) = crate::online::link_of(&path) else {
            return self.status = t!("That's a file of your own: it has no link").into();
        };
        self.copy(&link, title);
    }

    /// Copy `link`, the link to the song `title`.
    fn copy(&mut self, link: &str, title: String) {
        self.status = match crate::system::clipboard::copy(link) {
            Ok(_) if title.is_empty() => t!("Copied its link").into(),
            Ok(_) => t!("Copied the link to “{title}”", title = title),
            Err(e) => t!("Clipboard: {e}", e = e),
        };
    }

    /// Enter on a result: play it now, like a track from the library
    /// (it stops after it; the playlist doesn't follow on).
    /// Enter on a result: play it. On one of your lists' songs, the rest
    /// of the list (the songs shown, if filtered) follows, like the
    /// Tracks pane; a search's result plays alone.
    pub(crate) fn play_song(&mut self) {
        let Some(entry) = self.selected_song_entry() else { return };
        if self.loaded.as_ref() == Some(&entry.path) {
            return self.toggle_play();
        }
        let mut q = Playlist::default();
        if self.yt_open.is_some() {
            self.yt_results.iter().for_each(crate::online::remember_song);
            q.add(self.yt_results.iter().map(song_entry));
            q.current = self.yt_state.selected().filter(|&i| i < q.len());
        } else {
            if let Some(song) = self.yt_state.selected().and_then(|i| self.yt_results.get(i)) {
                crate::online::remember_song(song);
            }
            q.add([entry]);
        }
        self.library_order = q.entries.iter().map(|e| e.path.clone()).collect();
        self.play_from = PlayFrom::Library(q);
        self.mix_library();
        self.load_current(true);
    }

    /// `p` on a result: add it to the playlist (and start fetching it),
    /// then step down, like `p` in the Tracks pane.
    pub(crate) fn add_song(&mut self) {
        let Some(entry) = self.selected_song_entry() else {
            self.status = t!("Nothing to add").into();
            return;
        };
        let title = entry.title.clone();
        if let Some(song) = self.yt_state.selected().and_then(|i| self.yt_results.get(i)) {
            crate::online::remember_song(song);
        }
        self.prefetch(std::slice::from_ref(&entry));
        self.status = if self.playlist.add([entry]) == 1 {
            t!("Added “{title}”", title = title)
        } else {
            t!("“{title}” is already in the playlist", title = title)
        };
        if self.playlist_state.selected().is_none() {
            self.playlist_state.select(self.playlist.current);
        }
        move_table(&mut self.yt_state, self.yt_results.len(), 1);
    }
}
