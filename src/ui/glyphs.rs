//! The icons on buttons, tabs and list rows, in three sets: Nerd Font
//! glyphs (the default), plain Unicode symbols that most fonts have, and
//! ASCII for terminals with neither.
//!
//! Set with `glyphs` in config.toml, `--glyphs` on start, or `i` in
//! Settings → Theme. The visualizer, seek bar and borders use braille,
//! blocks and box drawing, which aren't Nerd Font glyphs, so they look
//! the same in every set.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Nerd,
    Unicode,
    Ascii,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Nerd, Mode::Unicode, Mode::Ascii];

    /// As written in config.toml and on the command line.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Nerd => "nerd",
            Mode::Unicode => "unicode",
            Mode::Ascii => "ascii",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name().eq_ignore_ascii_case(s.trim()))
    }

    /// As shown in Settings.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Nerd => "Nerd Font",
            Mode::Unicode => "Unicode",
            Mode::Ascii => "ASCII",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Mode::Nerd => Mode::Unicode,
            Mode::Unicode => Mode::Ascii,
            Mode::Ascii => Mode::Nerd,
        }
    }

    pub fn glyphs(self) -> &'static Glyphs {
        match self {
            Mode::Nerd => &NERD,
            Mode::Unicode => &UNICODE,
            Mode::Ascii => &ASCII,
        }
    }
}

/// One set of icons. The ones marked "one column" go in a list column
/// one cell wide; the rest can be wider.
pub struct Glyphs {
    // Panel, tab and pane titles. Empty in the plain sets: the title is
    // then just its name.
    pub t_playlist: &'static str,
    pub t_manage: &'static str,
    pub t_queue: &'static str,
    pub t_library: &'static str,
    pub t_radio: &'static str,
    pub t_online: &'static str,
    pub t_album_artist: &'static str,
    pub t_artist: &'static str,
    pub t_album: &'static str,
    pub t_tracks: &'static str,
    pub t_stations: &'static str,
    pub t_on_air: &'static str,

    // Player buttons.
    pub prev: &'static str,
    pub play: &'static str, // one column
    pub pause: &'static str,
    pub stop: &'static str, // one column
    pub next: &'static str,
    pub shuffle: &'static str,
    pub repeat: &'static str,
    pub vol: &'static str,
    pub mute: &'static str,
    pub eq: &'static str,

    // What a track or list is.
    pub music: &'static str,   // one column
    pub radio: &'static str,
    pub youtube: &'static str, // one column
    pub soundcloud: &'static str, // one column
    pub liked: &'static str,
    pub liked_music: &'static str,
    pub watch_later: &'static str,
    pub yt_playlist: &'static str,
    pub subscriptions: &'static str,
    pub history: &'static str,
    /// The Player's heart: a YouTube song you've liked.
    pub heart: &'static str,
    /// An online song downloaded and kept (in the cache).
    pub stored: &'static str,
}

impl Glyphs {
    /// The icon of a song from `source` (one column).
    pub fn source(&self, source: crate::online::Source) -> &'static str {
        match source {
            crate::online::Source::Youtube => self.youtube,
            crate::online::Source::Soundcloud => self.soundcloud,
        }
    }

    /// "󰲸 Playlist", or just "Playlist" with no icon.
    pub fn title(icon: &str, name: &str) -> String {
        if icon.is_empty() { name.to_string() } else { format!("{icon} {name}") }
    }
}

