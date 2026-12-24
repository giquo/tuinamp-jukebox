use crate::app::*;
use crate::ui::widgets::*;

use crate::library::browse::{AlbumSort, ArtistMode};
use crate::playlist::Entry;
use crate::ui::settings_dialog::SettingsDialog;
use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind},
    layout::{Position, Rect},
};

/// How many keys of the Konami code are arrows (the first ones).
const KONAMI_ARROWS: usize = 8;

/// The Konami code, as keys.
const KONAMI: [KeyCode; 11] = [
    KeyCode::Up,
    KeyCode::Up,
    KeyCode::Down,
    KeyCode::Down,
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Char('b'),
    KeyCode::Char('a'),
    KeyCode::Enter,
];

impl App {
    /// Text pasted into the terminal: into the field being typed in. With
    /// none, a YouTube link plays; other text in the Youtube tab starts a
    /// search with it.
    pub(crate) fn on_paste(&mut self, text: &str) {
        if !self.input_open() {
            if let Some(link) = crate::online::song_link(text) {
                return self.play_link(link);
            }
            if self.main_tab == 2 && matches!(self.focus, Focus::Library(_)) && !text.trim().is_empty() {
                self.start_yt_search();
                self.yt_input = text.trim().to_string();
            }
            return;
        }
        if self.yt_typing {
            self.yt_input.push_str(text.trim());
        }
        if self.yt_filtering {
            self.yt_filter.push_str(text.trim());
            self.filter_yt_songs();
        }
        if let Some(d) = &mut self.eq_dialog {
            d.on_paste(text.trim());
        }
        if let Some(SettingsDialog { adding: Some(field), .. }) = &mut self.settings_dialog {
            field.insert(text.trim());
        }
        if let Some(ed) = &mut self.station_edit {
            let field = if ed.on_url { &mut ed.url } else { &mut ed.name };
            field.insert(text.trim());
        }
        if let Some(ed) = &mut self.tag_edit
            && ed.ask.is_none()
            && ed.saving.is_none()
        {
            ed.insert(text.trim());
        }
        if let Some(d) = &mut self.lyrics_dialog {
            d.on_paste(text);
        }
        if let Some(d) = &mut self.name_dialog
            && d.replace.is_none()
        {
            d.field.insert(text.trim());
        }
    }

    /// Ctrl+h/j/k/l: move focus to the panel in that direction. Tracks
    /// counts as under Artist and Album, even where it takes their place.
    pub(crate) fn move_focus(&mut self, dir: char) {
        use Focus::*;
        // revamp-ui: the sidebar left of the view, the Player above both.
        // The view is a single pane.
        // A tall screen: the Player over both.
        if self.player_top {
            self.focus = match (self.focus, dir) {
                (Player, 'h') => Sidebar,
                (Player, 'j') => self.content_focus(),
                (Sidebar | Library(_) | Playlist, 'k') => Player,
                (Sidebar, 'l') => self.content_focus(),
                (Library(_) | Playlist, 'h') => Sidebar,
                (f, _) => f,
            };
            return;
        }
        // The transport bar is under both (in Now Playing, the Player
        // is the view itself).
        self.focus = match (self.focus, dir) {
            (Player, 'k') if !self.side.now_playing => self.content_focus(),
            (Player, 'h') => Sidebar,
            (Sidebar, 'l') => self.content_focus(),
            (Sidebar, 'j') if !self.side.now_playing => Player,
            (Library(_) | Playlist, 'h') => Sidebar,
            (Library(_) | Playlist, 'j') => Player,
            (f, _) => f,
        };
    }

    /// j/k/PgUp/PgDn/g/G: move the selection in the focused panel.
    pub(crate) fn scroll(&mut self, delta: isize) {
        match self.focus {
            Focus::Sidebar => self.side_scroll(delta),
            Focus::Library(_) if self.main_tab == 1 => {
                move_table(&mut self.station_state, self.stations.list.len(), delta)
            }
            Focus::Library(_) if self.main_tab == 2 => {
                let n = if self.yt_showing_found() { self.yt_found.len() } else { self.yt_results.len() };
                move_table(&mut self.yt_state, n, delta)
            }
            Focus::Library(1) => self.scroll_albums(delta),
            Focus::Library(pane) => self.browser.move_selection(&self.lib, pane, delta),
            Focus::Playlist if self.side.preview.is_some() => {
                let n = self.saved_preview.as_ref().map_or(0, |(_, e)| e.len());
                move_table(&mut self.preview_state, n, delta)
            }
            Focus::Playlist => match self.playlist_tab {
                0 => move_table(&mut self.playlist_state, self.playlist.len(), delta),
                1 => move_table(&mut self.saved_state, self.saved.len(), delta),
                _ => move_table(&mut self.queue_state, self.play_queue.len(), delta),
            },
            Focus::Player if self.side.now_playing && self.lyrics.on => self.scroll_lyrics(delta),
            Focus::Player => {}
        }
    }

