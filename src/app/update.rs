//! The check for a newer version, as the app uses it: started with the
//! app if it's due, its answer kept in state.toml, and told once in the
//! status line (see `system::update`).

use crate::app::*;
use crate::system::update;
use std::sync::mpsc::TryRecvError;

impl App {
    /// At the start: ask GitHub, if that's on and a day has gone by.
    pub(crate) fn start_update_check(&mut self) {
        if self.check_updates && self.update_rx.is_none() && update::due(self.update_checked, update::now()) {
            self.update_rx = Some(update::spawn());
        }
    }

    /// The check's answer, if it came. Returns whether there's something
    /// new to show.
    pub(crate) fn poll_update(&mut self) -> bool {
        let Some(rx) = &self.update_rx else { return false };
        let answer = match rx.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(String::new()),
        };
        self.update_rx = None;
        // No connection, or GitHub didn't answer: nothing to say, and
        // the next start asks again.
        let Ok(latest) = answer else { return false };
        self.update_checked = Some(update::now());
        self.update_latest = Some(latest);
        self.tell_update();
        // state.toml keeps what was found, and that it was told.
        self.save_settings();
        true
    }

    /// The newer version there is, if any.
    pub(crate) fn newer_version(&self) -> Option<&str> {
        self.update_latest.as_deref().filter(|v| update::newer(v, update::CURRENT))
    }

    /// Once per new version: say so in the status line. During the first
    /// scan, after it, in place of the library's numbers.
    fn tell_update(&mut self) {
        let Some(latest) = update::to_tell(self.update_latest.as_deref(), self.update_told.as_deref(), update::CURRENT)
        else {
            return;
        };
        let note = t!(
            "Tuinamp {version} is out · to update: {command}",
            version = latest,
            command = crate::system::install::update_command()
        );
        if self.scan_rx.is_some() && self.startup_note.is_none() {
            self.startup_note = Some(note);
        } else {
            self.status = note;
        }
        self.update_told = Some(latest);
    }

    /// Enter on "Check for updates": on or off. Turned on, it asks now if
    /// it's due.
    pub(crate) fn toggle_update_check(&mut self) {
        self.check_updates = !self.check_updates;
        self.status = if self.check_updates {
            t!("Tuinamp asks GitHub once a day for a newer version").into()
        } else {
            t!("No checking for a newer version").into()
        };
        self.start_update_check();
    }
}
