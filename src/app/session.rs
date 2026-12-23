use crate::app::*;
use std::{path::PathBuf, time::Instant};

use crate::playlist::{Entry, Playlist};
use crate::config::settings::Settings;

impl App {
    pub(crate) fn settings(&self) -> Settings {
        Settings {
            music_dirs: self.music_dirs.clone(),
            theme: self.theme,
            album_sort: self.browser.album_sort,
            track_sort: self.browser.track_sort,
            track_desc: self.browser.track_desc,
            artist_mode: self.browser.mode,
            volume: self.volume,
            shuffle: self.shuffle,
            repeat: self.repeat,
            show_remaining: self.show_remaining,
            record_back_minutes: self.record_back_minutes,
            record_dir: self.record_dir.clone(),
            fade_out: self.fade_out,
            crossfade: self.crossfade,
            yt_clean_days: self.yt_clean_days,
            yt_profile: self.yt_profile.clone(),
            yt_recent: self.yt_recent.clone(),
            sc_user: self.sc_user.clone(),
            visualizer: self.vis.mode,
            bpm_column: self.bpm_column,
            lyrics: self.lyrics.on,
            glyphs: self.glyphs,
            language: crate::i18n::current(),
            eq_on: self.eq.on,
            eq_curve: self.eq.curve,
            eq_preset: self.eq.preset.clone(),
            eq_presets: self.eq.presets.clone(),
            larry_animation: self.larry_animation,
            radio_examples: self.radio_examples.clone(),
            yt_playlists_open: self.side.yt_playlists_open,
            sc_playlists_open: self.side.sc_playlists_open,
            check_updates: self.check_updates,
            update_checked: self.update_checked,
            update_latest: self.update_latest.clone(),
            update_told: self.update_told.clone(),
        }
    }

    /// Write the settings file if anything in it changed since last time.
    pub(crate) fn save_settings(&mut self) {
        let now = self.settings();
        if now == self.saved_settings {
            return;
        }
        match now.save(&self.settings_files) {
            Ok(()) => self.saved_settings = now,
            Err(e) => self.status = t!("Couldn't save settings: {e}", e = e),
        }
    }

    /// Where the session files go: next to the library database.
    pub(crate) fn session_dir(&self) -> PathBuf {
        self.db_path.parent().map_or_else(|| PathBuf::from("."), PathBuf::from)
    }

    /// The session as it is now.
    pub(crate) fn session(&self) -> crate::config::session::Session {
        let loaded = |e: Option<&Entry>| e.is_some_and(|e| Some(&e.path) == self.loaded.as_ref());
        // The position only means something if the playlist's track (or
        // the queued one playing) is the one in the player, not one
        // played from the library, say.
        let from_queue = self.queue_playing() && loaded(self.play_queue.entries.first());
        let in_player = from_queue || (!self.queue_playing() && loaded(self.playlist.current_entry()));
        crate::config::session::Session {
            playlist_name: self.playlist_name.clone(),
            current: self.playlist.current,
            position: if in_player { self.position } else { 0.0 },
            from_queue,
        }
    }

    /// Everything the session files hold, to tell when they need writing.
    pub(crate) fn session_now(&self) -> SessionState {
        let paths = |p: &Playlist| p.entries.iter().map(|e| e.path.clone()).collect();
        (paths(&self.playlist), paths(&self.play_queue), self.session())
    }

    /// Write the session files if anything in them changed.
    pub(crate) fn save_session(&mut self) {
        self.session_at = Instant::now();
        let now = self.session_now();
        if now == self.session_saved {
            return;
        }
        let playlist = (now.0 != self.session_saved.0).then_some(self.playlist.entries.as_slice());
        let queue = (now.1 != self.session_saved.1).then_some(self.play_queue.entries.as_slice());
        match crate::config::session::save(&self.session_dir(), &now.2, playlist, queue) {
            Ok(()) => self.session_saved = now,
            Err(e) => self.status = t!("Couldn't save the session: {e}", e = e),
        }
    }

    /// At startup: bring back the playlist and the queue as they were
    /// when tuinamp quit, with the track loaded at the same spot, paused.
    pub(crate) fn restore_session(&mut self) {
        let dir = self.session_dir();
        let s = crate::config::session::load(&dir);
        let mut missing = 0;
        // No files yet (first run) is just an empty playlist and queue.
        if let Ok((entries, m)) = self.read_saved(&crate::config::session::tracks_path(&dir)) {
            self.playlist.add(entries);
            missing += m;
        }
        if let Ok((entries, m)) = self.read_saved(&crate::config::session::queue_path(&dir)) {
            self.play_queue.add(entries);
            // `add` marks the first one current; in the queue only the
            // one playing from it is.
            self.play_queue.current = None;
            self.queue_state.select((!self.play_queue.is_empty()).then_some(0));
            missing += m;
        }
        // Still "from" its saved playlist, if that's still there. Its file
        // is what unsaved changes (the `*`) are measured against.
        if let Some(name) = s.playlist_name
            && let Ok(items) = crate::playlist::saved::read(&crate::playlist::saved::file_for(&self.playlists_dir, &name))
        {
            self.playlist_name = Some(name);
            self.playlist_saved = items.into_iter().map(|i| i.path).collect();
        }
        if let Some(c) = s.current.filter(|&c| c < self.playlist.len()) {
            self.playlist.current = Some(c);
        }
        self.playlist_state.select(self.playlist.current);
        // A queued track was playing: it's the one loaded again, and the
        // playlist takes over after it, as it would have.
        if s.from_queue && !self.play_queue.is_empty() {
            self.play_queue.current = Some(0);
            self.play_from = PlayFrom::Queue;
            self.resume_from = Some(PlayFrom::Playlist);
        }
        self.clean_yt_cache();
        if self.load_current(false)
            && s.position > 0.0
            && let Some(audio) = &self.audio
            && audio.seek(s.position).is_ok()
        {
            self.position = s.position;
        }
        if missing > 0 {
            self.status = if missing == 1 {
                t!("A track in the playlist or queue can't be found").to_string()
            } else {
                t!("{missing} tracks in the playlist or queue can't be found", missing = missing)
            };
        }
        // What's on disk now, so the first check doesn't rewrite it.
        self.session_saved = self.session_now();
    }
}
