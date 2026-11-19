//! User settings that survive restarts: music folders, theme, album sort,
//! volume...
//!
//! Stored as plain `key = value` lines in `~/.config/tuinamp/settings.conf`,
//! so it's easy to read or edit by hand. Unknown keys and bad values are
//! ignored (that setting keeps its default), so an old or hand-edited file
//! never stops the app from starting.

use std::{fs, io, path::PathBuf};

use crate::{
    Repeat,
    library::{
        self,
        browse::{AlbumSort, ArtistMode},
    },
    radio::{self, record::MAX_BACK_MINUTES},
    theme::{self, THEMES},
};

#[derive(Clone, PartialEq)]
pub struct Settings {
    /// Folders the library is scanned from. Never empty once loaded.
    pub music_dirs: Vec<PathBuf>,
    /// Index into `THEMES`. Saved by name, so reordering themes is harmless.
    pub theme: usize,
    pub album_sort: AlbumSort,
    pub artist_mode: ArtistMode,
    pub volume: u16,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub show_remaining: bool,
    /// How far back the radio's `R` starts a recording, in minutes.
    pub record_back_minutes: u32,
    /// Where radio recordings go; None for the default (see `radio::record`).
    pub record_dir: Option<PathBuf>,
    /// Fade out on pause and stop, in tenths of a second (0 to `MAX_FADE`).
    pub fade_out: u16,
    /// Crossfade between tracks, in tenths of a second (0: off).
    pub crossfade: u16,
    /// YouTube songs not played in this many days are deleted from the
    /// cache at startup (0: never).
    pub yt_clean_days: u32,
    /// How yt-dlp signs in to list your likes and playlists: a browser's
    /// name or a cookies file (see `youtube`). Empty: no profile.
    pub yt_profile: String,
    /// The profiles used before, most recent first (`P` in My YouTube
    /// switches between these and `yt_profile`).
    pub yt_recent: Vec<String>,
    /// The visualizer's look (`␣ v` goes to the next).
    pub visualizer: crate::visualizer::Mode,
}

/// How many earlier YouTube profiles are kept.
pub const RECENT_PROFILES: usize = 5;

/// The choices `-` / `+` step through for `yt_clean_days`.
pub const CLEAN_DAYS: [u32; 9] = [0, 7, 14, 30, 60, 90, 180, 365, 730];

/// Longest fade out and crossfade, in tenths of a second: 5 s.
pub const MAX_FADE: u16 = 50;

/// "0.5" → 5 tenths, rounded and kept within 0..=MAX_FADE.
fn parse_tenths(value: &str) -> Option<u16> {
    let secs: f64 = value.trim_end_matches('s').trim().parse().ok()?;
    secs.is_finite().then(|| (secs * 10.0).round().clamp(0.0, MAX_FADE as f64) as u16)
}

/// 5 tenths → "0.5".
pub fn tenths(t: u16) -> String {
    format!("{}.{}", t / 10, t % 10)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            music_dirs: vec![library::default_music_dir()],
            theme: 0,
            album_sort: AlbumSort::Title,
            artist_mode: ArtistMode::AlbumArtist,
            volume: 70,
            shuffle: false,
            repeat: Repeat::Playlist,
            show_remaining: false,
            record_back_minutes: 5,
            record_dir: None,
            fade_out: 5,
            crossfade: 0,
            yt_clean_days: 0,
            yt_profile: String::new(),
            yt_recent: Vec::new(),
            visualizer: crate::visualizer::Mode::Bars,
        }
    }
}

pub fn default_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("tuinamp")
        .join("settings.conf")
}

