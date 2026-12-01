//! Internet radio: the station list, and (in the submodules) playing,
//! recording and drawing a station.
//!
//! - `stream`: connects to a station, reads the song titles it sends, and
//!   decodes the audio on background threads for `audio/player.rs` to play.
//!   `hls` fetches an HLS station's pieces for it; `aac` and `opus` are
//!   the decoders for what the files' decoder doesn't do.
//! - `record`: saves what a station sends to a file, as is.
//! - `art`: the tabletop radio drawn in the Radio tab.
//!
//! Stations live in `~/.config/tuinamp/stations.conf`, one per line: the
//! stream URL, a space, then the name. URLs have no spaces, so the first
//! one splits them, and names can be anything.

mod aac;
pub mod art;
mod hls;
mod opus;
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

/// The stations TUInamp comes with, URL and name: one of each format it
/// plays. A first start begins with all of them; an update adds the ones
/// that are new since (see `Stations::load`), once.
const EXAMPLES: [(&str, &str); 10] = [
    // MP3, from radio-tui: every TUInamp before 0.11.0 started with these.
    ("https://play10.tikast.com:20113/stream", "Radio Autentica Cali"),
    ("http://stream.live.vc.bbcmedia.co.uk/bbc_world_service", "BBC World Service"),
    ("http://ice1.somafm.com/groovesalad-256-mp3", "SomaFM Groove Salad"),
    ("https://s6.myradiostream.com:49926/listen.mp3", "Clasica 88.5"),
    // 0.11.0: the other formats.
    ("https://stream.radioparadise.com/aac-320", "Radio Paradise (AAC)"),
    ("https://ice1.somafm.com/dronezone-32-aac", "SomaFM Drone Zone (HE-AAC)"),
    ("https://amp.cesnet.cz:8443/cro-plus-256.ogg", "ČRo Plus (Opus)"),
    ("https://dancewave.online/dance.ogg", "Dance Wave! (Ogg Vorbis)"),
    ("https://stream.radioparadise.com/flac", "Radio Paradise (FLAC)"),
    ("https://stream.radiofrance.fr/fip/fip.m3u8", "FIP (HLS)"),
];

/// How many of `EXAMPLES` came before TUInamp kept track of which ones it
/// had added: anyone updating from then has had those already.
const FIRST_EXAMPLES: usize = 4;

fn examples() -> Vec<Station> {
    EXAMPLES.iter().map(|(url, name)| Station::new(name, url)).collect()
}

/// The list and where it's saved.
pub struct Stations {
    pub list: Vec<Station>,
    path: PathBuf,
}

impl Stations {
    /// Read the list, or start with the examples if there's no file yet
    /// (they're written out on the first change). `offered` is the
    /// examples' URLs a list has had already, from state.toml: ones that
    /// came with an update and aren't among them are added at the end, and
    /// the file saved. Ones you deleted were offered, so they stay away.
    /// `None` is a list from before this was kept: it had the first ones.
    ///
    /// Returns the list, and the URLs offered now, for state.toml.
    pub fn load(path: PathBuf, offered: Option<&[String]>) -> (Self, Vec<String>) {
        let all: Vec<String> = EXAMPLES.iter().map(|(url, _)| url.to_string()).collect();
        let Ok(text) = fs::read_to_string(&path) else {
            return (Self { list: examples(), path }, all);
        };
        let first: Vec<String> = all[..FIRST_EXAMPLES].to_vec();
        let offered = offered.unwrap_or(&first);
        let mut stations = Self { list: parse(&text), path };
        let new: Vec<Station> = examples()
            .into_iter()
            .filter(|e| !offered.contains(&e.url) && !stations.list.iter().any(|s| s.url == e.url))
            .collect();
        if !new.is_empty() {
            stations.list.extend(new);
            let _ = stations.save();
        }
        let mut now = offered.to_vec();
        now.extend(all.into_iter().filter(|u| !offered.contains(u)));
        (stations, now)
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
        let list = examples();
        assert_eq!(parse(&to_text(&list)), list);
    }

    #[test]
    fn updates_add_new_examples_once() {
        let dir = std::env::temp_dir().join(format!("tuinamp-stations-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("stations.conf");
        let urls = |s: &Stations| s.list.iter().map(|s| s.url.clone()).collect::<Vec<_>>();
        let all: Vec<String> = EXAMPLES.iter().map(|(u, _)| u.to_string()).collect();

        // A first start: all of them, nothing written yet.
        let (s, offered) = Stations::load(path.clone(), None);
        assert_eq!((urls(&s), &offered), (all.clone(), &all));
        assert!(!path.exists());

        // A list from before 0.11.0, with one of the first examples
        // deleted and one of yours: the new ones are added after it.
        let mut old = Stations { list: examples()[1..FIRST_EXAMPLES].to_vec(), path: path.clone() };
        old.list.push(Station::new("Mine", "https://mine.example/live"));
        old.save().unwrap();
        let (s, offered) = Stations::load(path.clone(), None);
        let mut want = all[1..FIRST_EXAMPLES].to_vec();
        want.push("https://mine.example/live".into());
        want.extend(all[FIRST_EXAMPLES..].iter().cloned());
        assert_eq!(urls(&s), want);
        assert_eq!(offered.len(), all.len());

        // Saved, and deleting one: it doesn't come back.
        let (mut s, _) = Stations::load(path.clone(), Some(&offered));
        assert_eq!(urls(&s), want);
        s.list.retain(|st| st.url != all[FIRST_EXAMPLES]);
        s.save().unwrap();
        let (s, again) = Stations::load(path.clone(), Some(&offered));
        assert!(!urls(&s).contains(&all[FIRST_EXAMPLES]));
        assert_eq!(again, offered);
        let _ = fs::remove_dir_all(&dir);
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
