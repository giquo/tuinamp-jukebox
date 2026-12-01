use crate::app::*;

use crate::playlist::{Entry, Playlist};
use color_eyre::Result;

impl App {
    /// Called every frame: read the position from the audio thread, count
    /// plays, and move on when a track ends.
    pub(crate) fn tick_playback(&mut self) {
        let Some(audio) = &self.audio else { return };
        audio.tick();
        if self.loaded.is_none() {
            return;
        }
        self.position = audio.position();
        let finished = audio.finished();
        self.maybe_count_play();
        if self.playing
            && let Some((a, Some(b))) = self.ab
            && self.position >= b
        {
            match self.seek_to(a) {
                Ok(()) => self.position = a,
                Err(e) => self.status = t!("A-B repeat: {e}", e = e),
            }
            return;
        }
        if self.playing && finished {
            self.track_ended();
        } else if self.playing && self.crossfade_due() {
            // The next track starts now, fading in, while this one fades
            // out over what's left of it.
            self.crossfading = true;
            let len = self.queue().current_entry().map_or(0.0, Entry::secs);
            let left = (len - self.position).max(0.1) as f32;
            if let Some(a) = &self.audio {
                a.crossfade(left, self.crossfade as f32 / 10.0);
            }
            self.track_ended();
        }
    }

    /// Time to start crossfading into the next track: crossfade is on,
    /// the track is within that much of its end, and something follows it.
    pub(crate) fn crossfade_due(&self) -> bool {
        // Looping A-B: it's not ending.
        let looping = matches!(self.ab, Some((_, Some(_))));
        if self.crossfade == 0 || self.crossfading || self.live.is_some() || looping {
            return false;
        }
        let secs = self.crossfade as f64 / 10.0;
        let len = self.queue().current_entry().map_or(0.0, Entry::secs);
        // Too short to fade over (or the length isn't known).
        if len <= secs * 2.0 {
            return false;
        }
        len - self.position <= secs && !self.stops_after_this()
    }

    /// Whether playback stops when the loaded track ends (rather than
    /// going on to another one), following `track_ended`.
    pub(crate) fn stops_after_this(&self) -> bool {
        if self.repeat == Repeat::Single {
            return false;
        }
        let from = match &self.play_from {
            // More queued after this one.
            PlayFrom::Queue if self.play_queue.len() > 1 => return false,
            // The queue runs out: what it interrupted decides (`leave_queue`).
            PlayFrom::Queue => self.resume_from.as_ref().unwrap_or(&PlayFrom::Playlist),
            _ if !self.play_queue.is_empty() => return false,
            from => from,
        };
        let list = match from {
            PlayFrom::Playlist | PlayFrom::Queue => &self.playlist,
            PlayFrom::Library(q) => q,
        };
        let at_end = if self.shuffle && matches!(from, PlayFrom::Playlist) {
            self.shuffled.done(&self.playlist.entries)
        } else {
            list.current == Some(list.len().saturating_sub(1))
        };
        list.is_empty() || (self.repeat == Repeat::Off && at_end)
    }

    /// Fade out on pause and stop, in seconds.
    pub(crate) fn fade_secs(&self) -> f32 {
        self.fade_out as f32 / 10.0
    }

    /// The list playback is going through: the playlist, or what was
    /// queued from the library.
    pub(crate) fn queue(&self) -> &Playlist {
        match &self.play_from {
            PlayFrom::Playlist => &self.playlist,
            PlayFrom::Library(q) => q,
            PlayFrom::Queue => &self.play_queue,
        }
    }

    pub(crate) fn queue_mut(&mut self) -> &mut Playlist {
        match &mut self.play_from {
            PlayFrom::Playlist => &mut self.playlist,
            PlayFrom::Library(q) => q,
            PlayFrom::Queue => &mut self.play_queue,
        }
    }

