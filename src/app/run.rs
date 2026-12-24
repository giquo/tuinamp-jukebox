use crate::app::*;
use crate::util::*;
use std::{sync::mpsc::TryRecvError, time::Instant};

use color_eyre::Result;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{self, Event, KeyEventKind},
};

impl App {
    pub(crate) fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        match crate::system::remote::Server::start() {
            Ok(server) => {
                self.remote = Some(server);
                // Only the first tuinamp registers, so media keys go to it.
                #[cfg(any(target_os = "linux", windows))]
                {
                    self.mpris = crate::system::mpris::Mpris::start();
                }
            }
            Err(e) => self.status = t!("Media keys off: {e}", e = e),
        }
        self.start_update_check();
        // Keys, media keys and background work are looked at every tick,
        // but the screen is only drawn when something may have changed:
        // a key (or mouse, paste, resize), a command, background work
        // underway or just finished, or something on it that moves (see
        // `animating`). Paused with nothing going on, that's once a second.
        let mut dirty = true;
        let mut was_busy = false;
        let mut drawn_at = Instant::now();
        while !self.quit {
            if dirty || self.animating || drawn_at.elapsed() >= IDLE_REDRAW {
                terminal.draw(|f| {
                    self.draw(f);
                    if let Some(g) = &self.graphics {
                        g.drop_gone(f.buffer_mut());
                    }
                })?;
                drawn_at = Instant::now();
            }
            // Wait for a key, but at most one tick, so the animation keeps going.
            dirty = event::poll(TICK)?;
            if dirty {
                match event::read()? {
                    Event::Key(key) if key.kind == KeyEventKind::Press => self.on_key(key),
                    Event::Mouse(m) => self.on_mouse(m),
                    Event::Paste(text) => self.on_paste(&text),
                    Event::Resize(..) => crate::ui::art::refresh_graphics(&mut self.graphics),
                    _ => {}
                }
                self.save_settings();
            }
            // Once more after the work ends, to show how it ended.
            let busy = self.busy();
            dirty |= busy || was_busy;
            was_busy = busy;
            dirty |= self.poll_remote();
            self.poll_scan();
            self.tick_playback();
            self.tick_radio();
            dirty |= self.poll_youtube();
            self.sync_cover();
            dirty |= self.album_art.poll();
            dirty |= self.thumbs.poll();
            self.sync_waveform();
            dirty |= self.sync_lyrics();
            dirty |= self.lyrics_dialog.as_mut().is_some_and(|d| d.poll());
            dirty |= self.sync_bpm_column();
            self.poll_tag_save();
            dirty |= self.poll_update();
            self.sync_notification();
            self.trim_memory();
            #[cfg(any(target_os = "linux", windows))]
            self.sync_mpris();
            // Every few seconds too, not just on quit: closing the
            // terminal window kills tuinamp without letting it finish.
            if self.session_at.elapsed() >= SESSION_EVERY {
                self.save_session();
            }
        }
        // Finishes a recording's file.
        self.stop_radio();
        self.save_session();
        if self.termux && self.notified.is_some() {
            crate::system::remote::remove_notification();
        }
        Ok(())
    }

    /// Carry out what `tuinamp ctl` and the desktop (media keys) asked for.
    /// Background work whose progress or result shows on screen, or
    /// playback, whose position does.
    pub(crate) fn busy(&self) -> bool {
        self.playing
            || self.scan_rx.is_some()
            || self.cover_rx.is_some()
            || self.album_art.busy()
            || self.wave_job.is_some()
            || self.lyrics.job.is_some()
            || self.lyrics_dialog.as_ref().is_some_and(|d| d.job.is_some())
            || self.live.is_some()
            || self.yt_stream.is_some()
            || self.yt_searching
            || self.yt.busy()
            || self.tag_edit.is_some()
    }

    /// Returns whether there were any commands.
    pub(crate) fn poll_remote(&mut self) -> bool {
        let cmds = self.remote.as_ref().map(|s| s.poll()).unwrap_or_default();
        #[cfg(any(target_os = "linux", windows))]
        let cmds = {
            let mut cmds = cmds;
            if let Some(m) = &self.mpris {
                cmds.extend(m.poll());
            }
            cmds
        };
        let any = !cmds.is_empty();
        for cmd in cmds {
            self.run_cmd(cmd);
        }
        any
    }

    pub(crate) fn run_cmd(&mut self, cmd: crate::system::remote::Cmd) {
        use crate::system::remote::Cmd;
        match cmd {
            Cmd::PlayPause => self.toggle_play(),
            Cmd::Play if !self.playing => self.toggle_play(),
            Cmd::Pause if self.playing => self.toggle_play(),
            Cmd::Play | Cmd::Pause => {}
            Cmd::Stop => self.stop(),
            Cmd::Next => self.step(true),
            Cmd::Prev => self.step(false),
            Cmd::SeekBy(secs) => self.seek_by(secs),
            Cmd::SeekTo(secs) => self.seek_by(secs - self.position),
            Cmd::Volume(v) => {
                self.volume = v.min(100);
                self.muted = false;
                self.apply_volume();
            }
            Cmd::Quit => self.quit = true,
        }
    }

    /// Keep the desktop's media controls showing the current track and
    /// play state. Also resent after a seek, so its progress bar follows.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) fn sync_mpris(&mut self) {
        // Taken out while we look at the queue (which borrows `self`),
        // and put back at the end.
        let Some(mut m) = self.mpris.take() else {
            return;
        };
        let now = self.now_playing();
        let key = now.as_ref().map(|n| n.key.clone());
        let loaded = self.loaded.is_some() || self.live.is_some();
        // The radio has no position to follow.
        let live = self.live.is_some();
        let fresh = self.mpris_told.as_ref().is_some_and(|(k, l, playing, pos, at)| {
            let expected = if *playing {
                pos + at.elapsed().as_secs_f64()
            } else {
                *pos
            };
            *k == key
                && *l == loaded
                && *playing == self.playing
                && (live || (self.position - expected).abs() < 2.0)
        });
        if !fresh {
            let track = now.as_ref().map(|n| crate::system::mpris::Track {
                title: &n.title,
                artist: &n.artist,
                album: &n.album,
                secs: n.secs,
            });
            m.update(track, loaded, self.playing, self.position);
            self.mpris_told = Some((key, loaded, self.playing, self.position, Instant::now()));
        }
        self.mpris = Some(m);
    }

    /// In Termux, keep the media notification showing the current track,
    /// with a play or pause button to match.
    pub(crate) fn sync_notification(&mut self) {
        if !self.termux {
            return;
        }
        let np = self.now_playing();
        let now = (np.as_ref().map(|n| n.key.clone()), self.playing);
        if self.notified.as_ref() == Some(&now) {
            return;
        }
        match np {
            Some(n) => crate::system::remote::notify(&n.title, &n.artist, self.playing),
            None => crate::system::remote::notify("Tuinamp Jukebox", t!("Nothing loaded"), false),
        }
        self.notified = Some(now);
    }

    /// The radio's song (or the station), else the queue's current track.
    pub(crate) fn now_playing(&self) -> Option<NowPlaying> {
        if let Some(st) = &self.radio_resume {
            let song = self.live.as_ref().and_then(|l| l.stream.title());
            return Some(NowPlaying {
                key: format!("{}\n{}", st.url, song.as_deref().unwrap_or("")),
                title: song.unwrap_or_else(|| st.name.clone()),
                artist: st.name.clone(),
                album: t!("Radio").into(),
                secs: 0.0,
            });
        }
        let e = self.queue().current_entry()?;
        Some(NowPlaying {
            key: e.path.display().to_string(),
            title: e.title.clone(),
            artist: e.artist.clone(),
            album: e.album.clone(),
            secs: e.secs(),
        })
    }

    /// `␣ b`: the playlist's BPM column, shown or hidden.
    pub(crate) fn toggle_bpm_column(&mut self) {
        self.bpm_column = !self.bpm_column;
        self.status = if self.bpm_column {
            t!("BPM column on, in the playlist (␣ b hides it)")
        } else {
            t!("BPM column off")
        }
        .into();
    }

    /// While the playlist's BPM column shows: the tempo of its tracks, in
    /// order, from the cache, or else worked out in the background one at
    /// a time (with the waveform, if that isn't cached either). True when
    /// one came in, so the screen shows it.
    pub(crate) fn sync_bpm_column(&mut self) -> bool {
        let mut came = false;
        if let Some((path, rx)) = &self.bpm_job {
            match rx.try_recv() {
                Ok(result) => {
                    let path = path.clone();
                    self.bpm_job = None;
                    came = true;
                    match result {
                        Ok(a) => {
                            if let (Some(db), Some((mtime, size))) = (&self.db, fingerprint(&path)) {
                                if let Some(w) = &a.waveform {
                                    let _ = crate::library::db::save_waveform(db, &path, mtime, size, &w.to_bytes());
                                }
                                let _ = crate::library::db::save_tempo(db, &path, mtime, size, a.tempo);
                            }
                            self.bpms.insert(path, a.tempo);
                        }
                        Err(_) => {
                            self.bpm_failed.insert(path);
                        }
                    }
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => self.bpm_job = None,
            }
        }
        if !self.bpm_column {
            return came;
        }
        // A few database lookups each tick at most (`BPM_LOOKUPS`), so a
        // long playlist doesn't hold the screen up.
        let playing = self.wave_job.as_ref().map(|(p, _)| p.clone());
        let todo: Vec<PathBuf> = self
            .playlist
            .entries
            .iter()
            .map(|e| &e.path)
            .filter(|p| !self.bpms.contains_key(*p) && !self.bpm_failed.contains(*p) && playing.as_ref() != Some(*p))
            .take(BPM_LOOKUPS)
            .cloned()
            .collect();
        for path in todo {
            // Not there (an online song not downloaded yet): later.
            let Some((mtime, size)) = fingerprint(&path) else {
                self.bpm_failed.insert(path);
                continue;
            };
            let cached = self.db.as_ref().and_then(|db| crate::library::db::load_tempo(db, &path, mtime, size));
            if let Some(bpm) = cached {
                self.bpms.insert(path, bpm);
                came = true;
                continue;
            }
            let has_wave =
                self.db.as_ref().and_then(|db| crate::library::db::load_waveform(db, &path, mtime, size)).is_some();
            self.bpm_job = Some((path.clone(), crate::audio::waveform::spawn(path, !has_wave)));
            break;
        }
        came
    }

    /// Keep the seek bar's waveform and the tempo for the current track:
    /// from the cache if they're there, else computed in the background. One at a time, so
    /// skipping through tracks quickly doesn't start a pile of decoders;
    /// a finished one is cached even if the track has changed meanwhile.
    pub(crate) fn sync_waveform(&mut self) {
        let current = match self.radio_resume {
            Some(_) => None,
            None => self.queue().current_entry().map(|e| e.path.clone()),
        };
        if let Some((path, rx)) = &self.wave_job {
            match rx.try_recv() {
                Ok(result) => {
                    let path = path.clone();
                    self.wave_job = None;
                    match result {
                        Ok(a) => {
                            if let (Some(db), Some((mtime, size))) = (&self.db, fingerprint(&path)) {
                                if let Some(w) = &a.waveform {
                                    let _ = crate::library::db::save_waveform(db, &path, mtime, size, &w.to_bytes());
                                }
                                let _ = crate::library::db::save_tempo(db, &path, mtime, size, a.tempo);
                            }
                            self.bpms.insert(path.clone(), a.tempo);
                            if Some(&path) == current.as_ref() {
                                self.tempo = Some((path.clone(), a.tempo));
                                if let Some(w) = a.waveform {
                                    self.waveform = Some((path, w));
                                }
                            }
                        }
                        Err(_) => self.wave_failed = Some(path),
                    }
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.wave_job = None,
            }
        }
        let Some(path) = current else { return };
        let has_wave = self.waveform.as_ref().is_some_and(|(p, _)| *p == path);
        let has_tempo = self.tempo.as_ref().is_some_and(|(p, _)| *p == path);
        if (has_wave && has_tempo) || self.wave_failed.as_ref() == Some(&path) {
            return;
        }
        let (wave, tempo) = match self.db.as_ref().zip(fingerprint(&path)) {
            Some((db, (mtime, size))) => (
                crate::library::db::load_waveform(db, &path, mtime, size),
                crate::library::db::load_tempo(db, &path, mtime, size),
            ),
            None => (None, None),
        };
        let wave = wave.as_deref().and_then(crate::audio::waveform::Waveform::from_bytes);
        let missing = (!has_wave && wave.is_none(), !has_tempo && tempo.is_none());
        if let Some(w) = wave {
            self.waveform = Some((path.clone(), w));
        }
        if let Some(bpm) = tempo {
            self.bpms.insert(path.clone(), bpm);
            self.tempo = Some((path.clone(), bpm));
        }
        if missing != (false, false) {
            self.wave_job = Some((path.clone(), crate::audio::waveform::spawn(path, missing.0)));
        }
    }

    /// Give freed memory back once a track change has settled, and not
    /// while its cover or waveform is still being worked on.
    pub(crate) fn trim_memory(&mut self) {
        let busy = self.cover_rx.is_some() || self.wave_job.is_some() || self.scan_rx.is_some();
        if busy || self.trim_at.is_none_or(|t| Instant::now() < t) {
            return;
        }
        self.trim_at = None;
        crate::system::memory::trim();
    }

    /// When the current track changes, start reading its cover (and restart
    /// the title's side scroll); pick up a cover that has finished loading.
    pub(crate) fn sync_cover(&mut self) {
        let current = self.queue().current_entry().map(|e| e.path.clone());
        if current != self.cover_for {
            self.cover = None;
            self.cover_rx = current.clone().map(crate::ui::art::spawn_load);
            self.cover_for = current;
            self.marquee_start = Instant::now();
            self.trim_at = Some(Instant::now() + TRIM_AFTER);
        }
        if let Some(rx) = &self.cover_rx {
            match rx.try_recv() {
                Ok((path, cover)) => {
                    if Some(&path) == self.cover_for.as_ref() {
                        self.cover = cover;
                    }
                    self.cover_rx = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.cover_rx = None,
            }
        }
    }
}
