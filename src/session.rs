//! Where you left off: the playlist, which saved playlist it came from,
//! and the track it was on and how far in. Written when tuinamp quits,
//! read back when it starts, so closing it doesn't lose the playlist.
//!
//! Two files next to the library database (`~/.local/share/tuinamp/`):
//!
//! - `session.m3u8`: the playlist's tracks, in the same format as saved
//!   playlists (see `saved`), so it can be read with the same code.
//! - `session.conf`: the rest, as `key = value` lines like `settings`.
//!
//! Like settings, a missing or broken file just means a fresh start.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{playlist::Entry, saved};

/// What's kept besides the tracks themselves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    /// The saved playlist it was loaded from or saved as; `None` for
    /// Untitled.
    pub playlist_name: Option<String>,
    /// Index of the playlist's current track.
    pub current: Option<usize>,
    /// Seconds into that track, if it was loaded in the player.
    pub position: f64,
}

const NAME: &str = "session";

fn conf_path(dir: &Path) -> PathBuf {
    dir.join(format!("{NAME}.conf"))
}

/// The tracks file, for `App::read_saved` to turn into entries.
pub fn tracks_path(dir: &Path) -> PathBuf {
    saved::file_for(dir, NAME)
}

pub fn load(dir: &Path) -> Session {
    fs::read_to_string(conf_path(dir))
        .map(|text| parse(&text))
        .unwrap_or_default()
}

fn parse(text: &str) -> Session {
    let mut s = Session::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        match key.trim() {
            "playlist_name" if !value.is_empty() => s.playlist_name = Some(value.to_string()),
            "current" => s.current = value.parse().ok(),
            // `parse` accepts "NaN" and "inf", so keep only real positions.
            "position" => s.position = value.parse().ok().filter(|p: &f64| p.is_finite() && *p >= 0.0).unwrap_or(0.0),
            _ => {}
        }
    }
    s
}

/// Write `session`, and the tracks if given: they change less often than
/// the position, and can be thousands of lines.
pub fn save(dir: &Path, session: &Session, entries: Option<&[Entry]>) -> io::Result<()> {
    match entries {
        // Writes the folder too, if it isn't there yet.
        Some(entries) => drop(saved::write(dir, NAME, entries)?),
        None => fs::create_dir_all(dir)?,
    }
    let opt = |v: Option<String>| v.unwrap_or_default();
    let text = format!(
        "# Written by tuinamp when it quits; read back when it starts.\n\
         playlist_name = {}\n\
         current = {}\n\
         position = {:.1}\n",
        opt(session.playlist_name.clone()),
        opt(session.current.map(|c| c.to_string())),
        session.position,
    );
    fs::write(conf_path(dir), text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_what_it_writes() {
        let s = parse("playlist_name = Road trip\ncurrent = 3\nposition = 81.5\n");
        assert_eq!(
            s,
            Session {
                playlist_name: Some("Road trip".into()),
                current: Some(3),
                position: 81.5,
            }
        );
    }

    #[test]
    fn bad_values_fall_back() {
        let s = parse("playlist_name =\ncurrent = x\nposition = NaN\n");
        assert_eq!(s, Session::default());
    }
}