    /// Open the queue's current track, and start it if `start`.
    /// Returns false (and says why in the status bar) if it can't be played.
    pub(crate) fn load_current(&mut self, start: bool) -> bool {
        // A track takes over from the radio.
        self.end_radio();
        self.position = 0.0;
        self.ab = None;
        self.counted = false;
        self.crossfading = false;
        self.loaded = None;
        self.playing = false;
        if let PlayFrom::Playlist = self.play_from {
            self.playlist_state.select(self.playlist.current);
        }
        let entry = match &self.play_from {
            PlayFrom::Playlist => self.playlist.current_entry(),
            PlayFrom::Library(q) => q.current_entry(),
            PlayFrom::Queue => self.play_queue.current_entry(),
        };
        let Some(entry) = entry else {
            return false;
        };
        // Played now, as far as cleaning up the cache goes.
        crate::youtube::touch(&entry.path, &entry.title, &entry.artist);
        // The next one, if it's a YouTube song, downloads meanwhile, so it
        // starts right away (and can crossfade) when this one ends. Only
        // when the next one is the entry after this: not when shuffle
        // picks it, repeat plays this one again, or queued songs (already
        // downloading since they were queued) come first.
        let q = self.queue();
        let in_order = !self.shuffling()
            && self.repeat != Repeat::Single
            && (self.queue_playing() || self.play_queue.is_empty());
        if in_order
            && let Some(next) = q.current.and_then(|c| q.entries.get(c + 1))
            && let Some(id) = crate::youtube::id_of(&next.path)
        {
            let id = id.to_string();
            self.yt.fetch(&id);
        }
        if let Some(old) = self.yt_stream.take() {
            self.yt_prev = Some(old.stream);
        }
        // A YouTube song that isn't downloaded yet: play it as it
        // downloads. `poll_youtube` hands it to the player once a bit of
        // it is in.
        if let Some(id) = crate::youtube::id_of(&entry.path)
            && !entry.path.exists()
        {
            let (path, title) = (entry.path.clone(), entry.title.clone());
            let id = id.to_string();
            if let Some(reader) = self.yt.stream(&id) {
                self.yt_stream = Some(YtStream {
                    path,
                    stream: crate::radio::stream::Stream::from_reader(reader, "audio/mp4"),
                    start,
                    attached: false,
                });
                self.status = t!("Loading “{title}” from YouTube…", title = title);
                return true;
            }
        }
        // Shuffle remembers what played, for Previous.
        if self.shuffle && matches!(self.play_from, PlayFrom::Playlist) {
            self.shuffled.record(&entry.path);
        }
        let Some(audio) = &self.audio else {
            self.status = t!("No sound output").into();
            return false;
        };
        match audio.load(&entry.path) {
            Ok(()) => {
                if start {
                    audio.play();
                }
                self.playing = start;
                self.loaded = Some(entry.path.clone());
                true
            }
            Err(e) => {
                self.status = t!("Can't play “{title}”: {e}", title = entry.title, e = e);
                false
            }
        }
    }

    /// Next / previous track, keeping playing if we were. Files that can't
    /// be played (missing, or a format we can't decode) are skipped, going
    /// at most once around the list.
    pub(crate) fn step(&mut self, forward: bool) {
        if self.radio_resume.is_some() {
            return self.step_station(forward);
        }
        let start = self.playing || self.yt_stream.as_ref().is_some_and(|y| !y.attached && y.start);
        // Queued tracks go first. Back stays with the queued track
        // (from its start): the queue has nothing behind it.
        if matches!(self.play_from, PlayFrom::Queue) {
            if !forward {
                self.load_current(start);
                return;
            }
            // Done with this one: it leaves the queue.
            if !self.play_queue.is_empty() {
                self.play_queue.entries.remove(0);
            }
            return self.play_queued_first(start);
        }
        if forward && !self.play_queue.is_empty() {
            self.resume_from = Some(std::mem::replace(&mut self.play_from, PlayFrom::Queue));
            return self.play_queued_first(start);
        }
        let tries = if self.audio.is_some() {
            self.queue().len()
        } else {
            1 // can't open anything anyway; just move the marker
        };
        for _ in 0..tries {
            if !self.advance(forward) {
                // Shuffle back at the first track it played: nothing
                // before it, so that one starts over.
                self.load_current(start);
                return;
            }
            if self.load_current(start) {
                return;
            }
        }
    }

