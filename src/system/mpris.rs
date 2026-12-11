//! MPRIS: how Linux desktops talk to music players over D-Bus.
//!
//! Registering as an MPRIS player is what makes the keyboard's
//! play/pause/next/previous keys work (GNOME and KDE send them to the
//! active player), and it puts tuinamp in the desktop's media controls:
//! GNOME's top bar, KDE's media widget, `playerctl` and so on.
//!
//! On Windows the same controls go to the system's media overlay and the
//! keyboard's media keys, through the console window (the window the
//! system attaches them to).
//!
//! `souvlaki` runs the D-Bus side (or Windows' side) on its own thread;
//! requests arrive here as `remote::Cmd`s, the same ones `tuinamp ctl` sends.

use std::{
    sync::mpsc::{self, Receiver},
    time::Duration,
};

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};

use crate::system::remote::Cmd;

/// How far the plain "seek" buttons jump.
const SEEK_STEP: f64 = 5.0;

pub struct Mpris {
    controls: MediaControls,
    rx: Receiver<Cmd>,
}

/// What the desktop is shown about the current track.
pub struct Track<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub secs: f64,
}

impl Mpris {
    /// Register on the session bus. None when there's no desktop session
    /// to talk to (say, over SSH).
    pub fn start() -> Option<Self> {
        // souvlaki's D-Bus thread panics if it can't connect, which would
        // print all over the TUI; don't start it without a session bus.
        #[cfg(target_os = "linux")]
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS")?;
        // Windows' controls need a window: none (say, a launch without a
        // console) means no media keys.
        #[cfg(windows)]
        let hwnd = Some(console_window()?);
        #[cfg(not(windows))]
        let hwnd: Option<*mut std::ffi::c_void> = None;
        let mut controls = MediaControls::new(PlatformConfig {
            display_name: "TUInamp Jukebox",
            dbus_name: "tuinamp",
            hwnd,
        })
        .ok()?;
        let (tx, rx) = mpsc::channel();
        controls
            .attach(move |event| {
                if let Some(cmd) = to_cmd(event) {
                    let _ = tx.send(cmd);
                }
            })
            .ok()?;
        Some(Self { controls, rx })
    }

    /// Requests from the desktop since the last call.
    pub fn poll(&self) -> Vec<Cmd> {
        self.rx.try_iter().collect()
    }

    /// Tell the desktop what's up next or loaded, and whether it's playing
    /// (`loaded` false: stopped). `position` lets it run its own progress
    /// bar between updates.
    pub fn update(&mut self, track: Option<Track>, loaded: bool, playing: bool, position: f64) {
        let Some(track) = track else {
            let _ = self.controls.set_metadata(MediaMetadata::default());
            let _ = self.controls.set_playback(MediaPlayback::Stopped);
            return;
        };
        let _ = self.controls.set_metadata(MediaMetadata {
            title: Some(track.title),
            artist: Some(track.artist),
            album: Some(track.album),
            duration: Some(Duration::from_secs_f64(track.secs.max(0.0))),
            cover_url: None,
        });
        let progress = Some(MediaPosition(Duration::from_secs_f64(position.max(0.0))));
        let _ = self.controls.set_playback(if playing {
            MediaPlayback::Playing { progress }
        } else if loaded {
            MediaPlayback::Paused { progress }
        } else {
            MediaPlayback::Stopped
        });
    }
}

/// The console's window, which Windows' media controls attach to.
#[cfg(windows)]
fn console_window() -> Option<*mut std::ffi::c_void> {
    unsafe extern "system" {
        fn GetConsoleWindow() -> *mut std::ffi::c_void;
    }
    // Safety: GetConsoleWindow takes no arguments; it's null without a console.
    let hwnd = unsafe { GetConsoleWindow() };
    (!hwnd.is_null()).then_some(hwnd)
}

fn to_cmd(event: MediaControlEvent) -> Option<Cmd> {
    let signed = |dir: SeekDirection, secs: f64| match dir {
        SeekDirection::Forward => secs,
        SeekDirection::Backward => -secs,
    };
    Some(match event {
        MediaControlEvent::Play => Cmd::Play,
        MediaControlEvent::Pause => Cmd::Pause,
        MediaControlEvent::Toggle => Cmd::PlayPause,
        MediaControlEvent::Next => Cmd::Next,
        MediaControlEvent::Previous => Cmd::Prev,
        MediaControlEvent::Stop => Cmd::Stop,
        MediaControlEvent::Seek(dir) => Cmd::SeekBy(signed(dir, SEEK_STEP)),
        MediaControlEvent::SeekBy(dir, d) => Cmd::SeekBy(signed(dir, d.as_secs_f64())),
        MediaControlEvent::SetPosition(MediaPosition(d)) => Cmd::SeekTo(d.as_secs_f64()),
        MediaControlEvent::SetVolume(v) => Cmd::Volume((v.clamp(0.0, 1.0) * 100.0).round() as u16),
        MediaControlEvent::Quit => Cmd::Quit,
        _ => return None,
    })
}