impl Settings {
    /// Defaults if the file doesn't exist or can't be read.
    pub fn load(path: &PathBuf) -> Self {
        fs::read_to_string(path)
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        // One `music_dir` line per folder. The first one replaces the
        // default folder, the rest add to it.
        let mut dirs = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "theme" => s.theme = theme::find(value).unwrap_or(s.theme),
                "album_sort" => {
                    s.album_sort = match value {
                        "title" => AlbumSort::Title,
                        "year" => AlbumSort::Year,
                        _ => s.album_sort,
                    }
                }
                "artist_mode" => {
                    s.artist_mode = match value {
                        "album_artist" => ArtistMode::AlbumArtist,
                        "artist" => ArtistMode::Artist,
                        _ => s.artist_mode,
                    }
                }
                "volume" => s.volume = value.parse::<u16>().map_or(s.volume, |v| v.min(100)),
                "shuffle" => s.shuffle = value.parse().unwrap_or(s.shuffle),
                "repeat" => {
                    s.repeat = match value {
                        "playlist" => Repeat::Playlist,
                        "single" => Repeat::Single,
                        "off" => Repeat::Off,
                        _ => s.repeat,
                    }
                }
                "show_remaining" => s.show_remaining = value.parse().unwrap_or(s.show_remaining),
                "record_back_minutes" => {
                    s.record_back_minutes = value
                        .parse::<u32>()
                        .map_or(s.record_back_minutes, |m| m.clamp(1, MAX_BACK_MINUTES))
                }
                "fade_out" => s.fade_out = parse_tenths(value).unwrap_or(s.fade_out),
                "crossfade" => s.crossfade = parse_tenths(value).unwrap_or(s.crossfade),
                "youtube_clean_days" => s.yt_clean_days = value.parse().unwrap_or(s.yt_clean_days),
                "youtube_profile" => s.yt_profile = value.to_string(),
                "visualizer" => s.visualizer = crate::visualizer::Mode::parse(value).unwrap_or(s.visualizer),
                "youtube_recent_profile" if !value.is_empty() => {
                    if !s.yt_recent.iter().any(|p| p == value) && s.yt_recent.len() < RECENT_PROFILES {
                        s.yt_recent.push(value.to_string());
                    }
                }
                "record_dir" if !value.is_empty() => s.record_dir = Some(PathBuf::from(value)),
                "music_dir" if !value.is_empty() => {
                    let dir = PathBuf::from(value);
                    if !dirs.contains(&dir) {
                        dirs.push(dir);
                    }
                }
                _ => {}
            }
        }
        if !dirs.is_empty() {
            s.music_dirs = dirs;
        }
        s
    }

    fn to_text(&self) -> String {
        let album_sort = match self.album_sort {
            AlbumSort::Title => "title",
            AlbumSort::Year => "year",
        };
        let artist_mode = match self.artist_mode {
            ArtistMode::AlbumArtist => "album_artist",
            ArtistMode::Artist => "artist",
        };
        let repeat = match self.repeat {
            Repeat::Playlist => "playlist",
            Repeat::Single => "single",
            Repeat::Off => "off",
        };
        let music_dirs: String = self
            .music_dirs
            .iter()
            .map(|d| format!("music_dir = {}\n", d.display()))
            .collect();
        let yt_recent: String = self.yt_recent.iter().map(|p| format!("youtube_recent_profile = {p}\n")).collect();
        format!(
            "# TUInamp settings. Saved by the app whenever one changes.\n\
             # Library folders, one line each (Space , in the app to change them).\n\
             {music_dirs}\
             theme = {}\n\
             album_sort = {album_sort}\n\
             artist_mode = {artist_mode}\n\
             volume = {}\n\
             shuffle = {}\n\
             repeat = {repeat}\n\
             show_remaining = {}\n\
             # The visualizer: bars, mirror, line, scope, meter, led, dots or lumi.\n\
             visualizer = {}\n\
             # Seconds (0-5, in steps of 0.1): fade out on pause and stop,\n\
             # and crossfade between tracks (0 = off).\n\
             fade_out = {}\n\
             crossfade = {}\n\
             # Radio: R records from this many minutes back (1-{MAX_BACK_MINUTES}),\n\
             # kept in memory while a station plays.\n\
             record_back_minutes = {}\n\
             # Radio recordings folder. Empty for {}.\n\
             record_dir = {}\n\
             # YouTube: delete cached songs not played in this many days,\n\
             # at startup (0 = never). They're fetched again if they play.\n\
             youtube_clean_days = {}\n\
             # YouTube: your sign-in, to list your likes and playlists. A browser\n\
             # you're signed in to YouTube with, or a cookies.txt file. Empty: none.\n\
             # Browsers: {}.\n\
             youtube_profile = {}\n\
             # Profiles used before, for P in My YouTube (most recent first).\n\
             {yt_recent}",
            THEMES[self.theme].name,
            self.volume,
            self.shuffle,
            self.show_remaining,
            self.visualizer.name(),
            tenths(self.fade_out),
            tenths(self.crossfade),
            self.record_back_minutes,
            radio::record::default_dir().display(),
            self.record_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default(),
            self.yt_clean_days,
            crate::youtube::BROWSERS.join(", "),
            self.yt_profile,
        )
    }

    /// Write to a temp file and rename it over the old one, so a crash
    /// mid-write never leaves a half-written settings file.
    pub fn save(&self, path: &PathBuf) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("conf.tmp");
        fs::write(&tmp, self.to_text())?;
        fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings {
            music_dirs: vec![PathBuf::from("/music/a"), PathBuf::from("/mnt/b c")],
            theme: THEMES.len() - 1,
            album_sort: AlbumSort::Year,
            artist_mode: ArtistMode::Artist,
            volume: 35,
            shuffle: true,
            repeat: Repeat::Off,
            show_remaining: true,
            record_back_minutes: 12,
            record_dir: Some(PathBuf::from("/tmp/rec")),
            fade_out: 0,
            crossfade: 37,
            yt_clean_days: 90,
            yt_profile: "chrome:Profile 1".into(),
            yt_recent: vec!["firefox:/home/me/.mozilla/firefox/x.default".into(), "/home/me/cookies.txt".into()],
            visualizer: crate::visualizer::Mode::Scope,
        };
        assert!(Settings::parse(&s.to_text()) == s);
    }

    #[test]
    fn bad_values_keep_defaults() {
        let s = Settings::parse("theme = nope\nvolume = loud\nrepeat=single\ngarbage\n");
        assert!(s.theme == 0 && s.volume == 70);
        assert!(s.repeat == Repeat::Single);
        assert!(s.music_dirs == vec![library::default_music_dir()]);
    }

    #[test]
    fn fades_in_tenths() {
        let s = Settings::parse("fade_out = 1.25\ncrossfade = 9\n");
        assert!(s.fade_out == 13 && s.crossfade == MAX_FADE);
        let s = Settings::parse("fade_out = -1\ncrossfade = nope\n");
        assert!(s.fade_out == 0 && s.crossfade == 0);
        assert_eq!(tenths(5), "0.5");
        assert_eq!(tenths(50), "5.0");
    }

    #[test]
    fn music_dirs_skip_duplicates() {
        let s = Settings::parse("music_dir = /a\nmusic_dir = /b\nmusic_dir = /a\nmusic_dir =\n");
        assert!(s.music_dirs == vec![PathBuf::from("/a"), PathBuf::from("/b")]);
    }
}
