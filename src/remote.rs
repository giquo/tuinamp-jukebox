//! Remote control: `tuinamp ctl play-pause` (and friends) from another
//! process tells the running app what to do.
//!
//! That's what makes media keys possible. A program inside a terminal
//! never sees the phone's media buttons (or, on most desktops, the
//! keyboard's), so something outside has to catch them and run a command:
//!
//! - Termux: we post a media notification through Termux:API
//!   (`termux-notification --type media`), whose buttons, on the lock
//!   screen and in the notification shade, run `tuinamp ctl …`.
//! - Desktop: bind the media keys to `tuinamp ctl …` in your desktop's
//!   keyboard shortcut settings.
//!
//! The running app listens on a Unix socket; `ctl` connects and writes one
//! line with the command.

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

/// What `tuinamp ctl` (or the desktop, through MPRIS) can ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
// The MPRIS-only ones aren't sent on Android (no MPRIS there).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum Cmd {
    PlayPause,
    Play,
    Pause,
    Stop,
    Next,
    Prev,
    /// Seconds forward (negative: back). MPRIS only.
    SeekBy(f64),
    /// Seconds into the track. MPRIS only.
    SeekTo(f64),
    /// 0 to 100. MPRIS only.
    Volume(u16),
    /// MPRIS only.
    Quit,
}

impl Cmd {
    pub const NAMES: &str = "play-pause, play, pause, stop, next, prev";

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "play-pause" | "toggle" => Self::PlayPause,
            "play" => Self::Play,
            "pause" => Self::Pause,
            "stop" => Self::Stop,
            "next" => Self::Next,
            "prev" | "previous" => Self::Prev,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            // Not sent by `ctl`.
            Self::SeekBy(_) | Self::SeekTo(_) | Self::Volume(_) | Self::Quit => "",
            Self::PlayPause => "play-pause",
            Self::Play => "play",
            Self::Pause => "pause",
            Self::Stop => "stop",
            Self::Next => "next",
            Self::Prev => "prev",
        }
    }
}

/// Where the running app listens. `$XDG_RUNTIME_DIR` on desktop Linux;
/// Termux has none, but sets `$TMPDIR` to its own tmp folder.
pub fn socket_path() -> PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("tuinamp.sock")
}

/// `tuinamp ctl <cmd>`: send `cmd` to the running app.
pub fn send(cmd: Cmd) -> Result<(), String> {
    let path = socket_path();
    let mut stream = UnixStream::connect(&path)
        .map_err(|e| format!("tuinamp doesn't seem to be running ({}: {e})", path.display()))?;
    writeln!(stream, "{}", cmd.name()).map_err(|e| e.to_string())
}

/// The app's end: a socket checked once per frame for commands.
pub struct Server {
    listener: UnixListener,
    path: PathBuf,
}

impl Server {
    /// Start listening. Fails if another tuinamp already is.
    pub fn start() -> Result<Self, String> {
        let path = socket_path();
        if path.exists() {
            // Left behind by a tuinamp that crashed, unless one still
            // answers on it.
            if UnixStream::connect(&path).is_ok() {
                return Err("another tuinamp is already running".into());
            }
            let _ = std::fs::remove_file(&path);
        }
        let listener = UnixListener::bind(&path).map_err(|e| e.to_string())?;
        // So `poll` returns straight away when nobody's knocking.
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Self { listener, path })
    }

    /// Commands that came in since the last call.
    pub fn poll(&self) -> Vec<Cmd> {
        let mut cmds = Vec::new();
        while let Ok((stream, _)) = self.listener.accept() {
            // `ctl` writes its line right after connecting; don't let a
            // client that never does freeze the UI.
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
            let mut line = String::new();
            if BufReader::new(stream).read_line(&mut line).is_ok() {
                cmds.extend(Cmd::parse(&line));
            }
        }
        cmds
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

// ───────────────────────── Termux notification ─────────────────────────

const NOTIFICATION_ID: &str = "tuinamp";

/// True when running inside Termux.
pub fn in_termux() -> bool {
    std::env::var_os("TERMUX_VERSION").is_some()
        || std::env::var("PREFIX").is_ok_and(|p| p.contains("com.termux"))
}

/// Show (or update) the media notification: title, artist, and buttons
/// that run `tuinamp ctl …`. Needs the Termux:API app and the `termux-api`
/// package; without them this quietly does nothing.
pub fn notify(title: &str, artist: &str, playing: bool) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let ctl = |cmd: &str| format!("{} ctl {cmd}", shell_quote(&exe));
    let mut c = Command::new("termux-notification");
    c.args(["--id", NOTIFICATION_ID, "--type", "media"])
        .args(["--title", title, "--content", artist])
        // Stays put, and doesn't buzz on every track change.
        .args(["--ongoing", "--alert-once", "--priority", "low"])
        .args(["--media-previous", &ctl("prev")])
        .args(["--media-next", &ctl("next")]);
    // Only the button that makes sense right now, so it shows the right icon.
    if playing {
        c.args(["--media-pause", &ctl("pause")]);
    } else {
        c.args(["--media-play", &ctl("play")]);
    }
    run_detached(c);
}

pub fn remove_notification() {
    let mut c = Command::new("termux-notification-remove");
    c.arg(NOTIFICATION_ID);
    // On quit: wait, so it's really gone before we exit.
    let _ = c.stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Termux:API takes a moment to answer, so run it off the UI thread.
fn run_detached(mut c: Command) {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    thread::spawn(move || {
        let _ = c.status();
    });
}

/// 'path' for `sh`, which runs the notification's button actions.
fn shell_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', r"'\''"))
}
