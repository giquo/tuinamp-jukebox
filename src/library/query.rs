//! The search syntax typed after `/`.
//!
//! Plain words match anywhere (title, artist, album artist, album). A prefix
//! limits a word to one field, and quotes keep words together:
//!
//! ```text
//! daft disc                 "daft" and "disc" anywhere
//! a:daft                    artist contains "daft"
//! aa:"various artists"      album artist contains "various artists"
//! al:discovery t:"one more" album and title
//! ```
//!
//! Every term must match. Matching ignores case and accents, like before:
//! `a:sigur ros` finds "Sigur Rós".

use super::{Item, normalize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// No prefix: title, artist, album artist or album.
    Any,
    Artist,
    AlbumArtist,
    Album,
    Title,
}

impl Field {
    /// `"aa"` → `AlbumArtist`. Short and long names both work, in any case.
    fn from_prefix(p: &str) -> Option<Self> {
        Some(match p.to_lowercase().as_str() {
            "a" | "artist" => Self::Artist,
            "aa" | "albumartist" => Self::AlbumArtist,
            "al" | "album" => Self::Album,
            "t" | "title" => Self::Title,
            _ => return None,
        })
    }
}

/// One piece of the search: some text that must appear in a field.
#[derive(Debug, PartialEq, Eq)]
pub struct Term {
    pub field: Field,
    /// Already lowercase and accent-free.
    pub text: String,
}

impl Term {
    pub fn matches(&self, item: &Item) -> bool {
        let text = self.text.as_str();
        match self.field {
            Field::Any => {
                item.title_key.contains(text)
                    || item.artist_key.contains(text)
                    || item.album_artist_key.contains(text)
                    || item.album_key.contains(text)
            }
            Field::Artist => item.artist_key.contains(text),
            Field::AlbumArtist => item.album_artist_key.contains(text),
            Field::Album => item.album_key.contains(text),
            Field::Title => item.title_key.contains(text),
        }
    }
}

/// Split a search into terms.
///
/// This runs on every keystroke, so half-typed searches must work too: an
/// unclosed quote runs to the end, and a bare `a:` with nothing after it is
/// dropped (it would match everything anyway). A colon that isn't after a
/// known prefix is just text, so `re:mix` searches for "re:mix".
pub fn parse(query: &str) -> Vec<Term> {
    let mut terms = Vec::new();
    let mut chars = query.chars().peekable();
    loop {
        // Skip spaces between terms.
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        if chars.peek().is_none() {
            break;
        }

        let mut field = Field::Any;
        let mut text = String::new();
        let mut in_quotes = false;
        // Did this term have a quote yet? A prefix must come before it,
        // so `"a:b"` is the text "a:b", not artist "b".
        let mut quoted = false;
        while let Some(c) = chars.next_if(|&c| in_quotes || !c.is_whitespace()) {
            match c {
                '"' => {
                    in_quotes = !in_quotes;
                    quoted = true;
                }
                ':' if !quoted && field == Field::Any => match Field::from_prefix(&text) {
                    Some(f) => {
                        field = f;
                        text.clear();
                    }
                    None => text.push(c),
                },
                _ => text.push(c),
            }
        }

        let text = normalize(text.trim());
        if !text.is_empty() {
            terms.push(Term { field, text });
        }
    }
    terms
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::model::Track;

    fn term(field: Field, text: &str) -> Term {
        Term {
            field,
            text: text.into(),
        }
    }

    #[test]
    fn plain_words_match_anywhere() {
        assert_eq!(
            parse("Daft  disc"),
            vec![term(Field::Any, "daft"), term(Field::Any, "disc")]
        );
    }

    #[test]
    fn prefixes_pick_a_field() {
        assert_eq!(
            parse("a:daft aa:punk al:disc t:one"),
            vec![
                term(Field::Artist, "daft"),
                term(Field::AlbumArtist, "punk"),
                term(Field::Album, "disc"),
                term(Field::Title, "one"),
            ]
        );
        assert_eq!(parse("albumartist:x")[0].field, Field::AlbumArtist);
    }

    #[test]
    fn quotes_keep_words_together() {
        assert_eq!(
            parse(r#"al:"random access" "one more""#),
            vec![
                term(Field::Album, "random access"),
                term(Field::Any, "one more")
            ]
        );
    }

    #[test]
    fn half_typed_searches() {
        // Just typed the prefix: no term yet, so everything still shows.
        assert_eq!(parse("a:"), vec![]);
        // Quote not closed yet.
        assert_eq!(
            parse(r#"al:"random acc"#),
            vec![term(Field::Album, "random acc")]
        );
    }

    #[test]
    fn colons_that_arent_prefixes_are_text() {
        assert_eq!(parse("re:mix"), vec![term(Field::Any, "re:mix")]);
        assert_eq!(parse(r#""a:b""#), vec![term(Field::Any, "a:b")]);
        assert_eq!(parse("t:a:b"), vec![term(Field::Title, "a:b")]);
    }

    #[test]
    fn accents_and_case_are_ignored() {
        assert_eq!(parse("A:Rós"), vec![term(Field::Artist, "ros")]);
        assert_eq!(parse("AA:x")[0].field, Field::AlbumArtist);
    }

    #[test]
    fn matches_only_its_field() {
        let item = Item::new(Track {
            path: "/music/one.flac".into(),
            mtime: 0,
            size: 0,
            title: Some("One More Time".into()),
            artist: Some("Daft Punk".into()),
            album_artist: Some("Daft Punk".into()),
            album: Some("Discovery".into()),
            genre: None,
            year: None,
            disc: None,
            track_no: None,
            compilation: false,
            duration_ms: 0,
            bitrate: None,
            sample_rate: None,
            date_added: 0,
            play_count: 0,
            last_played: None,
        });
        let hit = |q: &str| parse(q).iter().all(|t| t.matches(&item));
        assert!(hit("daft one"));
        assert!(hit("t:one al:disc"));
        assert!(hit(r#"t:"more time""#));
        assert!(!hit("t:daft")); // "daft" is the artist, not the title
        assert!(!hit("al:one"));
    }
}
