//! Tuinamp Jukebox.
//!
//! - `app/`: the app's state (`App`) and what it does, one file per area;
//!   `app/draw/` draws it, `app/views/` holds the views with their own keys.
//! - `ui/`: drawing pieces and dialogs that don't need `App`.
//! - `audio/`: playback, EQ, time stretch, spectrum, waveform.
//! - `library/`, `playlist/`, `radio/`, `online/`: where music comes from.
//! - `config/`: settings, keys, the session. `system/`: media keys,
//!   clipboard, memory.
//!
//! This file only reads the command line and starts the app.

#[macro_use]
mod i18n;
mod app;
mod audio;
mod config;
mod library;
mod lyrics;
mod playlist;
mod radio;
mod system;
mod ui;
mod util;
mod online;

use std::path::PathBuf;

use app::App;
use util::{report_line, version};

use color_eyre::Result;
use library::scan::{self, ScanEvent};
use ratatui::crossterm::{
    event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture},
    execute,
};

const USAGE: &str = n!("\
Usage: tuinamp [OPTIONS] [FOLDER...]        open the TUI, scanning FOLDERs (default: the
                                            folders in Settings; at first ~/Music)
       tuinamp scan [FOLDER...]             scan only, print a report, no TUI
       tuinamp ctl play-pause|play|pause|stop|next|prev
                                            control the running app (bind media keys to this)
       tuinamp update                       update to the latest release, the way it was installed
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
    system::memory::limit_arenas();
    color_eyre::install()?;

    let mut args = std::env::args().skip(1).peekable();
    // `tuinamp ctl next`: remote control for media keys (see `remote`).
    if args.next_if(|a| a == "ctl").is_some() {
        let arg = args.next().unwrap_or_default();
        let Some(cmd) = system::remote::Cmd::parse(&arg) else {
            eprintln!("Usage: tuinamp ctl <{}>", system::remote::Cmd::NAMES.replace(", ", "|"));
            std::process::exit(2);
        };
        if let Err(e) = system::remote::send(cmd) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    // `tuinamp update`: the latest release, the way this one came.
    if args.next_if(|a| a == "update").is_some() {
        if let Err(e) = system::install::run() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let scan_mode = args.next_if(|a| a == "scan").is_some();
    let settings_files = config::settings::Files::new();
    // Your themes first, so config.toml's theme can be one of them.
    let theme_problems = ui::theme::load_user(&ui::theme::user_dir(&settings_files.config_dir()));
    let (mut settings, settings_note) = config::settings::load(&settings_files);
    i18n::set(settings.language);
    let (keys, key_problems) =
        config::keymap::Keymap::from_config(&std::fs::read_to_string(&settings_files.config).unwrap_or_default());
    let mut roots = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-V" | "--version" => {
                // Larry says hello in a terminal; a script reading the
                // version gets just the line.
                if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                    for row in ui::larry::rows(ui::larry::EYES_HAPPY) {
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
                println!("{}\n{}{}", i18n::tr(USAGE), t!("Themes: "), ui::theme::names());
                return Ok(());
            }
            "--glyphs" => {
                let name = args.next().unwrap_or_default();
                let Some(found) = ui::glyphs::Mode::parse(&name) else {
                    eprintln!("Unknown icon set {name:?}: nerd, unicode or ascii.");
                    std::process::exit(2);
                };
                // Remembered, like --theme.
                settings.glyphs = found;
                let _ = settings.save(&settings_files);
            }
            "--theme" => {
                let name = args.next().unwrap_or_default();
                let Some(found) = ui::theme::find(&name) else {
                    eprintln!("Unknown theme {name:?}.\nAvailable: {}", ui::theme::names());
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
    app.graphics = ui::art::detect_graphics();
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
