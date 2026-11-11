//! User settings that survive restarts: theme, album sort, volume...
//!
//! Stored as plain `key = value` lines in `~/.config/tuinamp/settings.conf`,
//! so it's easy to read or edit by hand. Unknown keys and bad values are
//! ignored (that setting keeps its default), so an old or hand-edited file
//! never stops the app from starting.

use std::{fs, io, path::PathBuf};

use crate::{
    Repeat,
    library::browse::{AlbumSort, ArtistMode},
    theme::{self, THEMES},
};

#[derive(Clone, PartialEq)]
pub struct Settings {
    /// Index into `THEMES`. Saved by name, so reordering themes is harmless.
    pub theme: usize,
    pub album_sort: AlbumSort,
    pub artist_mode: ArtistMode,
    pub volume: u16,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub show_remaining: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: 0,
            album_sort: AlbumSort::Title,
            artist_mode: ArtistMode::AlbumArtist,
            volume: 70,
            shuffle: false,
            repeat: Repeat::Playlist,
            show_remaining: false,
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
                _ => {}
            }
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
        format!(
            "# TUInamp settings. Saved by the app whenever one changes.\n\
             theme = {}\n\
             album_sort = {album_sort}\n\
             artist_mode = {artist_mode}\n\
             volume = {}\n\
             shuffle = {}\n\
             repeat = {repeat}\n\
             show_remaining = {}\n",
            THEMES[self.theme].name, self.volume, self.shuffle, self.show_remaining,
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
            theme: THEMES.len() - 1,
            album_sort: AlbumSort::Year,
            artist_mode: ArtistMode::Artist,
            volume: 35,
            shuffle: true,
            repeat: Repeat::Off,
            show_remaining: true,
        };
        assert!(Settings::parse(&s.to_text()) == s);
    }

    #[test]
    fn bad_values_keep_defaults() {
        let s = Settings::parse("theme = nope\nvolume = loud\nrepeat=single\ngarbage\n");
        assert!(s.theme == 0 && s.volume == 70);
        assert!(s.repeat == Repeat::Single);
    }
}
