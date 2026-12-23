use crate::app::*;
use crate::util::*;
use std::sync::mpsc::TryRecvError;

use crate::library::{
    Library,
    scan::{self, ScanEvent},
};
use ratatui::crossterm::event::KeyCode;

impl App {
    /// Drain any messages the scanner thread has sent, without waiting.
    pub(crate) fn poll_scan(&mut self) {
        let Some(rx) = &self.scan_rx else { return };
        loop {
            match rx.try_recv() {
                Ok(ScanEvent::Progress { done, total }) => self.scan_progress = Some((done, total)),
                Ok(ScanEvent::Done { report, tracks }) => {
                    // No tracks: nothing changed, the library loaded is right.
                    if let Some(tracks) = tracks {
                        self.lib = Library::new(tracks);
                        self.np_tags = None;
                        self.browser.reload(&self.lib);
                        self.visual = None;
                    }
                    // Something from the start (a settings or keys problem)
                    // matters more than the library's numbers.
                    self.status = self.startup_note.take().unwrap_or_else(|| report_line(&report, self.lib.len()));
                    self.finish_scan();
                    return;
                }
                Ok(ScanEvent::Failed(e)) => {
                    self.status = t!("Scan failed: {e}", e = e);
                    self.finish_scan();
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.status = t!("Scan stopped unexpectedly").into();
                    self.finish_scan();
                    return;
                }
            }
        }
    }

    pub(crate) fn finish_scan(&mut self) {
        self.scan_rx = None;
        // Covers may have changed with the files.
        self.album_art.clear();
        self.scan_progress = None;
        if std::mem::take(&mut self.rescan_queued) {
            self.rescan();
        }
        // A scan and a library reload free a lot of memory at once; give
        // it back rather than staying at the peak (see `memory`).
        crate::system::memory::trim();
    }

    pub(crate) fn rescan(&mut self) {
        if self.scan_rx.is_none() {
            self.scan_rx = Some(scan::spawn(self.db_path.clone(), self.roots.clone(), self.lib.len()));
            self.scan_progress = Some((0, 0));
        } else {
            // The running scan uses the old folders; do another after it.
            self.rescan_queued = true;
        }
    }

    /// Keys while typing a search: everything goes into the query.
    pub(crate) fn on_search_key(&mut self, code: KeyCode) {
        let mut query = self.browser.query.clone();
        match code {
            KeyCode::Enter => self.searching = false, // keep the filter
            KeyCode::Esc => {
                self.searching = false;
                self.browser.clear_query(&self.lib);
                return;
            }
            KeyCode::Backspace => {
                query.pop();
            }
            KeyCode::Char(c) => query.push(c),
            _ => {}
        }
        if query != self.browser.query {
            self.browser.set_query(&self.lib, query);
        }
    }

    pub(crate) fn start_search(&mut self) {
        self.main_tab = 0;
        self.searching = true;
        if !matches!(self.focus, Focus::Library(_)) {
            self.focus = Focus::Library(self.lib_pane());
        }
    }
}
