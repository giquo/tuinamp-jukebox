//! Patterns like `%track% - %title%`, for the tag editor's two file-name
//! helpers: read tags out of a file's name, and name a file after its tags.
//!
//! A pattern is text with fields in it. Reading, the text has to be there
//! as written and each field takes what's between; writing, each field is
//! replaced by the tag. Reading may also look at folders: with a `/` in
//! it, `%artist%/%album%/%track% - %title%` takes the last three parts of
//! the path. `%skip%` reads a part and throws it away.

use std::path::{Path, PathBuf};

use crate::ui::tag_edit::{self, FIELDS, Kind, Values};

/// Field names, and the tag each one is.
const NAMES: [(&str, usize); 10] = [
    ("title", tag_edit::TITLE),
    ("artist", tag_edit::ARTIST),
    ("albumartist", tag_edit::ALBUM_ARTIST),
    ("album", tag_edit::ALBUM),
    ("year", tag_edit::YEAR),
    ("genre", tag_edit::GENRE),
    ("track", tag_edit::TRACK),
    ("tracktotal", tag_edit::TRACK_TOTAL),
    ("disc", tag_edit::DISC),
    ("disctotal", tag_edit::DISC_TOTAL),
];

/// The fields, as the editor's hint lists them.
pub const HELP: &str = "%title% %artist% %albumartist% %album% %year% %genre% %track% %tracktotal% %disc% %disctotal%";

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Text(String),
    /// A tag field; `None` is `%skip%`.
    Field(Option<usize>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    toks: Vec<Tok>,
}

impl Pattern {
    /// Read a pattern. Errors say what's wrong, for the dialog.
    pub fn parse(s: &str) -> Result<Self, String> {
        let mut toks = Vec::new();
        let mut rest = s;
        while !rest.is_empty() {
            match rest.find('%') {
                None => {
                    toks.push(Tok::Text(rest.to_string()));
                    break;
                }
                Some(at) => {
                    if at > 0 {
                        toks.push(Tok::Text(rest[..at].to_string()));
                    }
                    let after = &rest[at + 1..];
                    let Some(end) = after.find('%') else {
                        return Err(t!("A % is missing its closing %").into());
                    };
                    let name = after[..end].to_lowercase();
                    let field = match name.as_str() {
                        "skip" => None,
                        _ => match NAMES.iter().find(|(n, _)| *n == name) {
                            Some(&(_, i)) => Some(i),
                            None => return Err(t!("No field called %{field}%", field = &after[..end])),
                        },
                    };
                    toks.push(Tok::Field(field));
                    rest = &after[end + 1..];
                }
            }
        }
        if !toks.iter().any(|t| matches!(t, Tok::Field(Some(_)))) {
            return Err(t!("Put a field in it, like %title%").into());
        }
        Ok(Self { toks })
    }