    /// Keys while the "Quit while playing?" dialog is open: only yes or no.
    pub(crate) fn on_confirm_quit_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('y' | 'Y' | 'q') | KeyCode::Enter => self.quit = true,
            KeyCode::Char('n' | 'N') | KeyCode::Esc => self.confirm_quit = false,
            _ => {}
        }
    }

    pub(crate) fn on_confirm_key(&mut self, code: KeyCode) {
        let Some(c) = self.confirm.take() else { return };
        let yes = matches!(code, KeyCode::Char('y' | 'Y') | KeyCode::Enter);
        let no = matches!(code, KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc);
        if !yes {
            if !no {
                self.confirm = Some(c); // some other key: keep asking
            }
            return;
        }
        match c {
            Confirm::Load(_) => self.load_saved(false, true),
            Confirm::Close => self.close_playlist(true),
            Confirm::Delete(name) => {
                match std::fs::remove_file(crate::playlist::saved::file_for(&self.playlists_dir, &name)) {
                    Ok(()) => {
                        // The playlist itself stays; it's Untitled now.
                        if self.playlist_name.as_deref() == Some(name.as_str()) {
                            self.playlist_name = None;
                        }
                        self.status = t!("Deleted “{name}”", name = name);
                    }
                    Err(e) => self.status = t!("Couldn't delete “{name}”: {e}", name = name, e = e),
                }
                self.refresh_saved(None);
            }
        }
    }

    // ───────────────────────────── mouse / touch ─────────────────────────────
    //
    // Termux turns a tap into a left click and a swipe into wheel steps, so
    // this is the touch support too.

    pub(crate) fn on_mouse(&mut self, m: MouseEvent) {
        if self.confirm_quit
            || self.station_edit.is_some()
            || self.confirm_delete.is_some()
            || self.name_dialog.is_some()
            || self.ab_dialog.is_some()
            || self.confirm.is_some()
        {
            return;
        }
        if self.help.is_some() {
            match m.kind {
                MouseEventKind::ScrollDown => self.help_wheel(true),
                MouseEventKind::ScrollUp => self.help_wheel(false),
                MouseEventKind::Down(_) => self.help = None,
                _ => {}
            }
            return;
        }
        let pos = Position::new(m.column, m.row);
        if let Some(d) = &mut self.lyrics_dialog {
            match m.kind {
                MouseEventKind::ScrollDown => d.step(1),
                MouseEventKind::ScrollUp => d.step(-1),
                MouseEventKind::Down(MouseButton::Left) => {
                    let hit = self.hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|&(_, h)| h);
                    if let Some(Hit::LyricsFound(i)) = hit {
                        d.on_tap(i);
                    }
                }
                _ => {}
            }
            return;
        }
        if self.eq_dialog.is_some() {
            let found = self.hits.iter().rev().find(|(r, _)| r.contains(pos)).copied();
            let Some(d) = &mut self.eq_dialog else { return };
            let outcome = match (m.kind, found) {
                (MouseEventKind::ScrollDown, f) => d.on_wheel(&mut self.eq, f.map(|f| f.1), false),
                (MouseEventKind::ScrollUp, f) => d.on_wheel(&mut self.eq, f.map(|f| f.1), true),
                (MouseEventKind::Down(MouseButton::Left), Some((rect, hit))) => d.on_tap(&mut self.eq, hit, rect, pos.y),
                (MouseEventKind::Drag(MouseButton::Left), Some((rect, hit @ Hit::EqSlider(_)))) => {
                    d.on_tap(&mut self.eq, hit, rect, pos.y)
                }
                // A tap outside closes it (not while typing a name).
                (MouseEventKind::Down(_), None) if !d.typing() => crate::ui::eq_dialog::Outcome::Close,
                _ => crate::ui::eq_dialog::Outcome::Nothing,
            };
            return self.eq_outcome(outcome);
        }
        if self.settings_dialog.is_some() {
            let hit = self.hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|&(_, h)| h);
            match (m.kind, hit) {
                (MouseEventKind::ScrollDown, _) => self.on_settings_key(KeyCode::Down.into()),
                (MouseEventKind::ScrollUp, _) => self.on_settings_key(KeyCode::Up.into()),
                (MouseEventKind::Down(MouseButton::Left), Some(h @ (Hit::SettingsTab(_) | Hit::SettingsRow(_) | Hit::SettingsGlyphs(_)))) => {
                    self.on_settings_tap(h)
                }
                (MouseEventKind::Down(MouseButton::Left), Some(Hit::Larry)) => self.larry_hop(),
                (MouseEventKind::Down(MouseButton::Left), Some(Hit::Dialog)) => {}
                // A tap outside closes it, like the cheatsheet (but not
                // while typing a path or answering a question).
                (MouseEventKind::Down(_), _)
                    if self
                        .settings_dialog
                        .as_ref()
                        .is_some_and(|d| d.adding.is_none() && d.confirm_remove.is_none()) =>
                {
                    self.settings_dialog = None
                }
                _ => {}
            }
            return;
        }
        if self.tag_edit.is_some() {
            let hit = self.hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|&(_, h)| h);
            match (m.kind, hit) {
                (MouseEventKind::ScrollDown, _) => self.on_tag_edit_key(KeyCode::Down.into()),
                (MouseEventKind::ScrollUp, _) => self.on_tag_edit_key(KeyCode::Up.into()),
                (MouseEventKind::Down(MouseButton::Left), Some(Hit::TagRow(i))) => {
                    if let Some(ed) = &mut self.tag_edit
                        && ed.ask.is_none()
                        && ed.saving.is_none()
                        && ed.failed.is_empty()
                    {
                        ed.tap(i);
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(&(rect, hit)) = self.hits.iter().rev().find(|(r, _)| r.contains(pos)) else {
            return;
        };
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                // A tap anywhere ends typing a search, keeping the filter.
                self.searching = false;
                self.yt_filtering = false;
                self.on_tap(hit, rect, pos);
            }
            // Dragging along the seek or volume bar.
            MouseEventKind::Drag(MouseButton::Left) if matches!(hit, Hit::Seek | Hit::Volume) => {
                self.on_tap(hit, rect, pos)
            }
            MouseEventKind::ScrollDown => self.on_wheel(hit, WHEEL_ROWS),
            MouseEventKind::ScrollUp => self.on_wheel(hit, -WHEEL_ROWS),
            _ => {}
        }
    }

    pub(crate) fn on_tap(&mut self, hit: Hit, rect: Rect, pos: Position) {
        // How far along `rect` the tap was, 0.0 to 1.0.
        let frac = (pos.x - rect.x) as f64 / rect.width.max(1) as f64;
        match hit {
            Hit::Panel(f) => self.focus = f,
            Hit::Search if self.main_tab == 2 => {
                self.focus = Focus::Library(self.last_lib_pane);
                self.start_yt_filter()
            }
            Hit::Search => self.start_search(),
            Hit::Rows { list, first } => self.tap_row(list, first + (pos.y - rect.y) as usize),
            Hit::Button(b) => {
                self.focus = Focus::Playlist;
                self.press(b);
            }
            Hit::Visualizer => self.next_visualizer(),
            Hit::Larry => self.larry_hop(),
            Hit::NowPlaying => self.go_now_playing(),
            Hit::LyricsToggle => self.toggle_lyrics(),
            Hit::Lyrics => {}
            Hit::SideRow { first } => self.tap_side(first + (pos.y - rect.y) as usize, pos.x - rect.x),
            Hit::Album(i) => self.tap_album(i),
            Hit::NextKey(k) => self.tap_next_key(k),
            Hit::Prev => self.step(false),
            Hit::PlayPause => self.toggle_play(),
            Hit::Stop => self.stop(),
            Hit::Next => self.step(true),
            Hit::Shuffle => self.toggle_shuffle(),
            Hit::Repeat => self.cycle_repeat(),
            Hit::Seek => {
                let len = self.queue().current_entry().map_or(0.0, Entry::secs);
                self.seek_by(frac * len - self.position);
            }
            Hit::Volume => {
                // Standing up, the top row is 100%; lying down (the compact
                // Player's), the last cell.
                let (cells, of) = if rect.height > 1 {
                    (rect.bottom().saturating_sub(pos.y), rect.height)
                } else {
                    (pos.x + 1 - rect.x, rect.width)
                };
                self.volume = (cells as u32 * 100 / of.max(1) as u32).min(100) as u16;
                self.muted = false;
                self.apply_volume();
            }
            Hit::Eq => self.open_eq(),
            Hit::About => {
                self.open_settings();
                if let Some(d) = &mut self.settings_dialog {
                    d.show(crate::ui::settings_dialog::ABOUT);
                }
            }
            Hit::Mute => {
                self.muted = !self.muted;
                self.apply_volume();
            }
            // Only while a dialog is open; see `on_settings_tap`.
            Hit::Dialog
            | Hit::SettingsTab(_)
            | Hit::SettingsRow(_)
            | Hit::SettingsGlyphs(_)
            | Hit::TagRow(_)
            | Hit::LyricsFound(_)
            | Hit::EqSlider(_)
            | Hit::EqOnOff
            | Hit::EqPresets
            | Hit::EqPresetRow(_) => {}
        }
    }

    /// Tap on row `i` of a list: the first tap selects it, a tap on the
    /// selected row acts on it, like Enter (artist → its albums, album →
    /// its tracks, track → play).
    pub(crate) fn tap_row(&mut self, list: RowList, i: usize) {
        match list {
            RowList::Playlist => {
                self.focus = Focus::Playlist;
                if i >= self.playlist.len() {
                    return;
                }
                if self.playlist_state.selected() == Some(i) {
                    self.play_selected();
                } else {
                    self.playlist_state.select(Some(i));
                }
            }
            RowList::Queue => {
                self.focus = Focus::Playlist;
                if i >= self.play_queue.len() {
                    return;
                }
                if self.queue_state.selected() == Some(i) {
                    self.play_queued(i);
                } else {
                    self.queue_state.select(Some(i));
                }
            }
            RowList::Saved => {
                self.focus = Focus::Playlist;
                if i >= self.saved.len() {
                    return;
                }
                if self.saved_state.selected() == Some(i) {
                    self.load_saved(false, false);
                } else {
                    self.saved_state.select(Some(i));
                }
            }
            RowList::Stations => {
                self.focus = Focus::Library(self.last_lib_pane);
                if i >= self.stations.list.len() {
                    return;
                }
                if self.station_state.selected() == Some(i) {
                    self.enter_in_radio();
                } else {
                    self.station_state.select(Some(i));
                }
            }
            RowList::Youtube => {
                self.focus = Focus::Library(self.last_lib_pane);
                let found = self.yt_showing_found();
                if i >= if found { self.yt_found.len() } else { self.yt_results.len() } {
                    return;
                }
                if self.yt_state.selected() == Some(i) {
                    if found {
                        return self.open_found();
                    }
                    self.play_song();
                } else {
                    self.yt_state.select(Some(i));
                }
            }
            RowList::Artists | RowList::Tracks => {
                let pane = match list {
                    RowList::Artists => 0,
                    _ => 2,
                };
                self.focus = Focus::Library(pane);
                if i >= self.browser.pane_len(pane) {
                    return;
                }
                let sel = self.browser.sel[pane];
                if sel != i {
                    let delta = i as isize - sel as isize;
                    self.browser.move_selection(&self.lib, pane, delta);
                } else if pane == 2 {
                    self.enter_in_tracks();
                } else if pane == 0 {
                    self.open_artist();
                } else {
                    self.focus = Focus::Library(pane + 1);
                }
            }
        }
    }

    /// Wheel or swipe: scroll the list under it (the selection rides
    /// along), nudge the volume, or seek.
    pub(crate) fn on_wheel(&mut self, hit: Hit, delta: isize) {
        let focus = match hit {
            Hit::Volume | Hit::Mute => {
                // Up is louder.
                let v = self.volume as isize - delta / WHEEL_ROWS * 5;
                self.volume = v.clamp(0, 100) as u16;
                self.apply_volume();
                return;
            }
            Hit::Seek => return self.seek_by(delta as f64 / WHEEL_ROWS as f64 * 5.0),
            Hit::Rows { list, .. } => match list {
                RowList::Playlist | RowList::Saved | RowList::Queue => Focus::Playlist,
                RowList::Artists => Focus::Library(0),
                RowList::Tracks => Focus::Library(2),
                RowList::Stations => Focus::Library(self.last_lib_pane),
                RowList::Youtube => Focus::Library(self.last_lib_pane),
            },
            Hit::Lyrics => return self.scroll_lyrics(delta),
            Hit::Panel(f) => f,
            Hit::Album(_) => Focus::Library(1),
            _ => return,
        };
        self.focus = focus;
        // Move the view, then the selection by as much, so the list scrolls
        // under a highlight that stays put (`draw` keeps both in range).
        let offset = match focus {
            Focus::Library(_) if self.main_tab == 1 => self.station_state.offset_mut(),
            Focus::Library(_) if self.main_tab == 2 => self.yt_state.offset_mut(),
            Focus::Library(p @ (0 | 1)) => self.pane_states[p].offset_mut(),
            Focus::Library(_) => self.track_state.offset_mut(),
            Focus::Playlist if self.playlist_tab == 0 => self.playlist_state.offset_mut(),
            Focus::Playlist if self.playlist_tab == 1 => self.saved_state.offset_mut(),
            Focus::Playlist => self.queue_state.offset_mut(),
            _ => return,
        };
        *offset = offset.saturating_add_signed(delta);
        self.scroll(delta);
    }

    /// Show tab `n` (0-2 the playlist panel's, 3-5 the library panel's)
    /// and focus its panel.
    pub(crate) fn go_to_tab(&mut self, n: usize) {
        if n < 3 {
            self.playlist_tab = n;
            self.focus = Focus::Playlist;
        } else {
            self.main_tab = n - 3;
            self.side.playlists = false;
            if !matches!(self.focus, Focus::Library(_)) {
                self.focus = Focus::Library(self.last_lib_pane);
            }
        }
    }

    /// A dialog, or a line being typed in: keys and pastes go there.
    pub(crate) fn input_open(&self) -> bool {
        self.confirm_quit
            || self.help.is_some()
            || self.settings_dialog.is_some()
            || self.tag_edit.is_some()
            || self.name_dialog.is_some()
            || self.ab_dialog.is_some()
            || self.lyrics_dialog.is_some()
            || self.eq_dialog.is_some()
            || self.confirm.is_some()
            || self.station_edit.is_some()
            || self.confirm_delete.is_some()
            || self.searching
            || self.yt_typing
            || self.yt_filtering
            || self.pl_searching.is_some()
    }

    /// Larry hops: a row up and back, eyes happy, and a "baah" (silent
    /// while muted).
    pub(crate) fn larry_hop(&mut self) {
        self.larry_hop = Some(Instant::now());
        self.animating = true;
        if !self.muted
            && let Some(a) = &self.audio
        {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| u64::from(d.subsec_nanos()));
            let i = crate::ui::larry::next_baah(self.baah_last, seed);
            self.baah_last = Some(i);
            a.effect(crate::ui::larry::BAAHS[i]);
        }
    }

    /// Larry's hop now: how many rows he's up while one is on, else None.
    pub(crate) fn larry_lift(&mut self) -> Option<u16> {
        let ms = self.larry_hop?.elapsed().as_millis() as u64;
        if ms >= crate::ui::larry::HOP_MS {
            self.larry_hop = None;
            return None;
        }
        self.animating = true;
        Some(u16::from(ms < crate::ui::larry::HOP_UP_MS))
    }

    /// The Konami code (↑ ↑ ↓ ↓ ← → ← → B A Enter) makes Larry hop too.
    /// Its arrows do what they do; once they're typed, B, A and Enter are
    /// Larry's, and any other key does its own job and starts the code over.
    /// Returns whether the key was the code's, so it has no other effect.
    fn konami(&mut self, code: KeyCode) -> bool {
        let want = KONAMI[self.konami_at];
        let same = match (code, want) {
            (KeyCode::Char(a), KeyCode::Char(b)) => a.eq_ignore_ascii_case(&b),
            _ => code == want,
        };
        if !same {
            self.konami_at = usize::from(code == KONAMI[0]);
            return false;
        }
        self.konami_at += 1;
        if self.konami_at == KONAMI.len() {
            self.konami_at = 0;
            self.larry_hop();
            return true;
        }
        self.konami_at > KONAMI_ARROWS
    }

    pub(crate) fn on_key(&mut self, key: KeyEvent) {
        if self.konami(key.code) {
            return;
        }
        if self.confirm_quit {
            return self.on_confirm_quit_key(key.code);
        }
        if self.help.is_some() {
            return self.on_help_key(key.code);
        }
        if self.settings_dialog.is_some() {
            return self.on_settings_key(key);
        }
        if self.tag_edit.is_some() {
            return self.on_tag_edit_key(key);
        }
        if self.name_dialog.is_some() {
            return self.on_name_key(key);
        }
        if self.ab_dialog.is_some() {
            return self.on_ab_key(key);
        }
        if self.lyrics_dialog.is_some() {
            return self.on_lyrics_dialog_key(key);
        }
        if self.eq_dialog.is_some() {
            return self.on_eq_key(key);
        }
        if self.confirm.is_some() {
            return self.on_confirm_key(key.code);
        }
        if self.station_edit.is_some() {
            return self.on_station_edit_key(key);
        }
        if let Some(i) = self.confirm_delete {
            return self.on_confirm_delete_key(i, key.code);
        }
        if self.searching {
            return self.on_search_key(key.code);
        }
        if self.yt_typing {
            return self.on_yt_search_key(key.code);
        }
        if self.yt_filtering {
            return self.on_yt_filter_key(key.code);
        }
        if self.pl_searching.is_some() {
            return self.on_pl_search_key(key.code);
        }
        if let Some(forward) = self.find_letter.take() {
            return self.find_letter_key(forward, key);
        }
        let k = crate::config::keymap::Key::from(key);
        let seq = match self.pending.take() {
            Some(mut seq) => {
                seq.push(k);
                seq
            }
            None => {
                // VISUAL has keys of its own (Ctrl ones aside).
                if !k.ctrl && self.visual.is_some() && self.on_visual_key(key.code) {
                    return;
                }
                if !k.ctrl && self.pl_visual.is_some() && self.on_pl_visual_key(key.code) {
                    return;
                }
                if self.focus == Focus::Sidebar && self.on_side_key(key) {
                    return;
                }
                // Esc in Now Playing: back to the view before it.
                if self.side.now_playing
                    && self.focus == Focus::Player
                    && key.code == KeyCode::Esc
                    && key.modifiers.is_empty()
                {
                    return self.leave_now_playing();
                }
                if self.visual.is_none() && self.on_library_key(key) {
                    return;
                }
                vec![k]
            }
        };
        match self.keys.resolve(&seq, &self.key_contexts()) {
            crate::config::keymap::Found::Action(a) => self.do_action(a),
            crate::config::keymap::Found::Prefix => self.pending = Some(seq),
            crate::config::keymap::Found::Nothing => {}
        }
    }

    /// Where keys are typed, for the keymap: the most specific place
    /// first, Global last.
    pub(crate) fn key_contexts(&self) -> Vec<crate::config::keymap::Ctx> {
        use crate::config::keymap::Ctx;
        let in_lib = matches!(self.focus, Focus::Library(_));
        let mut ctxs = Vec::with_capacity(3);
        match self.focus {
            Focus::Playlist => ctxs.push([Ctx::Playlist, Ctx::Manage][self.playlist_tab.min(1)]),
            _ if in_lib && self.main_tab == 1 => ctxs.push(Ctx::Radio),
            _ if in_lib && self.main_tab == 2 => ctxs.push(Ctx::Youtube),
            _ => {}
        }
        match self.focus {
            Focus::Player => ctxs.push(Ctx::Player),
            Focus::Library(2) => ctxs.push(Ctx::Tracks),
            _ => {}
        }
        ctxs.push(Ctx::Global);
        ctxs
    }

    /// Do what a key does (see `keymap`).
    pub(crate) fn do_action(&mut self, action: crate::config::keymap::Action) {
        use crate::config::keymap::Action as A;
        match action {
            A::Down => self.scroll(1),
            A::Up => self.scroll(-1),
            A::PageDown => self.scroll(20),
            A::PageUp => self.scroll(-20),
            // Half a page, like vim.
            A::HalfPageDown => self.scroll(self.half_page()),
            A::HalfPageUp => self.scroll(-self.half_page()),
            A::Top => self.scroll(isize::MIN / 2),
            A::Bottom => self.scroll(isize::MAX / 2),
            A::FocusLeft => self.move_focus('h'),
            A::FocusDown => self.move_focus('j'),
            A::FocusUp => self.move_focus('k'),
            A::FocusRight => self.move_focus('l'),
            // Tabs by number, like cmus views: 1-3 Library / Radio /
            // Youtube (the main panel, on the left), 7-9 Playlist / Manage
            // / Queue (the panel on the right). Focus goes there too.
            A::TabNowPlaying => self.go_now_playing_view(),
            A::TabLibrary => self.go_view(crate::app::views::sidebar::Node::of(&self.browser)),
            A::TabRadio | A::GoRadio => self.go_view(crate::app::views::sidebar::Node::Radio),
            A::TabPlaylists | A::GoPlaylist => self.go_view(crate::app::views::sidebar::Node::PlCurrent),
            A::TabYoutube | A::GoYoutube => self.go_view(crate::app::views::sidebar::Node::Youtube),
            A::GoCurrent => self.go_to_current(),
            A::GoNowPlaying => self.go_now_playing(),
            A::GoArtists => {
                let e = match self.browser.mode {
                    ArtistMode::Artist => crate::app::views::sidebar::LibEntry::Artist,
                    ArtistMode::AlbumArtist => crate::app::views::sidebar::LibEntry::AlbumArtist,
                };
                self.go_view(crate::app::views::sidebar::Node::Lib(e))
            }
            A::GoAlbums => self.go_view(crate::app::views::sidebar::Node::Lib(crate::app::views::sidebar::LibEntry::Album)),
            A::GoRecentlyAdded => self.go_view(crate::app::views::sidebar::Node::Lib(crate::app::views::sidebar::LibEntry::RecentlyAdded)),
            A::GoRecentlyPlayed => self.go_view(crate::app::views::sidebar::Node::Lib(crate::app::views::sidebar::LibEntry::RecentlyPlayed)),
            A::GoNeverPlayed => self.go_view(crate::app::views::sidebar::Node::Lib(crate::app::views::sidebar::LibEntry::NeverPlayed)),
            A::GoSaved => self.go_view(crate::app::views::sidebar::Node::Playlists),

            A::Enter => match self.focus {
                Focus::Sidebar => self.side_enter(),
                Focus::Library(0) if self.main_tab == 0 => self.open_artist(),
                Focus::Library(1) if self.main_tab == 0 => self.open_album(),
                Focus::Library(2) => self.enter_in_tracks(),
                Focus::Playlist if self.playlist_tab == 0 => self.play_selected(),
                _ => self.toggle_play(),
            },
            A::PlayPause => self.toggle_play(),
            A::Stop => self.stop(),
            A::Prev => self.step(false),
            A::Next => self.step(true),
            A::Slower => self.step_speed(-1),
            A::Faster => self.step_speed(1),
            A::NormalSpeed => self.set_speed(1.0),
            A::AbMark => self.mark_ab(),
            A::AbType => self.open_ab_dialog(),
            A::Equalizer => self.open_eq(),
            A::ToggleTime => self.show_remaining = !self.show_remaining,
            A::VolumeUp => {
                self.volume = (self.volume + 5).min(100);
                self.apply_volume();
            }
            A::VolumeDown => {
                self.volume = self.volume.saturating_sub(5);
                self.apply_volume();
            }
            A::Mute => {
                self.muted = !self.muted;
                self.apply_volume();
            }
            A::Shuffle => self.toggle_shuffle(),
            A::Repeat => self.cycle_repeat(),
            A::SeekBack => self.seek_by(-5.0),
            A::SeekForward => self.seek_by(5.0),

            A::AddToPlaylist => {
                if let Focus::Library(pane) = self.focus {
                    self.add_to_playlist(pane)
                }
            }
            A::PlayNext => self.enqueue(),
            A::EditTags => self.open_tags(),
            A::BulkTags => self.bulk_tags(),
            A::Visual => self.start_visual(false),
            A::VisualAll => self.start_visual(true),
            A::Search => self.start_search(),
            A::NextMatch => self.next_match(true),
            A::PrevMatch => self.next_match(false),
            A::ClearSearch => self.browser.clear_query(&self.lib),
            A::ArtistMode => self.browser.toggle_mode(&self.lib),
            A::SortTitle => self.browser.set_album_sort(&self.lib, AlbumSort::Title),
            A::SortYear => self.browser.set_album_sort(&self.lib, AlbumSort::Year),
            A::Rescan => self.rescan(),
            // Side-scroll the track table's columns. `draw` clamps the
            // offset to what's actually worth scrolling to.
            A::ColumnsLeft => self.track_col = self.track_col.saturating_sub(1),
            A::ColumnsRight => self.track_col += 1,
            A::SortTracks => self.browser.next_track_sort(&self.lib),
            A::Seek0 => self.seek_fraction(0),
            A::Seek1 => self.seek_fraction(1),
            A::Seek2 => self.seek_fraction(2),
            A::Seek3 => self.seek_fraction(3),
            A::Seek4 => self.seek_fraction(4),
            A::Seek5 => self.seek_fraction(5),
            A::Seek6 => self.seek_fraction(6),
            A::Seek7 => self.seek_fraction(7),
            A::Seek8 => self.seek_fraction(8),
            A::Seek9 => self.seek_fraction(9),
            A::ReverseTracks => self.browser.flip_track_sort(&self.lib),
            A::AlbumNext => self.jump_album(true),
            A::AlbumPrev => self.jump_album(false),
            A::FindLetter => self.start_find_letter(true),
            A::FindLetterBack => self.start_find_letter(false),

            A::SavePlaylist => self.save_playlist(),
            A::SaveAs => self.open_save_as(),
            A::ClearPlaylist => self.clear_playlist(),
            A::ClosePlaylist => self.close_playlist(false),
            A::PlaylistCut => self.cut_playlist(),
            A::PlaylistPasteAfter => self.paste_playlist(true),
            A::PlaylistPasteBefore => self.paste_playlist(false),
            A::PlaylistMoveDown => self.move_in_playlist(false),
            A::PlaylistMoveUp => self.move_in_playlist(true),
            A::PlaylistFind => self.start_pl_search(),
            // With no match colors to clear, the library's search.
            A::PlaylistClearFind if self.pl_query.is_empty() => self.browser.clear_query(&self.lib),
            A::PlaylistClearFind => self.pl_query.clear(),
            A::ManageLoad => self.load_saved(false, false),
            A::ManageAppend => self.load_saved(true, false),
            A::ManageRename => self.open_rename(),
            A::ManageDelete => self.ask_delete_saved(),

            A::RadioPlay => self.enter_in_radio(),
            A::RadioAdd => self.open_station_edit(None),
            A::RadioEdit => {
                if let Some(i) = self.selected_station() {
                    self.open_station_edit(Some(i))
                }
            }
            A::RadioDelete => self.confirm_delete = self.selected_station(),
            A::RadioMoveDown => self.move_station(1),
            A::RadioMoveUp => self.move_station(-1),
            A::RadioRecord => self.toggle_recording(false),
            A::RadioRecordBack => self.toggle_recording(true),

            A::CopyLink => self.copy_link(),
            A::PlayClipboard => self.play_clipboard(),
            A::YoutubeSearch => self.start_yt_search(),
            A::YoutubeProfile => self.quick_yt_profile(),
            A::YoutubeNextProfile => self.next_yt_profile(),
            A::YoutubeReload => self.reload_yt_lists(),
            A::YoutubePlay if self.yt_showing_found() => self.open_found(),
            A::YoutubePlay => self.play_song(),
            A::YoutubeAdd if self.yt_showing_found() => {
                self.status = t!("Open the playlist first (Enter), then add its songs").into()
            }
            A::YoutubeAdd => self.add_song(),
            A::YoutubeFilter => self.start_yt_filter(),
            A::YoutubeClearFilter => self.clear_yt_filter(),

            A::Settings => self.open_settings(),
            A::NextVisualizer => self.next_visualizer(),
            A::ToggleLyrics => self.toggle_lyrics(),
            A::CorrectLyrics => self.open_lyrics_dialog(),
            A::BpmColumn => self.toggle_bpm_column(),
            A::NextTheme => self.cycle_theme(),
            A::Help => self.open_help(),
            // Don't cut the music off by accident: ask first if it's playing.
            A::Quit if self.playing => self.confirm_quit = true,
            A::Quit => self.quit = true,
            A::RadioNothing | A::YoutubeNothing => {}
        }
    }

    /// Whether a dialog is open over the screen.
    pub(crate) fn dialog_open(&self) -> bool {
        self.confirm_quit
            || self.help.is_some()
            || self.settings_dialog.is_some()
            || self.tag_edit.is_some()
            || self.name_dialog.is_some()
            || self.ab_dialog.is_some()
            || self.lyrics_dialog.is_some()
            || self.eq_dialog.is_some()
            || self.confirm.is_some()
            || self.station_edit.is_some()
            || self.confirm_delete.is_some()
    }
}
