use crate::app::*;
use crate::ui::widgets::*;
use crate::util::*;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
};

use crate::library::Library;
use crate::playlist::Entry;
use crate::ui::tag_edit::TagEditor;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// The files `i` edits, depending on where you are: the track, the
    /// VISUAL selection, or everything an artist or album holds.
    pub(crate) fn tag_targets(&self) -> Vec<PathBuf> {
        let b = &self.browser;
        let path = |i: &usize| self.lib.items[*i].track.path.clone();
        match self.focus {
            Focus::Library(_) if self.main_tab != 0 => Vec::new(),
            Focus::Library(2) => match &self.visual {
                Some(v) => v
                    .rows(b.sel[2])
                    .into_iter()
                    .filter_map(|r| b.tracks.get(r))
                    .map(path)
                    .collect(),
                None => b.tracks.get(b.sel[2]).map(path).into_iter().collect(),
            },
            Focus::Library(_) => b.tracks.iter().map(path).collect(),
            Focus::Playlist if self.playlist_tab == 0 => self
                .pl_rows()
                .into_iter()
                .filter_map(|i| self.playlist.entries.get(i))
                .map(|e| e.path.clone())
                .collect(),
            Focus::Player if self.radio_resume.is_none() => {
                self.queue().current_entry().map(|e| e.path.clone()).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// `i`: open the tag editor on what's selected.
    pub(crate) fn open_tags(&mut self) {
        let paths = self.tag_targets();
        if paths.is_empty() {
            self.status = t!("Nothing to edit here").into();
            return;
        }
        let mut ed = TagEditor::open(&paths);
        if ed.files.is_empty() {
            let (path, why) = &ed.unreadable[0];
            self.status = t!("Can't read the tags of {file}: {why}", file = file_name(path), why = why);
            return;
        }
        if !ed.bulk() {
            let path = &ed.files[0].path;
            ed.plays = self
                .lib
                .items
                .iter()
                .find(|it| &it.track.path == path)
                .map(|it| (it.track.play_count, it.track.last_played));
        }
        self.tag_edit = Some(ed);
    }

    /// `␣ t b`: edit the selection. In the Tracks pane without one, start
    /// selecting first (VISUAL); in the Artist or Album pane, it's all of it.
    pub(crate) fn bulk_tags(&mut self) {
        if self.visual.is_none() && self.focus == Focus::Library(2) && self.main_tab == 0 {
            self.start_visual(false);
        } else {
            self.open_tags();
        }
    }

    /// `v` (a range from here) or `V` (every track) in the Tracks pane,
    /// or the same in the playlist.
    pub(crate) fn start_visual(&mut self, all: bool) {
        if self.focus == Focus::Playlist && self.playlist_tab == 0 {
            let (Some(cursor), len) = (self.playlist_state.selected(), self.playlist.len()) else { return };
            if len == 0 {
                return;
            }
            self.pl_visual = Some(if all {
                Visual { anchor: None, picked: (0..len).collect() }
            } else {
                Visual { anchor: Some(cursor), picked: BTreeSet::new() }
            });
            return;
        }
        if self.main_tab != 0 || self.focus != Focus::Library(2) || self.browser.tracks.is_empty() {
            return;
        }
        self.visual = Some(if all {
            Visual {
                anchor: None,
                picked: (0..self.browser.tracks.len()).collect(),
            }
        } else {
            Visual {
                anchor: Some(self.browser.sel[2]),
                picked: BTreeSet::new(),
            }
        });
    }

    /// Keys in the playlist's VISUAL mode, like the Tracks pane's (see
    /// `on_visual_key`), plus cutting and moving the selection.
    pub(crate) fn on_pl_visual_key(&mut self, code: KeyCode) -> bool {
        let Some(cursor) = self.playlist_state.selected() else { return false };
        let len = self.playlist.len();
        let Some(v) = &mut self.pl_visual else { return false };
        match code {
            KeyCode::Esc => self.pl_visual = None,
            KeyCode::Char('v') => match v.anchor {
                Some(_) => v.commit(cursor),
                None => v.anchor = Some(cursor),
            },
            KeyCode::Char(' ') if v.anchor.is_some() => v.commit(cursor),
            KeyCode::Char(' ') => {
                if !v.picked.remove(&cursor) {
                    v.picked.insert(cursor);
                }
                move_table(&mut self.playlist_state, len, 1);
            }
            KeyCode::Char('V') => {
                v.anchor = None;
                v.picked = (0..len).collect();
            }
            KeyCode::Char('d') | KeyCode::Char('x') | KeyCode::Delete => self.cut_playlist(),
            KeyCode::Char('J') => self.move_in_playlist(false),
            KeyCode::Char('K') => self.move_in_playlist(true),
            KeyCode::Char('i') => self.open_tags(),
            KeyCode::Char('e') => self.enqueue(),
            _ => return false,
        }
        true
    }

    /// Keys in VISUAL mode. Returns false for the ones it leaves to the
    /// normal handling (moving, playback...).
    pub(crate) fn on_visual_key(&mut self, code: KeyCode) -> bool {
        let cursor = self.browser.sel[2];
        let Some(v) = &mut self.visual else { return false };
        match code {
            KeyCode::Esc => self.visual = None,
            // End the range (keeping it), or start a new one here.
            KeyCode::Char('v') => match v.anchor {
                Some(_) => v.commit(cursor),
                None => v.anchor = Some(cursor),
            },
            // With a range open, Space ends it; otherwise it picks or
            // unpicks this track and moves on, so a run of Spaces picks
            // a run of tracks.
            KeyCode::Char(' ') if v.anchor.is_some() => v.commit(cursor),
            KeyCode::Char(' ') => {
                if !v.picked.remove(&cursor) {
                    v.picked.insert(cursor);
                }
                self.browser.move_selection(&self.lib, 2, 1);
            }
            KeyCode::Char('V') => {
                v.anchor = None;
                v.picked = (0..self.browser.tracks.len()).collect();
            }
            KeyCode::Char('i') | KeyCode::Enter => self.open_tags(),
            KeyCode::Char('p') => self.add_to_playlist(2),
            KeyCode::Char('e') => self.enqueue(),
            _ => return false,
        }
        true
    }

    /// Keys while the tag editor is open.
    pub(crate) fn on_tag_edit_key(&mut self, key: KeyEvent) {
        use crate::ui::tag_edit::{Ask, CursorMove};
        let Some(ed) = &mut self.tag_edit else { return };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ed.saving.is_some() {
            return;
        }
        if !ed.failed.is_empty() {
            if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                self.tag_edit = None;
            }
            return;
        }
        ed.error = None;
        if let Some(ask) = &ed.ask {
            match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => match ask {
                    Ask::Save => {
                        ed.ask = None;
                        ed.start_save();
                    }
                    Ask::Discard => self.tag_edit = None,
                },
                KeyCode::Char('n' | 'N') | KeyCode::Esc => ed.ask = None,
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc if ed.dirty() => ed.ask = Some(Ask::Discard),
            KeyCode::Esc => self.tag_edit = None,
            KeyCode::Char('s') if ctrl => self.save_tags(),
            KeyCode::Enter if ed.focus == ed.last_row() => self.save_tags(),
            KeyCode::Enter | KeyCode::Tab | KeyCode::Down => ed.move_focus(1),
            KeyCode::BackTab | KeyCode::Up => ed.move_focus(-1),
            KeyCode::Char('u') if ctrl => ed.clear(),
            KeyCode::Char('r') if ctrl => ed.revert(),
            KeyCode::Char('a') if ctrl => ed.cursor(CursorMove::Home),
            KeyCode::Char('e') if ctrl => ed.cursor(CursorMove::End),
            KeyCode::Char(c) if !ctrl => ed.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => ed.backspace(),
            KeyCode::Delete => ed.delete(),
            KeyCode::Left => ed.cursor(CursorMove::Left),
            KeyCode::Right => ed.cursor(CursorMove::Right),
            KeyCode::Home => ed.cursor(CursorMove::Home),
            KeyCode::End => ed.cursor(CursorMove::End),
            _ => {}
        }
    }

    /// Ctrl+s: one track is saved straight away; several are confirmed first.
    pub(crate) fn save_tags(&mut self) {
        let Some(ed) = &mut self.tag_edit else { return };
        if !ed.dirty() {
            ed.error = Some(t!("Nothing changed yet").into());
        } else if let Some(e) = ed.pattern_error() {
            ed.error = Some(e);
        } else if !ed.bulk() {
            ed.start_save();
        } else if ed.plan().is_empty() {
            ed.error = Some(t!("Nothing to change: the files already have these values").into());
        } else {
            ed.ask = Some(crate::ui::tag_edit::Ask::Save);
        }
    }

    /// A save finished: refresh everything that shows those tags, and
    /// follow the files that were renamed. Files that failed stay listed
    /// in the dialog.
    pub(crate) fn poll_tag_save(&mut self) {
        let Some(results) = self.tag_edit.as_mut().and_then(TagEditor::poll) else {
            return;
        };
        let mut written = Vec::new();
        let mut moves = Vec::new();
        let mut failed = Vec::new();
        for d in results {
            let now = d.moved.clone().unwrap_or_else(|| d.path.clone());
            if d.written {
                written.push(now);
            }
            if let Some(to) = d.moved {
                moves.push((d.path.clone(), to));
            }
            if let Some(e) = d.error {
                failed.push((d.path, e));
            }
        }
        self.apply_saved_tags(&written, &moves);
        let (n, m) = (written.len(), moves.len());
        let mut done = match (n, m) {
            (0, 0) => t!("Nothing saved").to_string(),
            (1, 0) => t!("Saved the tags of 1 file").to_string(),
            (n, 0) => t!("Saved the tags of {n} files", n = n),
            (0, 1) => t!("Renamed 1 file").to_string(),
            (0, m) => t!("Renamed {m} files", m = m),
            (1, m) => t!("Saved the tags of 1 file, renamed {m}", m = m),
            (n, m) => t!("Saved the tags of {n} files, renamed {m}", n = n, m = m),
        };
        if failed.is_empty() {
            self.tag_edit = None;
        } else {
            done = t!("{done}; {failed} failed", done = done, failed = failed.len());
            if let Some(ed) = &mut self.tag_edit {
                ed.failed = failed;
            }
        }
        self.status = done;
    }

    /// Files were saved (`written`, at their new names) and renamed
    /// (`moves`: old, new): update the database, the library, the lists
    /// and the player with what they are now.
    pub(crate) fn apply_saved_tags(&mut self, written: &[PathBuf], moves: &[(PathBuf, PathBuf)]) {
        self.album_art.clear();
        if written.is_empty() && moves.is_empty() {
            return;
        }
        let moved: HashMap<PathBuf, PathBuf> = moves.iter().cloned().collect();
        let mv = |p: &mut PathBuf| {
            if let Some(to) = moved.get(p) {
                *p = to.clone();
            }
        };
        if !moves.is_empty()
            && let Some(db) = &mut self.db
            && let Err(e) = crate::library::db::rename_paths(db, moves)
        {
            self.status = t!("Couldn't update the library database: {e}", e = e);
        }
        let changed: HashSet<PathBuf> = written.iter().chain(moved.values()).cloned().collect();
        let rewritten: HashSet<&PathBuf> = written.iter().collect();
        let now = crate::library::scan::unix_now();
        let mut upserts = Vec::new();
        let tracks: Vec<_> = self
            .lib
            .items
            .iter()
            .map(|it| {
                let mut old = it.track.clone();
                mv(&mut old.path);
                if !rewritten.contains(&old.path) {
                    return old;
                }
                match crate::library::scan::read_path(&old.path, now) {
                    Some(mut t) => {
                        // Ours, not the file's.
                        t.date_added = old.date_added;
                        t.play_count = old.play_count;
                        t.last_played = old.last_played;
                        upserts.push(t.clone());
                        t
                    }
                    None => old,
                }
            })
            .collect();
        // New mtime and size too, so the next scan doesn't read them again.
        if let Some(db) = &mut self.db
            && let Err(e) = crate::library::db::apply_changes(db, &upserts, &[])
        {
            self.status = t!("Couldn't update the library database: {e}", e = e);
        }

        // Swap in the new library, keeping the cursor on the same track
        // even if its album or artist (or its name) changed.
        let mut selected = self
            .browser
            .tracks
            .get(self.browser.sel[2])
            .map(|&i| self.lib.items[i].track.path.clone());
        if let Some(p) = &mut selected {
            mv(p);
        }
        self.lib = Library::new(tracks);
        self.np_tags = None;
        let album_open = self.browser.album_open;
        self.browser.reload(&self.lib);
        self.visual = None;
        if let Some(path) = selected
            && let Some(i) = self.lib.items.iter().position(|it| it.track.path == path)
            && self.browser.tracks.get(self.browser.sel[2]) != Some(&i)
        {
            self.browser.reveal(&self.lib, i);
            // Edited from the covers: they stay.
            self.browser.album_open &= album_open;
        }

        // The lists keep their own copy of paths, titles and artists.
        let by_path: HashMap<&PathBuf, &crate::library::Item> = self
            .lib
            .items
            .iter()
            .filter(|it| changed.contains(&it.track.path))
            .map(|it| (&it.track.path, it))
            .collect();
        let refresh = |e: &mut Entry| {
            mv(&mut e.path);
            if let Some(it) = by_path.get(&e.path) {
                *e = Entry::from_item(it);
            }
        };
        self.playlist.entries.iter_mut().for_each(refresh);
        self.play_queue.entries.iter_mut().for_each(refresh);
        self.cut.iter_mut().for_each(refresh);
        for from in [Some(&mut self.play_from), self.resume_from.as_mut()].into_iter().flatten() {
            if let PlayFrom::Library(q) = from {
                q.entries.iter_mut().for_each(refresh);
            }
        }
        if !moved.is_empty() {
            self.playlist_saved.iter_mut().for_each(mv);
            self.library_order.iter_mut().for_each(mv);
            self.shuffled.rename(&moved);
            for p in [&mut self.cover_for, &mut self.wave_failed].into_iter().flatten() {
                mv(p);
            }
            if let Some((p, _)) = &mut self.waveform {
                mv(p);
            }
            if let Some((p, _)) = &mut self.tempo {
                mv(p);
            }
            self.bpms = std::mem::take(&mut self.bpms)
                .into_iter()
                .map(|(mut p, bpm)| {
                    mv(&mut p);
                    (p, bpm)
                })
                .collect();
            if let Some(p) = &mut self.loaded {
                mv(p);
            }
            // Saved playlists on disk, so they still find the tracks.
            if crate::playlist::saved::rename_paths(&self.playlists_dir, &moved) > 0 {
                self.refresh_saved(None);
            }
        }
        // Resend the title to the desktop and the notification.
        self.notified = None;
        #[cfg(target_os = "linux")]
        {
            self.mpris_told = None;
        }

        // The file playing was rewritten under the decoder: reopen it
        // where it was. (Only renamed, it plays on from the open file.)
        if let Some(path) = self.loaded.clone()
            && rewritten.contains(&path)
            && let Some(audio) = &self.audio
            && audio.load(&path).is_ok()
        {
            let _ = audio.seek(self.position);
            if self.playing {
                audio.play();
            }
        }
        // A scan that started before the save may bring back old tags.
        if self.scan_rx.is_some() {
            self.rescan_queued = true;
        }
    }
}