    /// Move the marker of the list that's playing to the next / previous
    /// track: in order, wrapping around, or (shuffling the playlist)
    /// wherever shuffle says. False when shuffle has nothing before.
    pub(crate) fn advance(&mut self, forward: bool) -> bool {
        if self.shuffling() {
            let entries = &self.playlist.entries;
            let pick = if forward { self.shuffled.next(entries) } else { self.shuffled.prev(entries) };
            let moved = pick.is_some();
            if pick.is_some() {
                self.playlist.current = pick;
            }
            return moved;
        }
        if forward {
            self.queue_mut().next();
        } else {
            self.queue_mut().prev();
        }
        true
    }

    /// Shuffle is on and the playlist is what's playing. (What's played
    /// from the library shuffles by reordering its snapshot instead, see
    /// `mix_library`; the queue never shuffles.)
    pub(crate) fn shuffling(&self) -> bool {
        self.shuffle && matches!(self.play_from, PlayFrom::Playlist)
    }

    /// On the last track of the list that's playing, where it stops
    /// without repeat. Shuffling: once every track has played.
    pub(crate) fn at_end(&self) -> bool {
        if self.shuffling() {
            return self.shuffled.done(&self.playlist.entries);
        }
        let q = self.queue();
        q.current == Some(q.len().saturating_sub(1))
    }

