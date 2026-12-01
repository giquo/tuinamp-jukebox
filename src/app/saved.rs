use crate::app::*;
use crate::ui::widgets::Field;
use crate::util::*;
use std::{collections::HashMap, path::PathBuf};

use crate::playlist::{Entry, Playlist};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// Changed since it was loaded or saved. An Untitled playlist counts
    /// as changed as soon as it has tracks.
    pub(crate) fn playlist_dirty(&self) -> bool {
        match self.playlist_name {
            None => !self.playlist.is_empty(),
            Some(_) => !self.playlist.entries.iter().map(|e| &e.path).eq(self.playlist_saved.iter()),
        }
    }

    /// Read the playlists folder again, keeping the selection on `select`
    /// (a name) if given, else near where it was.
    pub(crate) fn refresh_saved(&mut self, select: Option<&str>) {
        self.saved = crate::playlist::saved::list(&self.playlists_dir);
        let n = self.saved.len();
        let at = select
            .and_then(|name| self.saved.iter().position(|s| s.name == name))
            .or(self.saved_state.selected().map(|i| i.min(n.saturating_sub(1))));
        self.saved_state.select(if n == 0 { None } else { at.or(Some(0)) });
    }

    pub(crate) fn selected_saved(&self) -> Option<&crate::playlist::saved::SavedList> {
        self.saved_state.selected().and_then(|i| self.saved.get(i))
    }

    /// Ctrl+s / `␣ p s` / Save: write over the playlist it came from. An
    /// Untitled one asks for a name instead.
    pub(crate) fn save_playlist(&mut self) {
        match self.playlist_name.clone() {
            None => self.open_save_as(),
            Some(_) if !self.playlist_dirty() => self.status = t!("No changes to save").into(),
            Some(name) => {
                self.write_playlist(&name);
            }
        }
    }

    /// `␣ p a` / Save as: ask for a name.
    pub(crate) fn open_save_as(&mut self) {
        if self.playlist.is_empty() {
            self.status = t!("The playlist is empty: add some tracks first").into();
            return;
        }
        self.name_dialog = Some(NameDialog {
            field: Field::new(self.playlist_name.as_deref().unwrap_or("")),
            rename: None,
            replace: None,
            error: None,
        });
    }

    /// `R` / Rename on the Manage tab.
    pub(crate) fn open_rename(&mut self) {
        let Some(name) = self.selected_saved().map(|s| s.name.clone()) else { return };
        self.name_dialog = Some(NameDialog {
            field: Field::new(&name),
            rename: Some(name),
            replace: None,
            error: None,
        });
    }

    /// Save the playlist as `name`; it becomes the one it's "from".
    pub(crate) fn write_playlist(&mut self, name: &str) -> bool {
        match crate::playlist::saved::write(&self.playlists_dir, name, &self.playlist.entries) {
            Ok(_) => {
                self.playlist_name = Some(name.to_string());
                self.playlist_saved = self.playlist.entries.iter().map(|e| e.path.clone()).collect();
                self.refresh_saved(Some(name));
                let n = self.playlist.len();
                self.status = if n == 1 {
                    t!("Saved “{name}” · 1 track", name = name)
                } else {
                    t!("Saved “{name}” · {n} tracks", name = name, n = n)
                };
                true
            }
            Err(e) => {
                self.status = t!("Couldn't save “{name}”: {e}", name = name, e = e);
                false
            }
        }
    }

    /// Keys while the name dialog is open.
    pub(crate) fn on_name_key(&mut self, key: KeyEvent) {
        let Some(d) = &mut self.name_dialog else { return };
        if d.replace.is_some() {
            match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => self.submit_name(true),
                KeyCode::Char('n' | 'N') | KeyCode::Esc => d.replace = None,
                _ => {}
            }
            return;
        }
        d.error = None;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let field = &mut d.field;
        let len = field.text.chars().count();
        match key.code {
            KeyCode::Esc => self.name_dialog = None,
            KeyCode::Enter => self.submit_name(false),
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

    /// Enter in the name dialog. `replace`: the user said yes to writing
    /// over a playlist with that name.
    pub(crate) fn submit_name(&mut self, replace: bool) {
        let Some(d) = &mut self.name_dialog else { return };
        let name = match crate::playlist::saved::clean_name(&d.field.text) {
            Ok(n) => n,
            Err(e) => {
                d.error = Some(e);
                return;
            }
        };
        // Names are compared ignoring case, so "Mix" and "mix" don't end
        // up as two files that look the same.
        let taken = self
            .saved
            .iter()
            .find(|s| s.name.to_lowercase() == name.to_lowercase())
            .map(|s| (s.name.clone(), s.path.clone()));
        match d.rename.clone() {
            Some(old) => {
                if name == old {
                    self.name_dialog = None;
                    return;
                }
                if let Some((other, _)) = taken.as_ref().filter(|(n, _)| *n != old) {
                    d.error = Some(t!("There's already a playlist called “{other}”", other = other));
                    return;
                }
                let from = crate::playlist::saved::file_for(&self.playlists_dir, &old);
                let to = crate::playlist::saved::file_for(&self.playlists_dir, &name);
                if let Err(e) = std::fs::rename(&from, &to) {
                    d.error = Some(t!("Couldn't rename it: {e}", e = e));
                    return;
                }
                self.name_dialog = None;
                if self.playlist_name.as_deref() == Some(old.as_str()) {
                    self.playlist_name = Some(name.clone());
                }
                self.refresh_saved(Some(&name));
                self.status = t!("Renamed “{old}” to “{name}”", old = old, name = name);
            }
            None => {
                let same = self.playlist_name.as_deref() == taken.as_ref().map(|(n, _)| n.as_str());
                if let Some((other, _)) = &taken
                    && !replace
                    && !same
                {
                    d.replace = Some(other.clone());
                    return;
                }
                if self.write_playlist(&name) {
                    // Replaced one spelled differently: drop the old file.
                    if let Some((other, path)) = taken
                        && other != name
                    {
                        let _ = std::fs::remove_file(path);
                        self.refresh_saved(Some(&name));
                    }
                    self.name_dialog = None;
                }
            }
        }
    }

    /// A saved playlist's tracks, and how many of their files are missing.
    pub(crate) fn read_saved(&self, path: &std::path::Path) -> std::io::Result<(Vec<Entry>, usize)> {
        let items = crate::playlist::saved::read(path)?;
        // YouTube songs that aren't downloaded yet aren't missing: they're
        // fetched when they play.
        let missing = items.iter().filter(|i| !i.path.exists() && !crate::youtube::is_youtube(&i.path)).count();
        let by_path: HashMap<&PathBuf, &crate::library::Item> =
            self.lib.items.iter().map(|it| (&it.track.path, it)).collect();
        let entries = items
            .into_iter()
            .map(|item| match by_path.get(&item.path) {
                Some(it) => Entry::from_item(it),
                None => {
                    // Not in the library: what the file says about it.
                    let (artist, title) = match &item.label {
                        Some(l) => crate::playlist::saved::split_label(l),
                        None => (String::new(), file_name(&item.path)),
                    };
                    Entry {
                        title,
                        artist,
                        album: String::new(),
                        duration_ms: item.secs.unwrap_or(0) as u32 * 1000,
                        bitrate: None,
                        sample_rate: None,
                        path: item.path,
                    }
                }
            })
            .collect();
        Ok((entries, missing))
    }

    /// Enter / Load (replace the playlist) or `a` / Append on the Manage tab.
    pub(crate) fn load_saved(&mut self, append: bool, confirmed: bool) {
        let Some(list) = self.selected_saved() else { return };
        let (name, path) = (list.name.clone(), list.path.clone());
        if !append && !confirmed && self.playlist_dirty() && !self.playlist.is_empty() {
            self.confirm = Some(Confirm::Load(name));
            return;
        }
        let (entries, missing) = match self.read_saved(&path) {
            Ok(r) => r,
            Err(e) => {
                self.status = t!("Couldn't read “{name}”: {e}", name = name, e = e);
                return;
            }
        };
        let missing_note = match missing {
            0 => String::new(),
            n => t!(" · {n} missing", n = n),
        };
        if append {
            let n = self.playlist.add(entries);
            self.status = t!("Added {n} tracks from “{name}”{missing_note}", n = n, name = name, missing_note = missing_note);
            if self.playlist_state.selected().is_none() {
                self.playlist_state.select(self.playlist.current);
            }
            return;
        }
        self.detach_playing();
        self.playlist = Playlist::default();
        self.playlist.add(entries);
        self.playlist_name = Some(name.clone());
        self.playlist_saved = self.playlist.entries.iter().map(|e| e.path.clone()).collect();
        self.playlist_state.select((!self.playlist.is_empty()).then_some(0));
        *self.playlist_state.offset_mut() = 0;
        self.go_to_tab(0);
        let n = self.playlist.len();
        self.status = if n == 1 {
            t!("Loaded “{name}” · 1 track", name = name) + &missing_note
        } else {
            t!("Loaded “{name}” · {n} tracks", name = name, n = n) + &missing_note
        };
    }

    /// `d` / Delete on the Manage tab: ask first.
    pub(crate) fn ask_delete_saved(&mut self) {
        if let Some(name) = self.selected_saved().map(|s| s.name.clone()) {
            self.confirm = Some(Confirm::Delete(name));
        }
    }

    pub(crate) fn press(&mut self, b: PlButton) {
        match b {
            PlButton::Save => self.save_playlist(),
            PlButton::SaveAs => self.open_save_as(),
            PlButton::Load => self.load_saved(false, false),
            PlButton::Append => self.load_saved(true, false),
            PlButton::Rename => self.open_rename(),
            PlButton::Delete => self.ask_delete_saved(),
            PlButton::ClearQueue => self.clear_queue(),
        }
    }
}
