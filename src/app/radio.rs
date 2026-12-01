use crate::app::*;
use crate::ui::widgets::Field;
use crate::util::*;
use std::time::Instant;

use crate::audio::player::Audio;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// Tune in to `st`. The sound starts a moment later, see `tick_radio`.
    pub(crate) fn play_station(&mut self, st: crate::radio::Station) {
        self.end_radio();
        self.stop();
        if self.audio.is_none() {
            self.status = t!("No sound output").into();
            return;
        }
        self.status = t!("Tuning in to {name}…", name = st.name);
        self.live = Some(Live {
            stream: crate::radio::stream::Stream::start(st.url.clone(), self.record_back_minutes),
            station: st.clone(),
            attached: false,
            since: Instant::now(),
            on_air: None,
        });
        self.radio_resume = Some(st);
        self.playing = true;
        self.marquee_start = Instant::now();
    }

    /// Stop the radio, keeping its station for `c`. A recording is
    /// finished, and the status bar says where it went.
    pub(crate) fn stop_radio(&mut self) -> Option<String> {
        let live = self.live.take()?;
        if let Some(a) = &self.audio {
            a.stop(self.fade_secs());
        }
        self.playing = false;
        let saved = live.stream.stop_recording().map(|p| t!("Saved “{name}”", name = file_name(&p)));
        if let Some(s) = &saved {
            self.status = s.clone();
        }
        saved
    }

    /// Done with the radio altogether: a track is about to play.
    pub(crate) fn end_radio(&mut self) {
        self.stop_radio();
        self.radio_resume = None;
    }

    /// Every frame: start the sound once enough has arrived, and notice
    /// when a station fails or goes quiet.
    pub(crate) fn tick_radio(&mut self) {
        let Some(live) = &mut self.live else { return };
        let name = live.station.name.clone();
        if let Some(e) = live.stream.take_record_error() {
            self.status = e;
        }
        let problem = if let Some(e) = live.stream.error() {
            Some(e)
        } else if !live.attached {
            match (&self.audio, live.stream.source()) {
                (Some(audio), Some(src)) if live.stream.ready() => {
                    audio.load_live(src);
                    audio.play();
                    live.attached = true;
                    live.on_air = Some(Instant::now());
                    self.status = t!("On air: {name}", name = name);
                    None
                }
                _ if live.since.elapsed() > TUNE_IN_TIMEOUT => {
                    Some(t!("no sound after {secs} s", secs = TUNE_IN_TIMEOUT.as_secs()))
                }
                _ => None,
            }
        } else if self.audio.as_ref().is_some_and(Audio::finished) {
            Some(t!("the station stopped sending").into())
        } else {
            None
        };
        if let Some(e) = problem {
            let saved = self.stop_radio();
            self.status = match saved {
                Some(s) => format!("{name}: {e} · {s}"),
                None => format!("{name}: {e}"),
            };
        }
    }

    /// `r` / `R` in the Radio tab: start recording the station on air (with
    /// `from_back`, from minutes ago), or stop recording.
    pub(crate) fn toggle_recording(&mut self, from_back: bool) {
        let Some(live) = &self.live else {
            self.status = t!("Play a station first (Enter), then r records it").into();
            return;
        };
        if let Some(p) = live.stream.stop_recording() {
            self.status = t!("Saved “{name}”", name = file_name(&p));
            return;
        }
        if !live.attached {
            self.status = t!("Wait until the station is playing").into();
            return;
        }
        let dir = self.record_dir.clone().unwrap_or_else(crate::radio::record::default_dir);
        self.status = match live.stream.start_recording(&dir, &live.station.name, from_back) {
            Ok(p) => t!("Recording to “{file}”", file = file_name(&p)),
            Err(e) => e,
        };
    }

    pub(crate) fn selected_station(&self) -> Option<usize> {
        self.station_state
            .selected()
            .filter(|&i| i < self.stations.list.len())
    }

    /// Row of the station the radio is on (or was last), if still listed.
    pub(crate) fn radio_row(&self) -> Option<usize> {
        let url = &self.radio_resume.as_ref()?.url;
        self.stations.list.iter().position(|s| &s.url == url)
    }

    /// Enter in the Radio tab: play the selected station, or stop it if
    /// it's the one on air.
    pub(crate) fn enter_in_radio(&mut self) {
        let Some(i) = self.selected_station() else {
            self.status = t!("No stations yet: press a to add one").into();
            return;
        };
        let st = self.stations.list[i].clone();
        if self.live.as_ref().is_some_and(|l| l.station.url == st.url) {
            self.stop_radio();
        } else {
            self.play_station(st);
        }
    }

    /// `<` `>` and the media keys while on the radio: the station above or
    /// below in the list, wrapping around. Plays it if the radio was on.
    pub(crate) fn step_station(&mut self, forward: bool) {
        let n = self.stations.list.len();
        if n == 0 {
            return;
        }
        let i = match self.radio_row().or(self.selected_station()) {
            Some(c) if forward => (c + 1) % n,
            Some(c) => (c + n - 1) % n,
            None => 0,
        };
        self.station_state.select(Some(i));
        let st = self.stations.list[i].clone();
        if self.live.is_some() {
            self.play_station(st);
        } else {
            self.radio_resume = Some(st);
        }
    }

    pub(crate) fn save_stations(&mut self) {
        if let Err(e) = self.stations.save() {
            self.status = t!("Couldn't save the stations: {e}", e = e);
        }
    }

    /// `a` (None) or `e` (the selected row): open the station dialog.
    pub(crate) fn open_station_edit(&mut self, index: Option<usize>) {
        let (name, url) = match index.and_then(|i| self.stations.list.get(i)) {
            Some(st) => (st.name.as_str(), st.url.as_str()),
            None => ("", ""),
        };
        self.station_edit = Some(StationEdit {
            index,
            name: Field::new(name),
            url: Field::new(url),
            on_url: false,
            error: None,
        });
    }

    /// Keys while the station dialog is open.
    pub(crate) fn on_station_edit_key(&mut self, key: KeyEvent) {
        let Some(ed) = &mut self.station_edit else { return };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let field = if ed.on_url { &mut ed.url } else { &mut ed.name };
        let len = field.text.chars().count();
        match key.code {
            KeyCode::Esc => self.station_edit = None,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => ed.on_url = !ed.on_url,
            KeyCode::Enter if !ed.on_url => ed.on_url = true,
            KeyCode::Enter => self.save_station_edit(),
            KeyCode::Char('u') if ctrl => *field = Field::default(),
            KeyCode::Char('a') if ctrl => field.cursor = 0,
            KeyCode::Char('e') if ctrl => field.cursor = len,
            KeyCode::Char(c) if !ctrl => field.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => field.backspace(),
            KeyCode::Delete => field.delete(),
            KeyCode::Left => field.cursor = field.cursor.saturating_sub(1),
            KeyCode::Right => field.cursor = (field.cursor + 1).min(len),
            KeyCode::Home => field.cursor = 0,
            KeyCode::End => field.cursor = len,
            _ => {}
        }
    }

    /// Enter on the URL: check it, then add or update the station.
    pub(crate) fn save_station_edit(&mut self) {
        let Some(ed) = &mut self.station_edit else { return };
        let url = ed.url.text.trim().to_string();
        if !crate::radio::valid_url(&url) {
            ed.error = Some(t!("The URL should start with http:// or https://").into());
            ed.on_url = true;
            return;
        }
        if let Some(other) = self
            .stations
            .list
            .iter()
            .enumerate()
            .find(|(i, s)| s.url == url && Some(*i) != ed.index)
        {
            ed.error = Some(t!("Already in the list, as “{name}”", name = other.1.name));
            return;
        }
        let name = match ed.name.text.trim() {
            "" => crate::radio::name_for_url(&url),
            n => n.to_string(),
        };
        let st = crate::radio::Station { name, url };
        let i = match ed.index {
            Some(i) if i < self.stations.list.len() => {
                self.stations.list[i] = st.clone();
                self.status = t!("Saved “{name}”", name = st.name);
                i
            }
            _ => {
                self.stations.list.push(st.clone());
                self.status = t!("Added “{title}”", title = st.name);
                self.stations.list.len() - 1
            }
        };
        self.station_edit = None;
        self.station_state.select(Some(i));
        self.save_stations();
    }

    /// Keys while asking whether to delete a station.
    pub(crate) fn on_confirm_delete_key(&mut self, i: usize, code: KeyCode) {
        match code {
            KeyCode::Char('y' | 'Y' | 'd') | KeyCode::Enter => {
                self.confirm_delete = None;
                if i >= self.stations.list.len() {
                    return;
                }
                // Playing it doesn't stop: the radio has its own copy.
                let st = self.stations.list.remove(i);
                self.status = t!("Deleted “{name}”", name = st.name);
                let len = self.stations.list.len();
                self.station_state.select((len > 0).then(|| i.min(len - 1)));
                self.save_stations();
            }
            KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => self.confirm_delete = None,
            _ => {}
        }
    }

    /// `J` / `K`: move the selected station down / up the list.
    pub(crate) fn move_station(&mut self, delta: isize) {
        let Some(i) = self.selected_station() else { return };
        let j = i as isize + delta;
        if j < 0 || j as usize >= self.stations.list.len() {
            return;
        }
        self.stations.list.swap(i, j as usize);
        self.station_state.select(Some(j as usize));
        self.save_stations();
    }
}
