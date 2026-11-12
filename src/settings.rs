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
        format!(
            "# TUInamp settings. Saved by the app whenever one changes.\n\
             # Library folders, one line each (S in the app to change them).\n\
             {music_dirs}\
             theme = {}\n\
             album_sort = {album_sort}\n\
             artist_mode = {artist_mode}\n\
             volume = {}\n\
             shuffle = {}\n\
             repeat = {repeat}\n\
             show_remaining = {}\n\
             # Radio: R records from this many minutes back (1-{MAX_BACK_MINUTES}),\n\
             # kept in memory while a station plays.\n\
             record_back_minutes = {}\n\
             # Radio recordings folder. Empty for {}.\n\
             record_dir = {}\n",
            THEMES[self.theme].name,
            self.volume,
            self.shuffle,
            self.show_remaining,
            self.record_back_minutes,
            radio::record::default_dir().display(),
            self.record_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default(),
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
    fn music_dirs_skip_duplicates() {
        let s = Settings::parse("music_dir = /a\nmusic_dir = /b\nmusic_dir = /a\nmusic_dir =\n");
        assert!(s.music_dirs == vec![PathBuf::from("/a"), PathBuf::from("/b")]);
    }
}