    /// The tags this pattern holds.
    pub fn fields(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .toks
            .iter()
            .filter_map(|t| match t {
                Tok::Field(f) => *f,
                Tok::Text(_) => None,
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    fn slashes(&self) -> usize {
        self.toks
            .iter()
            .map(|t| match t {
                Tok::Text(s) => s.matches('/').count(),
                Tok::Field(_) => 0,
            })
            .sum()
    }

    // ─────────────────────────── reading a name ───────────────────────────

    /// The tags in `path`'s name (without the extension), or `None` if
    /// the name doesn't fit the pattern. Fields that come out empty, or
    /// numbers that are 0, are left out rather than clearing the tag.
    pub fn read(&self, path: &Path) -> Option<Vec<(usize, String)>> {
        // As many folders as the pattern has slashes, then the name.
        let parts = self.slashes() + 1;
        let comps: Vec<String> = path
            .with_extension("")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        if comps.len() < parts {
            return None;
        }
        let subject = comps[comps.len() - parts..].join("/");
        let mut caps = Vec::new();
        if !self.matches(0, &subject, &mut caps) {
            return None;
        }
        let mut out: Vec<(usize, String)> = Vec::new();
        for (field, raw) in caps {
            let v = raw.trim();
            let v = match FIELDS[field].kind {
                Kind::Number(_) => match v.parse::<u32>() {
                    Ok(n) if n > 0 => n.to_string(),
                    _ => continue,
                },
                _ => v.to_string(),
            };
            if v.is_empty() {
                continue;
            }
            // The same field twice: the first one counts.
            if !out.iter().any(|(f, _)| *f == field) {
                out.push((field, v));
            }
        }
        Some(out)
    }

    /// Does `s` fit the tokens from `k` on? Each field takes as little as
    /// it can (at least one character) while the rest still fits, so in
    /// `%artist% - %title%` a title with " - " in it stays whole.
    fn matches(&self, k: usize, s: &str, caps: &mut Vec<(usize, String)>) -> bool {
        let Some(tok) = self.toks.get(k) else { return s.is_empty() };
        match tok {
            Tok::Text(t) => s.strip_prefix(t.as_str()).is_some_and(|rest| self.matches(k + 1, rest, caps)),
            Tok::Field(field) => {
                let number = field.is_some_and(|f| matches!(FIELDS[f].kind, Kind::Number(_)));
                // Every place the field could end: a field doesn't run into
                // a folder, and a number is digits only (spaces around it
                // are fine).
                let ends = s.char_indices().skip(1).map(|(i, _)| i).chain([s.len()]);
                let mut ends: Vec<usize> = ends
                    .filter(|&e| e > 0)
                    .take_while(|&e| {
                        let part = &s[..e];
                        !part.contains('/') && (!number || part.trim().chars().all(|c| c.is_ascii_digit()))
                    })
                    .collect();
                // Text as short as it can be; a number as long, so in
                // `%track%%title%` "07Song" is track 7, not 0.
                if number {
                    ends.reverse();
                }
                for end in ends {
                    let part = &s[..end];
                    let mark = caps.len();
                    if let Some(f) = field {
                        caps.push((*f, part.to_string()));
                    }
                    if self.matches(k + 1, &s[end..], caps) {
                        return true;
                    }
                    caps.truncate(mark);
                }
                false
            }
        }
    }

    // ─────────────────────────── naming a file ───────────────────────────

    /// The patterns for renaming can't have folders in them or `%skip%`.
    pub fn check_for_rename(&self) -> Result<(), String> {
        if self.slashes() > 0 {
            return Err(t!("Renaming keeps files in their folder: no / in it").into());
        }
        if self.toks.contains(&Tok::Field(None)) {
            return Err(t!("%skip% only works for reading names").into());
        }
        Ok(())
    }

    /// The new name for a file with these tags, keeping `path`'s
    /// extension and folder. Errors name a field that's empty.
    pub fn name(&self, path: &Path, values: &Values) -> Result<PathBuf, String> {
        let mut name = String::new();
        for tok in &self.toks {
            match tok {
                Tok::Text(t) => name.push_str(t),
                Tok::Field(None) => {}
                Tok::Field(Some(f)) => {
                    let v = values[*f].trim();
                    if v.is_empty() {
                        return Err(t!("no {field} to name it with", field = crate::i18n::tr(FIELDS[*f].label).to_lowercase()));
                    }
                    if *f == tag_edit::TRACK {
                        // 01, 02… so the files sort in order; three digits
                        // when the album has 100 tracks or more.
                        let width = if values[tag_edit::TRACK_TOTAL].len() >= 3 { 3 } else { 2 };
                        name.push_str(&format!("{v:0>width$}"));
                    } else {
                        name.push_str(&clean(v));
                    }
                }
            }
        }
        let name = name.trim().trim_end_matches('.').trim_end().to_string();
        if name.is_empty() || name.starts_with('.') {
            return Err(t!("the new name would be empty or hidden").into());
        }
        let mut file = name;
        if let Some(ext) = path.extension() {
            file.push('.');
            file.push_str(&ext.to_string_lossy());
        }
        Ok(path.with_file_name(file))
    }
}

/// A tag made safe for a file name: no folder separators, nothing Windows
/// or Android's shared storage refuses (`: * ? " < > |`), no control
/// characters. `AC/DC` becomes `AC_DC`.
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tag_edit::{ALBUM, ARTIST, TITLE, TRACK, TRACK_TOTAL, YEAR};

    fn read(pat: &str, path: &str) -> Option<Vec<(usize, String)>> {
        Pattern::parse(pat).unwrap().read(Path::new(path))
    }

    #[test]
    fn reads_track_and_title() {
        assert_eq!(
            read("%track% - %title%", "/m/A/01 - Hello.mp3"),
            Some(vec![(TRACK, "1".into()), (TITLE, "Hello".into())])
        );
    }

    #[test]
    fn the_last_field_keeps_the_separator() {
        assert_eq!(
            read("%artist% - %title%", "x/Foo - Bar - Live.flac"),
            Some(vec![(ARTIST, "Foo".into()), (TITLE, "Bar - Live".into())])
        );
    }

    #[test]
    fn numbers_take_digits_only() {
        // "Intro" isn't a track number, so it doesn't fit.
        assert_eq!(read("%track% %title%", "x/Intro Song.mp3"), None);
        assert_eq!(
            read("%track%%title%", "x/07Song.mp3"),
            Some(vec![(TRACK, "7".into()), (TITLE, "Song".into())])
        );
    }

    #[test]
    fn folders_count_with_slashes() {
        assert_eq!(
            read("%artist%/%album% (%year%)/%track% %skip%", "/m/Muse/Absolution (2003)/03 whatever.ogg"),
            Some(vec![
                (ARTIST, "Muse".into()),
                (ALBUM, "Absolution".into()),
                (YEAR, "2003".into()),
                (TRACK, "3".into()),
            ])
        );
        assert_eq!(read("%artist%/%album%/%title%", "song.mp3"), None);
    }

    #[test]
    fn bad_patterns_say_why() {
        assert!(Pattern::parse("%track - %title%").is_err());
        assert!(Pattern::parse("%nope%").unwrap_err().contains("%nope%"));
        assert!(Pattern::parse("just text").is_err());
        assert!(Pattern::parse("%skip%").is_err());
        assert!(Pattern::parse("%TITLE%").is_ok());
    }

    #[test]
    fn names_files_from_tags() {
        let mut v: Values = Default::default();
        v[TRACK] = "3".into();
        v[TITLE] = "What? / Why".into();
        v[ARTIST] = "AC/DC".into();
        let p = Pattern::parse("%track% - %artist% - %title%").unwrap();
        assert_eq!(
            p.name(Path::new("/m/a/old.MP3"), &v),
            Ok(PathBuf::from("/m/a/03 - AC_DC - What_ _ Why.MP3"))
        );
        v[TRACK_TOTAL] = "120".into();
        assert_eq!(Pattern::parse("%track%").unwrap().name(Path::new("a.mp3"), &v), Ok("003.mp3".into()));
        v[TITLE].clear();
        assert!(p.name(Path::new("a.mp3"), &v).unwrap_err().contains("title"));
    }

    #[test]
    fn rename_patterns_stay_in_the_folder() {
        assert!(Pattern::parse("%artist%/%title%").unwrap().check_for_rename().is_err());
        assert!(Pattern::parse("%skip% %title%").unwrap().check_for_rename().is_err());
        assert!(Pattern::parse("%title%").unwrap().check_for_rename().is_ok());
    }
}