    /// `s` / the shuffle button. Each time it's turned on, a new round
    /// starts from the track that's on now.
    pub(crate) fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.shuffled.reset();
        if self.shuffling()
            && let Some(e) = self.playlist.current_entry()
        {
            self.shuffled.record(&e.path);
        }
        self.mix_library();
    }

    /// Playing from the library (or about to go back to it after the
    /// queue): the tracks after the current one are put in a random order
    /// with shuffle on, or back in the order they came in with it off.
    /// What already played stays where it is, so Previous still walks back
    /// through it.
    pub(crate) fn mix_library(&mut self) {
        let q = match (&mut self.play_from, &mut self.resume_from) {
            (PlayFrom::Library(q), _) | (PlayFrom::Queue, Some(PlayFrom::Library(q))) => q,
            _ => return,
        };
        let from = q.current.map_or(0, |c| c + 1).min(q.entries.len());
        let upcoming = &mut q.entries[from..];
        if self.shuffle {
            self.shuffled.mix(upcoming);
        } else {
            let order = &self.library_order;
            upcoming.sort_by_key(|e| order.iter().position(|p| p == &e.path).unwrap_or(usize::MAX));
        }
    }

    /// Play the queue's first track; files that can't be played are
    /// dropped. With the queue empty, go back to where playback was.
    pub(crate) fn play_queued_first(&mut self, start: bool) {
        while !self.play_queue.is_empty() {
            self.play_queue.current = Some(0);
            if self.load_current(start) {
                return;
            }
            self.play_queue.entries.remove(0);
        }
        self.play_queue.current = None;
        self.leave_queue(start);
    }

    /// The queue ran out: back to the playlist (or the library), on the
    /// track after the one the queue interrupted.
    pub(crate) fn leave_queue(&mut self, start: bool) {
        self.play_from = self.resume_from.take().unwrap_or(PlayFrom::Playlist);
        if self.queue().is_empty() || (self.at_end() && self.repeat == Repeat::Off) {
            // Nothing after it: the end, like the end of the playlist.
            self.stop();
            return;
        }
        // `step` takes "keep playing" from `playing`.
        self.playing = start;
        self.step(true);
    }

    /// The loaded track played to the end. What's next depends on repeat.
    pub(crate) fn track_ended(&mut self) {
        // Something queued (or a queued track just ended): the queue
        // decides, whatever repeat says about the playlist.
        if self.repeat != Repeat::Single
            && (matches!(self.play_from, PlayFrom::Queue) || !self.play_queue.is_empty())
        {
            return self.step(true);
        }
        let last = self.at_end();
        match self.repeat {
            Repeat::Single => {
                self.load_current(true);
            }
            Repeat::Off if last => self.stop(),
            Repeat::Off | Repeat::Playlist => self.step(true),
        }
    }

    pub(crate) fn stop(&mut self) {
        if self.live.is_some() {
            self.stop_radio();
            return;
        }
        if let Some(a) = &self.audio {
            a.stop(self.fade_secs());
        }
        // The download goes on, into the cache.
        if let Some(old) = self.yt_stream.take() {
            self.yt_prev = Some(old.stream);
        }
        self.loaded = None;
        self.playing = false;
        self.position = 0.0;
    }

    pub(crate) fn toggle_play(&mut self) {
        // The radio can't pause (it's live), so it stops, and plays again.
        if self.live.is_some() {
            self.stop_radio();
            return;
        }
        if let Some(st) = self.radio_resume.clone() {
            return self.play_station(st);
        }
        // Still loading: whether it starts once enough is in.
        if let Some(y) = &mut self.yt_stream
            && !y.attached
        {
            y.start = !y.start;
            self.status = if y.start { t!("Plays once it's loaded") } else { t!("Paused (still loading)") }.into();
            return;
        }
        if self.playing {
            if let Some(a) = &self.audio {
                a.pause(self.fade_secs());
            }
            self.playing = false;
            return;
        }
        // Resume if the current track is the one that's loaded and paused;
        // otherwise (after stop, or a fresh playlist) open it first.
        let current = self.queue().current_entry().map(|e| &e.path);
        match &self.audio {
            Some(a) if self.loaded.is_some() && self.loaded.as_ref() == current => {
                a.play();
                self.playing = true;
            }
            _ => {
                self.load_current(true);
            }
        }
    }

    /// ⏎ in the playlist: play the selected row.
    pub(crate) fn play_selected(&mut self) {
        match self.playlist_state.selected() {
            Some(i) if i < self.playlist.len() => {
                self.play_from = PlayFrom::Playlist;
                self.playlist.current = Some(i);
                self.load_current(true);
            }
            _ => {}
        }
    }

    /// Enter in the Tracks pane. On the track that's loaded it's plain
    /// pause/resume; on any other row it starts that track.
    pub(crate) fn enter_in_tracks(&mut self) {
        let b = &self.browser;
        let selected = b
            .tracks
            .get(b.sel[2])
            .map(|&i| &self.lib.items[i].track.path);
        if selected.is_none() || selected == self.loaded.as_ref() {
            self.toggle_play();
        } else {
            self.play_from_library();
        }
    }

    /// Play the selected track in the Tracks pane, then the rest of the
    /// Tracks pane after it. The playlist isn't touched, and doesn't
    /// follow on: when the Tracks pane is done, playback stops.
    pub(crate) fn play_from_library(&mut self) {
        let b = &self.browser;
        let lib = &self.lib;
        let mut q = Playlist::default();
        q.add(b.tracks.iter().map(|&i| Entry::from_item(&lib.items[i])));
        q.current = Some(b.sel[2]).filter(|&i| i < q.len());
        if q.current.is_none() {
            return;
        }
        self.library_order = q.entries.iter().map(|e| e.path.clone()).collect();
        self.play_from = PlayFrom::Library(q);
        self.mix_library();
        self.load_current(true);
    }

    /// Enter in the Album pane: play the whole album (everything the Tracks
    /// pane shows) from its first track. Like playing from the Tracks pane,
    /// it's a snapshot that leaves the playlist alone, and playback stops
    /// once the album is done.
    pub(crate) fn play_album(&mut self) {
        let lib = &self.lib;
        let tracks = &self.browser.tracks;
        let mut q = Playlist::default();
        q.add(tracks.iter().map(|&i| Entry::from_item(&lib.items[i])));
        if q.is_empty() {
            self.status = t!("Nothing to play").into();
            return;
        }
        self.library_order = q.entries.iter().map(|e| e.path.clone()).collect();
        // Shuffling: the whole album, so it doesn't always start on track 1.
        if self.shuffle {
            self.shuffled.mix(&mut q.entries);
        }
        q.current = Some(0);
        self.status = if self.browser.sel[1] == 0 {
            t!("Playing all {n} tracks", n = q.len())
        } else {
            t!("Playing album “{album}”", album = lib.items[tracks[0]].album)
        };
        self.play_from = PlayFrom::Library(q);
        self.load_current(true);
    }

    /// h/l with the player focused: jump `delta` seconds.
    pub(crate) fn seek_by(&mut self, delta: f64) {
        if self.audio.is_none() {
            return;
        }
        if self.radio_resume.is_some() {
            return; // live: nothing to seek in
        }
        if self.loaded.is_none() {
            return;
        }
        let len = self.queue().current_entry().map_or(0.0, Entry::secs);
        let target = (self.position + delta).clamp(0.0, len);
        match self.seek_to(target) {
            Ok(()) => self.position = target,
            Err(e) => self.status = t!("Can't seek: {e}", e = e),
        }
    }

    /// `g 0`…`g 9`: jump to that tenth of the track (`g 5` is halfway).
    pub(crate) fn seek_fraction(&mut self, tenths: u8) {
        if self.loaded.is_none() {
            return;
        }
        if self.radio_resume.is_some() {
            self.status = t!("The radio is live: nothing to seek in").into();
            return;
        }
        let len = self.queue().current_entry().map_or(0.0, Entry::secs);
        if len <= 0.0 {
            self.status = t!("This track's length is unknown").into();
            return;
        }
        self.seek_by(len * tenths as f64 / 10.0 - self.position);
    }

    /// `[` / `]`: the next slower or faster of `SPEEDS`.
    pub(crate) fn step_speed(&mut self, delta: isize) {
        let at = SPEEDS.iter().position(|&s| s >= self.speed).unwrap_or(3) as isize;
        let to = (at + delta).clamp(0, SPEEDS.len() as isize - 1) as usize;
        self.set_speed(SPEEDS[to]);
    }

    /// Play at `speed`, keeping the pitch. Not the radio: it's live.
    pub(crate) fn set_speed(&mut self, speed: f32) {
        if self.radio_resume.is_some() {
            self.status = t!("The radio is live: it plays at 1×").into();
            return;
        }
        self.speed = speed;
        if let Some(a) = &self.audio {
            a.set_speed(speed);
        }
        self.status = match speed {
            1.0 => t!("Speed 1× (normal)").into(),
            _ => t!("Speed {speed}× · same pitch · [ ] change it, Backspace back to 1×", speed = speed),
        };
    }

    pub(crate) fn apply_volume(&self) {
        if let Some(a) = &self.audio {
            a.set_volume(if self.muted { 0 } else { self.volume });
        }
    }

    /// Count a play once you've heard half the track or 4 minutes, whichever
    /// comes first (the rule Last.fm uses), so skipping after a few seconds
    /// doesn't count. At most once per time the track is started.
    pub(crate) fn maybe_count_play(&mut self) {
        if self.counted {
            return;
        }
        let Some(entry) = self.queue().current_entry() else {
            return;
        };
        if self.loaded.as_ref() != Some(&entry.path) {
            return;
        }
        // Unknown length (broken tags): count after 30 seconds.
        let threshold = match entry.secs() {
            0.0 => 30.0,
            secs => (secs / 2.0).min(240.0),
        };
        if self.position < threshold {
            return;
        }
        // Copy the path first: `entry` borrows all of `self` (through
        // `queue()`), and that borrow has to end before we change `self`.
        let path = entry.path.clone();
        self.counted = true;
        let now = crate::library::scan::unix_now();
        if let Some(db) = &self.db
            && let Err(e) = crate::library::db::record_play(db, &path, now)
        {
            self.status = t!("Couldn't save play count: {e}", e = e);
        }
        // Update the in-memory copy too, so the Plays column changes now
        // and not only after the next rescan.
        if let Some(it) = self.lib.items.iter_mut().find(|it| it.track.path == path) {
            it.track.play_count += 1;
            it.track.last_played = Some(now);
        }
    }

    /// Jump to `target` seconds. A song still streaming can't seek; once
    /// its download is done, it's reopened as a file, which can.
    pub(crate) fn seek_to(&mut self, target: f64) -> Result<(), String> {
        let Some(audio) = &self.audio else { return Ok(()) };
        if let Some(y) = &self.yt_stream {
            if !y.path.exists() {
                return Err(t!("still downloading, try again in a moment").into());
            }
            audio.load(&y.path)?;
            if self.playing {
                audio.play();
            }
            if let Some(old) = self.yt_stream.take() {
                self.yt_prev = Some(old.stream);
            }
        }
        audio.seek(target)
    }
}
