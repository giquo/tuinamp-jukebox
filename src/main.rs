//! TUInamp Jukebox.
//!
//! The library (`library/`), playlist (`playlist.rs`), internet radio
//! (`radio/`) and audio playback (`player.rs`, with the analyzer in
//! `spectrum.rs`) are real. Still fake: saved playlists (the Manage tab)
//! and shuffle.

#[macro_use]
mod i18n;
mod app;
mod ui;
mod util;
mod album_view;
mod art;
mod clipboard;
mod eq;
mod eq_dialog;
mod larry;
mod columns;
mod glyphs;
mod help;
mod keymap;
mod library;
mod memory;
mod now_playing;
#[cfg(target_os = "linux")]
mod mpris;
mod player;
mod playlist;
mod radio;
mod saved;
mod session;
mod remote;
mod settings;
mod settings_dialog;
mod shuffle;
mod sidebar;
mod spectrum;
mod stretch;
mod tag_edit;
mod tag_pattern;
mod theme;
mod theme_edit;
mod visualizer;
mod waveform;
mod which_key;
mod youtube;

use std::path::PathBuf;

use color_eyre::Result;
use library::{
    browse::{ArtistMode, Browser},
    scan::{self, ScanEvent},
};
use art::Cover;
use playlist::Entry;
use ratatui::{
    Frame,
    crossterm::{
        event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture},
        execute,
    },
    crossterm::event::{
        KeyCode, KeyEvent,
    },
    layout::{Constraint, Flex, Layout, Margin, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{
        Cell, Clear, Paragraph, Row,
        Table, TableState,
    },
};
use theme::Theme;
use glyphs::Glyphs;



// What moved out of this file, still reachable as `crate::…` for the
// modules that use it that way.
use app::*;
use ui::widgets::*;
use util::*;

const USAGE: &str = n!("\
Usage: tuinamp [OPTIONS] [FOLDER...]        open the TUI, scanning FOLDERs (default: the
                                            folders in Settings; at first ~/Music)
       tuinamp scan [FOLDER...]             scan only, print a report, no TUI
       tuinamp ctl play-pause|play|pause|stop|next|prev
                                            control the running app (bind media keys to this)
       tuinamp --version                    print the version and platform
       tuinamp --keys                       list every key, as config.toml's [keys] takes them

Options (remembered for the next start):
       --theme NAME                         color theme
       --glyphs nerd|unicode|ascii          icons: Nerd Font glyphs, plain symbols or ASCII

Press T in the app to cycle themes, Space , for settings.");

/// `tuinamp scan`: run the scanner in the terminal, without the UI.
/// Handy for testing and for timing the scan.
fn scan_only(db_path: PathBuf, roots: Vec<PathBuf>) -> Result<()> {
    eprintln!("Scanning {roots:?}\nDatabase: {}", db_path.display());
    // Nothing loaded here, so it always reads the library back (for the count).
    let rx = scan::spawn(db_path, roots, 0);
    for event in rx {
        match event {
            ScanEvent::Progress { done, total } => eprint!("\rReading tags: {done}/{total}"),
            ScanEvent::Done { report, tracks } => {
                eprintln!();
                println!("{}", report_line(&report, tracks.map_or(0, |t| t.len())));
                return Ok(());
            }
            ScanEvent::Failed(e) => return Err(color_eyre::eyre::eyre!(e)),
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    // Before any thread starts (color_eyre's doesn't spawn any).
    memory::limit_arenas();
    color_eyre::install()?;

    let mut args = std::env::args().skip(1).peekable();
    // `tuinamp ctl next`: remote control for media keys (see `remote`).
    if args.next_if(|a| a == "ctl").is_some() {
        let arg = args.next().unwrap_or_default();
        let Some(cmd) = remote::Cmd::parse(&arg) else {
            eprintln!("Usage: tuinamp ctl <{}>", remote::Cmd::NAMES.replace(", ", "|"));
            std::process::exit(2);
        };
        if let Err(e) = remote::send(cmd) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let scan_mode = args.next_if(|a| a == "scan").is_some();
    let settings_files = settings::Files::new();
    // Your themes first, so config.toml's theme can be one of them.
    let theme_problems = theme::load_user(&theme::user_dir(&settings_files.config_dir()));
    let (mut settings, settings_note) = settings::load(&settings_files);
    i18n::set(settings.language);
    let (keys, key_problems) =
        keymap::Keymap::from_config(&std::fs::read_to_string(&settings_files.config).unwrap_or_default());
    let mut roots = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-V" | "--version" => {
                // Larry says hello in a terminal; a script reading the
                // version gets just the line.
                if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                    for row in larry::rows(larry::EYES_HAPPY) {
                        println!("  {row}");
                    }
                    println!();
                }
                println!("tuinamp {}", version());
                return Ok(());
            }
            "--keys" => {
                // With config.toml's changes, so it shows the keys in use.
                print!("{}", keys.listing());
                for p in &key_problems {
                    eprintln!("{p}");
                }
                return Ok(());
            }
            "-h" | "--help" => {
                println!("{}\n{}{}", i18n::tr(USAGE), t!("Themes: "), theme::names());
                return Ok(());
            }
            "--glyphs" => {
                let name = args.next().unwrap_or_default();
                let Some(found) = glyphs::Mode::parse(&name) else {
                    eprintln!("Unknown icon set {name:?}: nerd, unicode or ascii.");
                    std::process::exit(2);
                };
                // Remembered, like --theme.
                settings.glyphs = found;
                let _ = settings.save(&settings_files);
            }
            "--theme" => {
                let name = args.next().unwrap_or_default();
                let Some(found) = theme::find(&name) else {
                    eprintln!("Unknown theme {name:?}.\nAvailable: {}", theme::names());
                    std::process::exit(2);
                };
                // Remembered, as if picked with T.
                settings.theme = found;
                let _ = settings.save(&settings_files);
            }
            _ => roots.push(PathBuf::from(arg)),
        }
    }
    // Folders on the command line are for this session only; without
    // any, the saved ones (Settings → General).
    let roots_from_cli = !roots.is_empty();
    if !roots_from_cli {
        roots = settings.music_dirs.clone();
    }
    let db_path = library::default_db_path();

    if scan_mode {
        return scan_only(db_path, roots);
    }
    let mut terminal = ratatui::init();
    // Clicks, taps (Termux sends touches as clicks) and the wheel.
    // Shift+drag still selects text in most terminals.
    // Bracketed paste: a pasted URL arrives as one piece, not as keys.
    let _ = execute!(std::io::stdout(), EnableMouseCapture, EnableBracketedPaste);
    let mut app = App::new(db_path, roots, roots_from_cli, settings, settings_files, keys);
    // Before the first key is read: the answer comes in on stdin.
    app.kitty = art::kitty_picker();
    app.restore_session();
    let key_note = match key_problems.len() {
        0 => None,
        1 => key_problems.into_iter().next(),
        n => Some(t!("{first} (and {more} more: tuinamp --keys lists them)", first = key_problems[0], more = n - 1)),
    };
    if let Some(note) = settings_note.or_else(|| theme_problems.into_iter().next()).or(key_note) {
        app.status = note.clone();
        app.startup_note = Some(note);
    }
    let result = app.run(&mut terminal);
    let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    result
}
