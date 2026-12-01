//! Languages: English, Español, Deutsch, Français, Italiano, Português.
//!
//! Every text the app shows goes through `t!`: `t!("Saved")`, or with
//! values, `t!("Saved {name}", name = n)`. The English text is the key,
//! so English needs no file, and a text a language doesn't have yet shows
//! in English. Each other language is one file in `src/lang/`, built into
//! the program: `"Saved {name}" = "Guardado {name}"`. Adding a language
//! is one more file, and one more row in `Lang`.
//!
//! Texts in tables (the cheatsheet, the status line's hints) are marked
//! with `n!` instead, which leaves them as they are, and translated with
//! `tr` where they're drawn. The tests find both marks in the source and
//! check every language has every text, with the same `{names}` in it.
//!
//! The language is picked on the first start from the system's (`LANG`
//! and the like; the user locale on Windows), if it's one of these, else
//! English, and then kept in config.toml (Settings → Language).

use std::{
    collections::HashMap,
    fmt::Display,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Es,
    De,
    Fr,
    It,
    Pt,
}

impl Lang {
    pub const ALL: [Lang; 6] = [Lang::En, Lang::Es, Lang::De, Lang::Fr, Lang::It, Lang::Pt];

    /// As in config.toml, and the start of a locale ("es_CO.UTF-8").
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
            Lang::De => "de",
            Lang::Fr => "fr",
            Lang::It => "it",
            Lang::Pt => "pt",
        }
    }

    /// Its own name, as Settings lists it.
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Es => "Español",
            Lang::De => "Deutsch",
            Lang::Fr => "Français",
            Lang::It => "Italiano",
            Lang::Pt => "Português",
        }
    }

    /// "es", "Español", "es_CO.UTF-8", "pt-BR" → a language.
    pub fn parse(s: &str) -> Option<Lang> {
        let s = s.trim();
        let start: String = s.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_lowercase();
        Lang::ALL
            .into_iter()
            .find(|l| l.code() == start || l.name().eq_ignore_ascii_case(s))
    }

    /// The system's language, if it's one of these.
    pub fn from_system() -> Option<Lang> {
        // LANGUAGE is GNU's list of choices ("es:en"); the rest one each.
        for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(var)
                && !v.is_empty()
            {
                // "C" or "POSIX" set on purpose means English.
                return v.split(':').find_map(Lang::parse).or(Some(Lang::En));
            }
        }
        sys_locale::get_locale().and_then(|l| Lang::parse(&l))
    }

    /// The file of texts, `src/lang/<code>.toml`; None for English.
    fn file(self) -> Option<&'static str> {
        match self {
            Lang::En => None,
            Lang::Es => Some(include_str!("lang/es.toml")),
            Lang::De => Some(include_str!("lang/de.toml")),
            Lang::Fr => Some(include_str!("lang/fr.toml")),
            Lang::It => Some(include_str!("lang/it.toml")),
            Lang::Pt => Some(include_str!("lang/pt.toml")),
        }
    }

    fn index(self) -> usize {
        Lang::ALL.iter().position(|l| *l == self).unwrap_or(0)
    }
}

/// The language in use, as an index into `Lang::ALL`.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang.index(), Ordering::Relaxed);
}

pub fn current() -> Lang {
    Lang::ALL[CURRENT.load(Ordering::Relaxed)]
}

type Table = HashMap<&'static str, &'static str>;

/// Each language's texts, read from its file the first time it's used.
/// Leaked: they're needed until the program ends anyway.
static TABLES: [OnceLock<Table>; 6] = [const { OnceLock::new() }; 6];

fn table(lang: Lang) -> &'static Table {
    TABLES[lang.index()].get_or_init(|| lang.file().map(parse).unwrap_or_default())
}

/// A language file: `"English" = "translation"` lines.
fn parse(text: &'static str) -> Table {
    let doc: toml_edit::DocumentMut = text.parse().expect("language files are valid TOML");
    doc.iter()
        .filter_map(|(k, v)| {
            let v = v.as_str()?;
            let k: &'static str = Box::leak(k.to_string().into_boxed_str());
            let v: &'static str = Box::leak(v.to_string().into_boxed_str());
            Some((k, v))
        })
        .collect()
}

