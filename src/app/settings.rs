use crate::app::*;
use crate::ui::widgets::Field;
use std::path::PathBuf;

use crate::ui::settings_dialog::{FolderInfo, SettingsDialog};
use crate::ui::theme_edit::ThemeEditor;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// `T`: the next theme, staying with light or dark ones. To switch
    /// between them, pick one in Settings (`␣ ,`).
    pub(crate) fn cycle_theme(&mut self) {
        self.theme = crate::ui::theme::next_alike(self.theme);
        let kind = if self.t().light { t!("light") } else { t!("dark") };
        self.status = t!("Theme: {name} · {kind} themes · ␣ , for all", name = self.t().name, kind = kind);
    }

    pub(crate) fn open_settings(&mut self) {
        self.settings_dialog = Some(SettingsDialog::new(self.theme));
    }

    /// Keys while the Settings dialog is open.
    pub(crate) fn on_settings_key(&mut self, key: KeyEvent) {
        use crate::ui::settings_dialog::{
            BACK_MINUTES, CLEAN, LIBRARY, PLAYBACK, PROFILE, RADIO, RECORD_DIR, SC_USER, TABS, THEME, YOUTUBE,
        };
        let themes_dir = self.themes_dir();
        let Some(d) = &mut self.settings_dialog else { return };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        d.error = None;

        // Making or changing a theme of yours.
        if let Some(ed) = &mut d.theme_edit {
            ed.error = None;
            match key.code {
                KeyCode::Esc if ed.path_anchor.is_some() => ed.path_anchor = None,
                KeyCode::Esc => d.theme_edit = None,
                KeyCode::Enter => self.save_theme_edit(),
                KeyCode::Char('s') if ctrl => self.save_theme_edit(),
                KeyCode::Tab | KeyCode::Down => ed.move_row(1),
                KeyCode::BackTab | KeyCode::Up => ed.move_row(-1),
                _ if ed.row == crate::ui::theme_edit::FILE => match key.code {
                    KeyCode::Char('h') | KeyCode::Left => ed.move_path(-1),
                    KeyCode::Char('l') | KeyCode::Right => ed.move_path(1),
                    KeyCode::Char('b') => ed.move_path(-10),
                    KeyCode::Char('w') => ed.move_path(10),
                    KeyCode::Char('0') | KeyCode::Home => ed.move_path(isize::MIN / 2),
                    KeyCode::Char('$') | KeyCode::End => ed.move_path(isize::MAX / 2),
                    KeyCode::Char('v') => {
                        ed.path_anchor = if ed.path_anchor.is_some() { None } else { Some(ed.path_cursor) }
                    }
                    KeyCode::Char('y') => {
                        let text = ed.yanked();
                        ed.path_anchor = None;
                        self.status = match crate::system::clipboard::copy(&text) {
                            Ok(_) => t!("Copied {text}", text = text),
                            Err(e) => t!("Couldn't copy: {e}", e = e),
                        };
                    }
                    _ => {}
                },
                _ => {
                    if let Some(field) = ed.field() {
                        field.edit(key);
                    }
                }
            }
            return;
        }
        // "Delete this theme of yours?"
        if let Some(i) = d.confirm_delete_theme {
            match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => {
                    d.confirm_delete_theme = None;
                    self.delete_theme(i);
                }
                KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => d.confirm_delete_theme = None,
                _ => {}
            }
            return;
        }

        // Typing a folder's path.
        let page = d.page();
        if let Some(field) = &mut d.adding {
            let len = field.text.chars().count();
            match key.code {
                KeyCode::Esc => {
                    d.adding = None;
                    self.end_quick_settings();
                }
                KeyCode::Enter if page == RADIO => self.set_record_dir(),
                KeyCode::Enter if page == YOUTUBE && d.yt_row == SC_USER => {
                    self.set_sc_user();
                    self.end_quick_settings();
                }
                KeyCode::Enter if page == YOUTUBE => {
                    self.set_yt_profile();
                    self.end_quick_settings();
                }
                KeyCode::Enter => self.add_music_dir(),
                // A SoundCloud name isn't a path.
                KeyCode::Tab if page == YOUTUBE && d.yt_row == SC_USER => {}
                KeyCode::Tab => {
                    let files = page == YOUTUBE;
                    if crate::ui::settings_dialog::complete(field, files) == 0 {
                        d.error = Some(if files { t!("No file starts like that") } else { t!("No folder starts like that") }.into());
                    }
                }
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
            return;
        }
        // Choosing the YouTube profile.
        if let Some(picker) = &mut d.picker {
            match key.code {
                KeyCode::Char('j') | KeyCode::Down => picker.move_by(1),
                KeyCode::Char('k') | KeyCode::Up => picker.move_by(-1),
                KeyCode::Char('g') | KeyCode::Home => picker.move_by(isize::MIN / 2),
                KeyCode::Char('G') | KeyCode::End => picker.move_by(isize::MAX / 2),
                KeyCode::Enter | KeyCode::Char(' ') => self.choose_yt_profile(),
                KeyCode::Esc | KeyCode::Char('q' | 'h') | KeyCode::Left => d.picker = None,
                _ => {}
            }
            return self.end_quick_settings();
        }
        // "Delete the whole YouTube cache?"
        if d.confirm_clear {
            match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => self.clear_yt_cache(),
                KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => d.confirm_clear = false,
                _ => {}
            }
            return;
        }
        // "Remove this folder?"
        if let Some(i) = d.confirm_remove {
            match key.code {
                KeyCode::Char('y' | 'Y' | 'd') | KeyCode::Enter => {
                    d.confirm_remove = None;
                    self.remove_music_dir(i);
                }
                KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => d.confirm_remove = None,
                _ => {}
            }
            return;
        }

        let folders = self.music_dirs.len();
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.settings_dialog = None,
            // On a cached song, h / l scroll its name instead (Tab still
            // goes to the next tab).
            KeyCode::Char('h') | KeyCode::Left if d.page() == YOUTUBE && d.yt_selected().is_some() => d.scroll_yt(-4),
            KeyCode::Char('l') | KeyCode::Right if d.page() == YOUTUBE && d.yt_selected().is_some() => d.scroll_yt(4),
            KeyCode::Tab | KeyCode::Char('l') | KeyCode::Right => d.tab = (d.tab + 1) % TABS.len(),
            KeyCode::BackTab | KeyCode::Char('h') | KeyCode::Left => {
                d.tab = (d.tab + TABS.len() - 1) % TABS.len()
            }
            KeyCode::Char(c @ '1'..='5') => d.tab = c as usize - '1' as usize,
            // General: one list across its three sections.
            _ if matches!(d.page(), LIBRARY | RADIO | PLAYBACK)
                && matches!(
                    key.code,
                    KeyCode::Char('j' | 'k' | 'g' | 'G') | KeyCode::Down | KeyCode::Up | KeyCode::Home | KeyCode::End
                ) =>
            {
                let delta = match key.code {
                    KeyCode::Char('j') | KeyCode::Down => 1,
                    KeyCode::Char('k') | KeyCode::Up => -1,
                    KeyCode::Char('g') | KeyCode::Home => isize::MIN / 2,
                    _ => isize::MAX / 2,
                };
                d.move_general(delta, folders);
            }
            _ if d.page() == crate::ui::settings_dialog::LANGUAGE => match key.code {
                KeyCode::Char('j') | KeyCode::Down => d.language = (d.language + 1).min(crate::i18n::Lang::ALL.len() - 1),
                KeyCode::Char('k') | KeyCode::Up => d.language = d.language.saturating_sub(1),
                KeyCode::Char('g') | KeyCode::Home => d.language = 0,
                KeyCode::Char('G') | KeyCode::End => d.language = crate::i18n::Lang::ALL.len() - 1,
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let lang = crate::i18n::Lang::ALL[d.language];
                    self.set_language(lang);
                }
                _ => {}
            },
            _ if d.page() == YOUTUBE => match key.code {
                KeyCode::Char('j') | KeyCode::Down => d.move_yt(1),
                KeyCode::Char('k') | KeyCode::Up => d.move_yt(-1),
                KeyCode::PageDown => d.move_yt(10),
                KeyCode::PageUp => d.move_yt(-10),
                KeyCode::Char('g') | KeyCode::Home => d.move_yt(isize::MIN / 2),
                KeyCode::Char('G') | KeyCode::End => d.move_yt(isize::MAX / 2),
                KeyCode::Enter | KeyCode::Char('e') if d.yt_row == PROFILE => {
                    d.picker = Some(crate::ui::settings_dialog::ProfilePicker::new(&self.yt_profile));
                }
                KeyCode::Char('d') | KeyCode::Delete if d.yt_row == PROFILE => {
                    if !self.yt_profile.is_empty() {
                        self.use_yt_profile(String::new());
                    }
                }
                KeyCode::Enter | KeyCode::Char('e') if d.yt_row == SC_USER => d.adding = Some(Field::new(&self.sc_user)),
                KeyCode::Char('d') | KeyCode::Delete if d.yt_row == SC_USER => self.use_sc_user(String::new()),
                KeyCode::Char('+' | '=') if d.yt_row == CLEAN => self.change_clean_days(1),
                KeyCode::Char('-') if d.yt_row == CLEAN => self.change_clean_days(-1),
                KeyCode::Char('d') | KeyCode::Delete if d.yt_row > CLEAN => self.delete_cached(),
                KeyCode::Char('D') if d.yt_cache.as_ref().is_some_and(|c| !c.is_empty()) => d.confirm_clear = true,
                KeyCode::Char('u') => d.yt_cache = None,
                KeyCode::Char('s') => d.next_yt_sort(),
                KeyCode::Char('S') => d.flip_yt_sort(),
                _ => {}
            },
            _ if d.page() == PLAYBACK && d.playback_row == crate::ui::settings_dialog::LARRY_ANIMATION => match key.code {
                KeyCode::Enter | KeyCode::Char(' ' | '+' | '=' | '-' | 'd') | KeyCode::Delete => self.toggle_larry(),
                _ => {}
            },
            _ if d.page() == PLAYBACK && d.playback_row == crate::ui::settings_dialog::UPDATE_CHECK => match key.code {
                KeyCode::Enter | KeyCode::Char(' ' | '+' | '=' | '-' | 'd') | KeyCode::Delete => self.toggle_update_check(),
                _ => {}
            },
            _ if d.page() == PLAYBACK => match key.code {
                KeyCode::Char('+' | '=') => self.change_fade(1),
                KeyCode::Char('-') => self.change_fade(-1),
                KeyCode::Char('d') | KeyCode::Delete => self.change_fade(i32::MIN / 2),
                _ => {}
            },
            _ if d.page() == RADIO => match key.code {
                KeyCode::Enter | KeyCode::Char('e') if d.radio_row == RECORD_DIR => {
                    let dir = self.record_dir.clone().unwrap_or_else(crate::radio::record::default_dir);
                    d.adding = Some(Field::new(&crate::ui::settings_dialog::tilde(&dir)));
                }
                KeyCode::Char('d') | KeyCode::Delete if d.radio_row == RECORD_DIR => {
                    self.record_dir = None;
                    let dir = crate::ui::settings_dialog::tilde(&crate::radio::record::default_dir());
                    self.status = t!("Recordings go to {dir} (the default)", dir = dir);
                }
                KeyCode::Char('+' | '=') | KeyCode::Enter if d.radio_row == BACK_MINUTES => {
                    self.change_back_minutes(1)
                }
                KeyCode::Char('-') if d.radio_row == BACK_MINUTES => self.change_back_minutes(-1),
                _ => {}
            },
            _ if d.page() == THEME => match key.code {
                KeyCode::Char('j') | KeyCode::Down => d.move_theme(1),
                KeyCode::Char('k') | KeyCode::Up => d.move_theme(-1),
                KeyCode::PageDown => d.move_theme(10),
                KeyCode::PageUp => d.move_theme(-10),
                KeyCode::Char('g') | KeyCode::Home => d.move_theme(isize::MIN / 2),
                KeyCode::Char('G') | KeyCode::End => d.move_theme(isize::MAX / 2),
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let pick = d.theme;
                    self.apply_theme(pick);
                }
                KeyCode::Char('i') => self.set_glyphs(self.glyphs.next()),
                KeyCode::Char('n') => {
                    d.theme_edit = Some(ThemeEditor::new(themes_dir, t!("My theme"), None))
                }
                KeyCode::Char('c') => {
                    let from = crate::ui::theme::get(d.theme);
                    d.theme_edit = Some(ThemeEditor::new(themes_dir, &t!("{name} copy", name = from.name), Some(from)));
                }
                KeyCode::Char('e') | KeyCode::Char('d') | KeyCode::Delete => {
                    let th = crate::ui::theme::get(d.theme);
                    if th.file.is_none() {
                        d.error = Some(t!("{name} is built in, so it can't be changed: c makes a copy you can", name = th.name));
                    } else if key.code == KeyCode::Char('e') {
                        d.theme_edit = Some(ThemeEditor::edit(themes_dir, th));
                    } else {
                        d.confirm_delete_theme = Some(d.theme);
                    }
                }
                _ => {}
            },
            _ if d.page() == LIBRARY => match key.code {
                KeyCode::Char('a') => d.adding = Some(Field::new("~/")),
                KeyCode::Enter if d.folder == folders => d.adding = Some(Field::new("~/")),
                KeyCode::Char('d') | KeyCode::Delete if d.folder < folders => {
                    if folders == 1 {
                        d.error = Some(t!("That's the only folder; add another one first").into());
                    } else {
                        d.confirm_remove = Some(d.folder);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Enter in the recordings folder's field. Empty, or the default
    /// folder itself, means the default (so it follows ~/Music if that moves).
    pub(crate) fn set_record_dir(&mut self) {
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(field) = &d.adding else { return };
        let tilde = crate::ui::settings_dialog::tilde;
        if field.text.trim().is_empty() {
            d.adding = None;
            self.record_dir = None;
            self.status = format!("Recordings go to {} (the default)", tilde(&crate::radio::record::default_dir()));
            return;
        }
        let path = crate::ui::settings_dialog::expand(&field.text);
        if path.exists() && !path.is_dir() {
            d.error = Some(t!("{path} is a file, not a folder", path = tilde(&path)));
            return;
        }
        d.adding = None;
        let note = if path.is_dir() { "" } else { t!(" (created on the first recording)") };
        self.status = t!("Recordings go to {folder}{note}", folder = tilde(&path), note = note);
        self.record_dir = (path != crate::radio::record::default_dir()).then_some(path);
    }

    /// `-` / `+` on "From back": minutes R reaches back, 1 to the most
    /// the radio keeps.
    pub(crate) fn change_back_minutes(&mut self, delta: i32) {
        let max = crate::radio::record::MAX_BACK_MINUTES as i32;
        self.record_back_minutes = (self.record_back_minutes as i32 + delta).clamp(1, max) as u32;
        let note = if self.live.is_some() { t!(" · from the next station you tune in") } else { "" };
        self.status = t!("R records from {minutes} min back{note}", minutes = self.record_back_minutes, note = note);
    }

    /// Enter on "Larry moves": his blinks and smiles on or off.
    pub(crate) fn toggle_larry(&mut self) {
        self.larry_animation = !self.larry_animation;
        self.status = if self.larry_animation {
            t!("Larry blinks and smiles while music plays").into()
        } else {
            t!("Larry keeps still").into()
        };
    }

    /// `-` / `+` on a Playback row: `delta` tenths of a second, 0 to 5 s.
    pub(crate) fn change_fade(&mut self, delta: i32) {
        let Some(d) = &self.settings_dialog else { return };
        let crossfade = d.playback_row == crate::ui::settings_dialog::CROSSFADE;
        let v = if crossfade { &mut self.crossfade } else { &mut self.fade_out };
        *v = (*v as i32).saturating_add(delta).clamp(0, crate::config::settings::MAX_FADE as i32) as u16;
        let secs = crate::config::settings::tenths(*v);
        self.status = match (crossfade, *v) {
            (true, 0) => t!("Crossfade off").into(),
            (true, _) => t!("Crossfade {secs} s", secs = secs),
            (false, 0) => t!("Pause and stop at once (no fade out)").into(),
            (false, _) => t!("Fade out {secs} s on pause and stop", secs = secs),
        };
    }

    pub(crate) fn apply_theme(&mut self, i: usize) {
        self.theme = i;
        self.status = t!("Theme: {name}", name = self.t().name);
    }

    /// `~/.config/tuinamp/themes/`.
    pub(crate) fn themes_dir(&self) -> PathBuf {
        crate::ui::theme::user_dir(&self.settings_files.config_dir())
    }

    /// Read your themes again after one was saved or deleted, keeping the
    /// theme in use (by name: `renamed` is its new one, if it changed) and
    /// selecting `select` in the list. Gives the first file that couldn't
    /// be read, if any.
    pub(crate) fn reload_themes(&mut self, renamed: Option<(&str, &str)>, select: Option<&str>) -> Option<String> {
        let mut current = self.t().name.to_string();
        if let Some((old, new)) = renamed
            && old == current
        {
            current = new.to_string();
            if let Err(e) = crate::config::settings::rename_theme(&self.settings_files, old, new) {
                return Some(t!("Couldn't save settings: {e}", e = e));
            }
        }
        let problems = crate::ui::theme::load_user(&self.themes_dir());
        self.theme = crate::ui::theme::named(&current).unwrap_or(0);
        if let Some(d) = &mut self.settings_dialog {
            d.theme = select.and_then(crate::ui::theme::named).unwrap_or(self.theme);
        }
        problems.into_iter().next()
    }

    /// Enter in the theme editor: write the file and use the new colors.
    pub(crate) fn save_theme_edit(&mut self) {
        let Some(ed) = self.settings_dialog.as_mut().and_then(|d| d.theme_edit.as_mut()) else { return };
        let name = ed.name.text.trim().to_string();
        let taken = crate::ui::theme::named(&name).is_some_and(|i| Some(crate::ui::theme::get(i).name.as_ref()) != ed.editing.as_deref());
        let colors = ed.parsed();
        let err = if name.is_empty() {
            Some(t!("Give it a name").to_string())
        } else if taken {
            Some(t!("There's already a theme called {name}", name = name))
        } else {
            colors.err().map(|role| t!("{role} isn't a color like #89b4fa", role = role))
        };
        if let Some(e) = err {
            ed.error = Some(e);
            return;
        }
        let path = ed.path();
        let text = crate::ui::theme::file_text(&name, &colors.expect("checked above"));
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, text));
        if let Err(e) = written {
            ed.error = Some(t!("Couldn't save {file}: {e}", file = path.display(), e = e));
            return;
        }
        let old = ed.editing.clone();
        if let Some(d) = &mut self.settings_dialog {
            d.theme_edit = None;
        }
        let problem = self.reload_themes(old.as_deref().map(|o| (o, name.as_str())), Some(&name));
        self.status =
            problem.unwrap_or_else(|| t!("Saved the theme {name} to {file}", name = name, file = crate::ui::settings_dialog::tilde(&path)));
    }

    /// `y` on "Delete this theme?": remove its file.
    pub(crate) fn delete_theme(&mut self, i: usize) {
        let th = crate::ui::theme::get(i);
        let Some(path) = &th.file else { return };
        if let Err(e) = std::fs::remove_file(path) {
            self.status = t!("Couldn't delete {file}: {e}", file = path.display(), e = e);
            return;
        }
        let name = th.name.to_string();
        let problem = self.reload_themes(None, None);
        self.status = problem.unwrap_or_else(|| t!("Deleted the theme {name}", name = name));
    }

    /// Settings → Language: every text in it from the next frame on.
    pub(crate) fn set_language(&mut self, lang: crate::i18n::Lang) {
        crate::i18n::set(lang);
        self.status = lang.name().to_string();
    }

    pub(crate) fn set_glyphs(&mut self, mode: crate::ui::glyphs::Mode) {
        self.glyphs = mode;
        self.status = t!("Icons: {icons}", icons = mode.label());
    }

    /// Enter in the path field: check the folder, add it, rescan.
    pub(crate) fn add_music_dir(&mut self) {
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(field) = &d.adding else { return };
        let path = crate::ui::settings_dialog::expand(&field.text);
        let err = if field.text.trim().is_empty() {
            Some(t!("Type a folder's path").to_string())
        } else if !path.is_dir() {
            Some(t!("{path} isn't a folder", path = crate::ui::settings_dialog::tilde(&path)))
        } else {
            // Overlapping folders would scan the same files twice over.
            let tilde = crate::ui::settings_dialog::tilde;
            self.music_dirs.iter().find_map(|have| {
                if *have == path {
                    Some(t!("Already in the list").to_string())
                } else if path.starts_with(have) {
                    Some(t!("Already scanned, as part of {folder}", folder = tilde(have)))
                } else if have.starts_with(&path) {
                    Some(t!("{folder} is inside it; remove that one first", folder = tilde(have)))
                } else {
                    None
                }
            })
        };
        if let Some(e) = err {
            d.error = Some(e);
            return;
        }
        d.adding = None;
        self.status = t!("Added {folder} · scanning", folder = crate::ui::settings_dialog::tilde(&path));
        self.music_dirs.push(path);
        d.folder = self.music_dirs.len() - 1;
        self.use_music_dirs();
    }

    pub(crate) fn remove_music_dir(&mut self, i: usize) {
        if i >= self.music_dirs.len() || self.music_dirs.len() == 1 {
            return;
        }
        let gone = self.music_dirs.remove(i);
        self.status = t!("Removed {folder} · scanning", folder = crate::ui::settings_dialog::tilde(&gone));
        if let Some(d) = &mut self.settings_dialog {
            d.folder = d.folder.min(self.music_dirs.len() - 1);
        }
        self.use_music_dirs();
    }

    /// The saved folders changed: scan those from now on. The scan drops
    /// tracks from folders no longer listed and reads the new ones.
    pub(crate) fn use_music_dirs(&mut self) {
        self.roots = self.music_dirs.clone();
        self.roots_from_cli = false;
        self.rescan();
    }

    /// Each saved folder with its track count, for the Library tab.
    pub(crate) fn folder_info(&self) -> Vec<FolderInfo> {
        let mut counts = vec![0; self.music_dirs.len()];
        for item in &self.lib.items {
            if let Some(i) = self.music_dirs.iter().position(|d| item.track.path.starts_with(d)) {
                counts[i] += 1;
            }
        }
        self.music_dirs
            .iter()
            .zip(counts)
            .map(|(path, tracks)| FolderInfo { path: path.clone(), tracks, exists: path.is_dir() })
            .collect()
    }

    /// A tap in the Settings dialog: select a row; tap it again to use it.
    pub(crate) fn on_settings_tap(&mut self, hit: Hit) {
        use crate::ui::settings_dialog::{LIBRARY, PLAYBACK, RADIO, RECORD_DIR, THEME, YOUTUBE};
        let folders = self.music_dirs.len();
        let Some(d) = &mut self.settings_dialog else { return };
        if let (Some(picker), Hit::SettingsRow(i)) = (&mut d.picker, hit) {
            if i < picker.rows() {
                if picker.row == i {
                    self.choose_yt_profile();
                    self.end_quick_settings();
                } else {
                    picker.row = i;
                }
            }
            return;
        }
        if d.adding.is_some() || d.confirm_remove.is_some() || d.confirm_clear || d.picker.is_some() {
            return;
        }
        match hit {
            Hit::SettingsTab(i) => d.tab = i,
            Hit::SettingsRow(i) if d.page() == crate::ui::settings_dialog::LANGUAGE => {
                if d.language == i {
                    self.set_language(crate::i18n::Lang::ALL[i]);
                } else {
                    d.language = i;
                }
            }
            Hit::SettingsRow(i) if d.page() == YOUTUBE => {
                if d.yt_row == i && i == crate::ui::settings_dialog::PROFILE {
                    d.picker = Some(crate::ui::settings_dialog::ProfilePicker::new(&self.yt_profile));
                }
                if d.yt_row == i && i == crate::ui::settings_dialog::SC_USER {
                    d.adding = Some(Field::new(&self.sc_user));
                }
                d.yt_row = i;
            }
            Hit::SettingsGlyphs(mode) => self.set_glyphs(mode),
            Hit::SettingsRow(i) if d.page() == THEME => {
                if d.theme == i {
                    self.apply_theme(i);
                } else {
                    d.theme = i;
                }
            }
            // General: rows count across its three sections. A tap on
            // the selected one acts on it, where that does something.
            Hit::SettingsRow(i) if matches!(d.page(), LIBRARY | RADIO | PLAYBACK) => {
                let again = d.general_row(folders) == i;
                d.select_general(i, folders);
                if !again {
                    return;
                }
                if d.section == LIBRARY && d.folder == folders {
                    d.adding = Some(Field::new("~/"));
                } else if d.section == RADIO && d.radio_row == RECORD_DIR {
                    let dir = self.record_dir.clone().unwrap_or_else(crate::radio::record::default_dir);
                    d.adding = Some(Field::new(&crate::ui::settings_dialog::tilde(&dir)));
                } else if d.section == PLAYBACK && d.playback_row == crate::ui::settings_dialog::LARRY_ANIMATION {
                    self.toggle_larry();
                } else if d.section == PLAYBACK && d.playback_row == crate::ui::settings_dialog::UPDATE_CHECK {
                    self.toggle_update_check();
                }
            }
            _ => {}
        }
    }
}