/// Nerd Font glyphs: Font Awesome for the buttons, Material Design for
/// the titles.
pub const NERD: Glyphs = Glyphs {
    t_playlist: "\u{f0cb8}",    // md-playlist_music
    t_manage: "\u{f0900}",      // md-playlist_edit
    t_queue: "\u{f0411}",       // md-playlist_play
    t_library: "\u{f0ba9}",     // md-library_shelves
    t_radio: "\u{f0439}",       // md-radio
    t_online: "\u{f059f}",      // md-web
    t_album_artist: "\u{f0849}", // md-account_group
    t_artist: "\u{f0803}",      // md-account_music
    t_album: "\u{f0025}",       // md-album
    t_tracks: "\u{f0387}",      // md-music_note
    t_stations: "\u{f0439}",    // md-radio
    t_on_air: "\u{f0bbb}",      // md-access_point

    prev: "\u{f048}",
    play: "\u{f04b}",
    pause: "\u{f04c}",
    stop: "\u{f04d}",
    next: "\u{f051}",
    shuffle: "\u{f074}",
    repeat: "\u{f01e}",
    vol: "\u{f028}",
    mute: "\u{f026}",
    eq: "\u{f1de}",    // fa-sliders

    music: "\u{f001}",
    radio: "\u{f0439}",       // md-radio
    youtube: "\u{f05c3}",     // md-youtube
    soundcloud: "\u{f04c0}",  // md-soundcloud
    liked: "\u{f0513}",       // md-thumb_up
    liked_music: "\u{f02d1}", // md-heart
    watch_later: "\u{f0150}", // md-clock_outline
    yt_playlist: "\u{f0cb8}", // md-playlist_music
    subscriptions: "\u{f0d40}", // md-youtube_subscription
    history: "\u{f02da}",      // md-history
    heart: "\u{f02d1}",        // md-heart
    stored: "\u{f0193}",       // md-content_save (a floppy disk)
};

/// Symbols from the Geometric Shapes, Arrows and Miscellaneous blocks,
/// which ship with nearly every monospace font, all one column wide.
pub const UNICODE: Glyphs = Glyphs {
    t_playlist: "",
    t_manage: "",
    t_queue: "",
    t_library: "",
    t_radio: "",
    t_online: "",
    t_album_artist: "",
    t_artist: "",
    t_album: "",
    t_tracks: "",
    t_stations: "",
    t_on_air: "",

    prev: "|◀",
    play: "▶",
    pause: "‖",
    stop: "■",
    next: "▶|",
    shuffle: "⇄",
    repeat: "↻",
    vol: "◁)",
    mute: "◁×",
    eq: "≋",

    music: "♪",
    radio: "≋",
    youtube: "▷",
    soundcloud: "☁",
    liked: "+",
    liked_music: "♥",
    watch_later: "◷",
    yt_playlist: "≡",
    subscriptions: "▶",
    history: "↺",
    heart: "♥",
    stored: "▣",
};

/// Only ASCII.
pub const ASCII: Glyphs = Glyphs {
    t_playlist: "",
    t_manage: "",
    t_queue: "",
    t_library: "",
    t_radio: "",
    t_online: "",
    t_album_artist: "",
    t_artist: "",
    t_album: "",
    t_tracks: "",
    t_stations: "",
    t_on_air: "",

    prev: "|<",
    play: ">",
    pause: "||",
    stop: "#",
    next: ">|",
    shuffle: "SHUF",
    repeat: "RPT",
    vol: "<)",
    mute: "<x",
    eq: "EQ",

    music: "*",
    radio: "~",
    youtube: "Y",
    soundcloud: "S",
    liked: "+",
    liked_music: "<3",
    watch_later: "@",
    yt_playlist: "=",
    subscriptions: ">",
    history: "<",
    heart: "<3",
    stored: "#",
};

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn names_round_trip() {
        for m in Mode::ALL {
            assert_eq!(Mode::parse(m.name()), Some(m));
        }
        assert_eq!(Mode::parse(" ASCII "), Some(Mode::Ascii));
        assert_eq!(Mode::parse("emoji"), None);
    }

    #[test]
    fn one_column_glyphs_are_one_column() {
        for m in Mode::ALL {
            let g = m.glyphs();
            for s in [g.play, g.stop, g.music, g.youtube, g.soundcloud] {
                assert_eq!(s.width(), 1, "{m:?} {s:?}");
            }
        }
    }

    #[test]
    fn plain_sets_are_plain() {
        let fields = |g: &Glyphs| {
            [g.prev, g.play, g.pause, g.stop, g.next, g.shuffle, g.repeat, g.vol, g.mute, g.eq, g.music,
             g.radio, g.youtube, g.soundcloud, g.liked, g.liked_music, g.watch_later, g.yt_playlist, g.subscriptions,
             g.history, g.heart, g.stored]
        };
        // Nothing from the Private Use Area, where Nerd Font glyphs are.
        let private = |c: char| ('\u{e000}'..='\u{f8ff}').contains(&c) || c >= '\u{f0000}';
        for s in fields(&UNICODE) {
            assert!(!s.chars().any(private), "{s:?}");
        }
        for s in fields(&ASCII) {
            assert!(s.is_ascii(), "{s:?}");
        }
    }
}