/// `english` in the language in use (itself if there's no translation).
pub fn tr(english: &'static str) -> &'static str {
    match current() {
        Lang::En => english,
        lang => table(lang).get(english).copied().unwrap_or(english),
    }
}

/// Put values into a translated text: `{name}` → the value of `name`.
pub fn fill(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out += &rest[..open];
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                let name = &after[..close];
                match values.iter().find(|(n, _)| *n == name) {
                    Some((_, v)) => out += &v.to_string(),
                    None => {
                        out += "{";
                        out += name;
                        out += "}";
                    }
                }
                rest = &after[close + 1..];
            }
            None => {
                out += &rest[open..];
                rest = "";
            }
        }
    }
    out + rest
}

/// A text in the language in use: `t!("Saved")` → `&'static str`, or
/// `t!("Saved {name}", name = n)` → `String`.
macro_rules! t {
    ($s:literal) => {
        $crate::i18n::tr($s)
    };
    ($s:literal, $($k:ident = $v:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($s), &[$((stringify!($k), &$v as &dyn std::fmt::Display)),+])
    };
}

/// A text to translate later, where it's drawn (with `tr`): in tables,
/// which must stay constant. Just marks it for the tests.
macro_rules! n {
    ($s:literal) => {
        $s
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_parse() {
        assert_eq!(Lang::parse("es_CO.UTF-8"), Some(Lang::Es));
        assert_eq!(Lang::parse("pt-BR"), Some(Lang::Pt));
        assert_eq!(Lang::parse("Deutsch"), Some(Lang::De));
        assert_eq!(Lang::parse("C"), None);
        assert_eq!(Lang::parse("nl_NL"), None);
        for l in Lang::ALL {
            assert_eq!(Lang::parse(l.code()), Some(l));
        }
    }

    #[test]
    fn values_fill_in() {
        let n = 3;
        assert_eq!(fill("{n} of {total}", &[("n", &n), ("total", &"7")]), "3 of 7");
        assert_eq!(fill("{missing} {", &[]), "{missing} {");
    }

    /// Every `t!("…")` and `n!("…")` text in the source, unescaped.
    fn marked_texts() -> Vec<String> {
        let mut found = Vec::new();
        let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
        while let Some(dir) = dirs.pop() {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("i18n.rs") {
                    found.extend(literals(&std::fs::read_to_string(&p).unwrap()));
                }
            }
        }
        found.extend(extra());
        found.sort();
        found.dedup();
        found
    }

    /// Texts translated from tables that aren't marked in the source.
    fn extra() -> Vec<String> {
        let mut v: Vec<String> = crate::config::keymap::DEFS.iter().map(|d| d.desc.to_string()).collect();
        v.extend(crate::config::keymap::group_names().into_iter().map(String::from));
        v
    }

    /// The strings right after `t!(` and `n!(` in `src`.
    fn literals(src: &str) -> Vec<String> {
        let mut out = Vec::new();
        for mark in ["t!(", "n!("] {
            let mut rest = src;
            while let Some(i) = rest.find(mark) {
                // Not the end of another macro's name (format!, println!).
                let glued = rest[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_');
                rest = &rest[i + mark.len()..];
                // The text may start on the next line.
                let text = rest.trim_start();
                if glued || !text.starts_with('"') {
                    continue;
                }
                rest = &text[1..];
                let mut s = String::new();
                let mut chars = rest.chars();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match chars.next() {
                            // A line break escaped away: so is the
                            // next line's indent.
                            Some('\n') => {
                                while chars.clone().next().is_some_and(char::is_whitespace) {
                                    chars.next();
                                }
                            }
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(c) => s.push(c),
                            None => {}
                        },
                        c => s.push(c),
                    }
                }
                out.push(s);
            }
        }
        out
    }

    /// `{name}`s in a text.
    fn holes(s: &str) -> Vec<String> {
        let mut v: Vec<String> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(n, _)| n.to_string()))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn every_language_has_every_text() {
        let texts = marked_texts();
        assert!(texts.len() > 100, "found only {}", texts.len());
        for l in Lang::ALL.into_iter().skip(1) {
            let t = table(l);
            let missing: Vec<&String> = texts.iter().filter(|s| !t.contains_key(s.as_str())).collect();
            assert!(missing.is_empty(), "{} lacks {} texts: {:#?}", l.name(), missing.len(), missing);
            let unused: Vec<&&str> = t.keys().filter(|k| !texts.iter().any(|s| s == *k)).collect();
            assert!(unused.is_empty(), "{} has texts no longer used: {unused:#?}", l.name());
            for (k, v) in t {
                assert_eq!(holes(k), holes(v), "{}: {k:?} → {v:?}", l.name());
            }
        }
    }
}
