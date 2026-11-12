//! Internet radio: the station list, and (in the submodules) playing,
//! recording and drawing a station.
//!
//! - `stream`: connects to a station, reads the song titles it sends, and
//!   decodes the audio on background threads for `player.rs` to play.
//! - `record`: saves what a station sends to a file, as is.
//! - `art`: the tabletop radio drawn in the Radio tab.
//!
//! Stations live in `~/.config/tuinamp/stations.conf`, one per line: the
//! stream URL, a space, then the name. URLs have no spaces, so the first
//! one splits them, and names can be anything.

pub mod art;
pub mod record;
pub mod stream;

use std::{fs, io, path::PathBuf};

#[derive(Clone, PartialEq, Debug)]
pub struct Station {
    pub name: String,
    pub url: String,
}

impl Station {
    pub fn new(name: &str, url: &str) -> Self {
        Self {
            name: name.into(),
            url: url.into(),
        }
    }
}

/// The stations from radio-tui, for a first start.
fn defaults() -> Vec<Station> {
    vec![
        Station::new(
            "Radio Autentica Cali",
            "https://play10.tikast.com:20113/stream",
        ),
        Station::new(
            "BBC World Service",
            "http://stream.live.vc.bbcmedia.co.uk/bbc_world_service",
        ),
        Station::new(
            "SomaFM Groove Salad",
            "http://ice1.somafm.com/groovesalad-256-mp3",
        ),
        Station::new(
            "Clasica 88.5",
            "https://s6.myradiostream.com:49926/listen.mp3",
        ),
    ]
}

/// The list and where it's saved.
pub struct Stations {
    pub list: Vec<Station>,
    path: PathBuf,
}

impl Stations {
    /// Read the list, or start with the defaults if there's no file yet.
    /// They're written out on the first change.
    pub fn load(path: PathBuf) -> Self {
        let list = match fs::read_to_string(&path) {
            Ok(text) => parse(&text),
            Err(_) => defaults(),
        };
        Self { list, path }
    }

    /// Same temp-file-and-rename as the settings, so a crash mid-write
    /// never loses the list.
    pub fn save(&self) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("conf.tmp");
        fs::write(&tmp, to_text(&self.list))?;
        fs::rename(&tmp, &self.path)
    }
}

fn parse(text: &str) -> Vec<Station> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (url, name) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
            let name = name.trim();
            valid_url(url).then(|| Station {
                name: if name.is_empty() {
                    name_for_url(url)
                } else {
                    name.into()
                },
                url: url.into(),
            })
        })
        .collect()
}

fn to_text(list: &[Station]) -> String {
    let mut s = String::from(
        "# TUInamp radio stations, one per line: the stream URL, a space, then the name.\n\
         # Edited in the Radio tab (a add, e edit, d delete), or right here.\n",
    );
    for st in list {
        s.push_str(&format!("{} {}\n", st.url, st.name));
    }
    s
}

/// Only plain web addresses. Also keeps spaces out, which the file
/// format depends on.
pub fn valid_url(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && url.len() > "https://".len()
        && !url.contains(char::is_whitespace)
}

/// A name for a station added without one: its host, "radio.example.com".
pub fn name_for_url(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    // Drop a port, "host:8000".
    host.split(':').next().unwrap_or(host).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let list = defaults();
        assert_eq!(parse(&to_text(&list)), list);
    }

    #[test]
    fn parse_skips_junk_and_names_from_host() {
        let got = parse(
            "# c\n\nnot a url\nhttps://radio.example.com:8000/live\nhttp://a.b/x  Two  words \n",
        );
        assert_eq!(
            got,
            vec![
                Station::new("radio.example.com", "https://radio.example.com:8000/live"),
                Station::new("Two  words", "http://a.b/x"),
            ]
        );
    }

    #[test]
    fn urls() {
        assert!(valid_url("https://example.com/stream.mp3"));
        assert!(!valid_url("https://"));
        assert!(!valid_url("ftp://example.com/x"));
        assert!(!valid_url("http://exa mple.com"));
    }
}
