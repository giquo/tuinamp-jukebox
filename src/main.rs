//! TUInamp Jukebox.
//!
//! The library (`library/`), playlist (`playlist.rs`), internet radio
//! (`radio/`) and audio playback (`player.rs`, with the analyzer in
//! `spectrum.rs`) are real. Still fake: saved playlists (the Manage tab)
//! and shuffle.

#[macro_use]
mod i18n;
mod album_view;
mod art;
mod clipboard;
mod eq;
mod eq_dialog;
mod larry;
mod columns;
mod glyphs;
mod keymap;
mod library;
mod memory;
mod now_playing;
#[cfg(target_os = "linux")]
mod mpris;
mod player;
mod playlist;
mod radio;
mod saved;
mod session;
mod remote;
mod settings;
mod settings_dialog;
mod shuffle;
mod sidebar;
mod spectrum;
mod stretch;
mod tag_edit;
mod tag_pattern;
mod theme;
mod theme_edit;
mod visualizer;
mod waveform;
mod youtube;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use color_eyre::Result;
use library::{
    Library,
    browse::{AlbumSort, ArtistMode, Browser},
    scan::{self, ScanEvent, ScanReport},
};
use art::Cover;
use player::Audio;
use playlist::{Entry, Playlist};
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::{
        event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture},
        execute,
    },
    crossterm::event::{
        self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
        MouseEventKind,
    },
    layout::{Constraint, Flex, Layout, Margin, Position, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Cell, Clear, List, ListItem, ListState, Paragraph, Row,
        Table, TableState, Wrap,
    },
};
use spectrum::Analyzer;
use tag_edit::TagEditor;
use theme_edit::ThemeEditor;
use settings::Settings;
use settings_dialog::{FolderInfo, SettingsDialog};
use theme::Theme;
use glyphs::Glyphs;
use sidebar::Sidebar;


#[derive(Clone, Copy, PartialEq)]
enum Repeat {
    Playlist,
    Single,
    Off,
}

/// Where the loaded track came from, which decides what plays next.
enum PlayFrom {
    /// The playlist.
    Playlist,
    /// Started with Enter in the library (a track or an album) or on a
    /// YouTube result. Holds a snapshot of what plays from there: the
    /// whole Tracks pane (or the one song). It never runs on into the
    /// playlist: once it's done, playback stops (or, with repeat, goes
    /// round again). A snapshot, so browsing elsewhere doesn't change
    /// what's coming up.
    Library(Playlist),
    /// The play queue (`e`), like Rhythmbox's: its first track is the one
    /// playing. Each one leaves the queue once played or skipped; when it
    /// runs out, playback goes back to `App::resume_from`.
    Queue,
}

/// How the panels are arranged, picked from the terminal size each frame.
#[derive(Clone, Copy, PartialEq)]
enum Screen {
    /// The Playlist right of the main panel.
    Wide,
    /// The Playlist under the main panel (or in its place).
    Narrow,
}

/// What the screen's height leaves room for, under the Player.
#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code)] // revamp-ui: Single and PlayerOnly no longer come up
enum Tier {
    /// Everything: Artist and Album over Tracks (wide), or over the
    /// Playlist (narrow).
    Full,
    /// One area under the Player: Artist and Album, or Tracks in their
    /// place (and on a narrow screen the Playlist too).
    Single,
    /// The Player alone.
    PlayerOnly,
    /// The Player alone, small: no art, no visualizer.
    Compact,
    /// Not even that fits: a note saying so.
    TooSmall,
}

impl Tier {
    /// `bordered`: whether the panels have borders (the Terminal theme),
    /// which takes rows; see `min_height`.
    fn of(width: u16, height: u16, bordered: bool) -> Self {
        if width < MIN_WIDTH || height < min_height(bordered) {
            return Tier::TooSmall;
        }
        // revamp-ui: under the status line and the transport bar, room
        // for the sidebar and a view; else the Player alone, compact.
        let bar = if bordered { 6 } else { 4 };
        match height.checked_sub(1 + bar) {
            Some(below) if below >= CONTENT_MIN_ROWS => Tier::Full,
            _ => Tier::Compact,
        }
    }

    /// Whether anything shows under the Player.
    fn has_panels(self) -> bool {
        matches!(self, Tier::Full | Tier::Single)
    }
}

/// Rows the sidebar and the view need over the transport bar; with fewer,
/// only the Player shows (compact).
const CONTENT_MIN_ROWS: u16 = 8;
/// Rows the sidebar and the view need under the whole Player for it to
/// go on top; with fewer, it's the transport bar at the bottom.
const TOP_CONTENT_MIN_ROWS: u16 = 20;
/// Player panel height: borders, a free row, the title, 12 rows of
/// content and a free row. Without borders the bottom one is the gap under
/// the panel, and the top one a 13th row of content.
const PLAYER_HEIGHT: u16 = 17;
/// Rows of the seek bar: a waveform SEEK_ROWS × 4 braille dots tall.
const SEEK_ROWS: u16 = 3;

/// What the session files hold: the playlist's and the queue's paths, and
/// the rest. See `App::session_now`.
type SessionState = (Vec<PathBuf>, Vec<PathBuf>, session::Session);

/// How often the session (playlist, track and position) is written, if
/// it changed. See `session`.
const SESSION_EVERY: Duration = Duration::from_secs(5);
/// How long after a track change to give freed memory back (see
/// `memory`): its cover, waveform and decoder are loaded by then, and a
/// crossfade is over.
const TRIM_AFTER: Duration = Duration::from_secs(8);
/// How often the loop looks at keys and background work, and the frame
/// rate while something on screen moves.
const TICK: Duration = Duration::from_millis(50);
/// With nothing moving, the screen is still redrawn this often, in case
/// something changed that nothing told the loop about.
const IDLE_REDRAW: Duration = Duration::from_secs(1);

/// From this width the Playlist sits right of the main panel (at 30%,
/// its 30 columns); below it, under it.
const WIDE_MIN_WIDTH: u16 = 100;
/// Where the source lives (Settings → About).
const REPO_URL: &str = "github.com/giquo/tuinamp-jukebox";
/// The narrowest the Player fits in; below it, or below `min_height`, only
/// a note that the terminal is too small.
const MIN_WIDTH: u16 = 60;
/// Tracks shown in place of the compact Player (`g t`) must show at least
/// this many tracks; see `min_height`.
const MIN_TRACK_ROWS: u16 = 3;

/// The shortest screen where Tracks, in the Player's place, still shows
/// MIN_TRACK_ROWS tracks: the status line, the tab bar, Tracks' title, the
/// free row under it, its header and its footer; with borders, the main
/// panel's and Tracks' too.
const fn min_height(bordered: bool) -> u16 {
    let chrome = if bordered { 10 } else { 6 };
    chrome + MIN_TRACK_ROWS
}
/// Rows Tracks (wide) or the Playlist (narrow) need under Artist and Album
/// for both to show; with fewer, Tracks takes Artist and Album's place.
#[allow(dead_code)]
const REST_MIN_ROWS: u16 = 10;
/// Rows the one area under the Player needs; with fewer, only the Player
/// shows.
#[allow(dead_code)]
const ZONE_MIN_ROWS: u16 = 15;
/// Library width needed for two of Artist / Album / Tracks; below it, one.
#[allow(dead_code)]
const TWO_PANES_MIN_WIDTH: u16 = 70;
/// Below this width a wide Youtube tab splits My YouTube, the results and
/// the Playlist 30/40/30, so the side panes stay readable; above it,
/// 20/60/20.
const YT_EVEN_MAX_WIDTH: u16 = 160;
/// How tall Artist and Album are, side by side over Tracks (wide) or the
/// Playlist (narrow).
const LIBRARY_TOP_ROWS: u16 = 12;
/// Station rows shown under the radio when the Radio tab isn't side by side.
const STATION_ROWS: u16 = 4;

/// Which panel receives j/k. Laid out like a wide screen:
///
/// ```text
///   Player
///   Artist | Album | Playlist
///   Tracks         |
/// ```
/// Ctrl+h/j/k/l moves between them; see `move_focus`.
#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Player,
    /// The left sidebar (see `sidebar`).
    Sidebar,
    Playlist,
    /// 0 artist, 1 album, 2 tracks
    Library(usize),
}

/// What's under a spot on the screen, for taps and clicks. `draw` records
/// these as it lays things out (see `App::hits`).
#[derive(Clone, Copy)]
enum Hit {
    /// Anywhere in a panel not covered by something more specific.
    Panel(Focus),
    /// Tab chips, numbered like the 1-6 keys (0-2 playlist, 3-5 library).
    #[allow(dead_code)] // revamp-ui: no tabs
    Tab(usize),
    Search,
    /// A list's rows; `first` is the item in the area's top row.
    Rows { list: RowList, first: usize },
    Prev,
    PlayPause,
    Stop,
    Next,
    Shuffle,
    Repeat,
    /// The seek bar itself (without the time label).
    Seek,
    /// The volume bar (without its label): standing up, or lying down in
    /// the compact Player.
    Volume,
    /// The EQ toggle: opens the equalizer.
    Eq,
    /// Equalizer dialog: a slider (0 the preamp, 1-10 the bands), the
    /// on / off chip, the preset's name, and a row of the preset list.
    EqSlider(usize),
    EqOnOff,
    EqPresets,
    EqPresetRow(usize),
    /// The Player's title: Settings → About.
    About,
    /// The volume label: mute.
    Mute,
    /// Inside a dialog, where nothing more specific was tapped.
    Dialog,
    /// Settings dialog: its tabs, and its rows (a folder row on the
    /// Library tab, a theme's index on the Theme tab).
    SettingsTab(usize),
    SettingsRow(usize),
    /// An icon set in Settings → Theme.
    SettingsGlyphs(glyphs::Mode),
    /// Tag editor: a field's row.
    TagRow(usize),
    /// The buttons on the Playlist and Manage tabs' bottom row.
    Button(PlButton),
    /// The visualizer: its next look.
    Visualizer,
    /// The transport bar's track: Now Playing.
    NowPlaying,
    /// The sidebar's rows; `first` is the row at the top.
    SideRow { first: usize },
}

#[derive(Clone, Copy, PartialEq)]
enum PlButton {
    Save,
    SaveAs,
    Load,
    Append,
    Rename,
    Delete,
    ClearQueue,
}

/// A YouTube song as a playlist entry.
fn song_entry(song: &youtube::Song) -> Entry {
    Entry {
        path: youtube::path_for(&song.id),
        title: song.title.clone(),
        artist: song.channel.clone(),
        album: String::new(),
        duration_ms: song.secs * 1000,
        bitrate: None,
        sample_rate: None,
    }
}

/// What a `/` filter in the Youtube tab is typed into.
#[derive(Clone, Copy, PartialEq)]
enum YtFilter {
    /// My YouTube's lists, by name.
    Lists,
    /// The songs of the list open in the results.
    Songs,
}

/// The line showing a Youtube tab filter: being typed (with a cursor),
/// or kept (Esc clears it).
fn filter_line(t: &Theme, filter: &str, typing: bool) -> Vec<Span<'static>> {
    if typing {
        vec![
            Span::from(t!(" FILTER ")).bg(t.search).fg(t.on_accent).bold(),
            Span::from(" /").fg(t.search).bold(),
            Span::from(filter.to_string()).fg(t.fg).bold(),
            Span::from("█").fg(t.search),
        ]
    } else {
        vec![
            Span::from(format!(" /{} ", filter)).fg(t.search).bold(),
            Span::from(t!(" Esc clears")).fg(t.dim),
        ]
    }
}

/// `filter`'s words (accents and case aside), each of which a row must
/// contain to show.
fn filter_words(filter: &str) -> Vec<String> {
    library::normalize(filter).split_whitespace().map(String::from).collect()
}

fn matches_words(words: &[String], text: &str) -> bool {
    let text = library::normalize(text);
    words.iter().all(|w| text.contains(w.as_str()))
}

#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)] // revamp-ui: Albums has no pane
enum RowList {
    Playlist,
    Saved,
    Artists,
    Albums,
    Tracks,
    Stations,
    Queue,
    Youtube,
    /// My YouTube: your likes and playlists, beside the results.
    YtLists,
}

/// A YouTube song playing while it downloads (see `youtube`).
struct YtStream {
    path: PathBuf,
    stream: radio::stream::Stream,
    /// Start playing once it's handed to the player (else: paused).
    start: bool,
    /// Handed to the player already.
    attached: bool,
}

/// The F1 cheatsheet: sections of (keys, what they do).
const HELP: &[(&str, &[(&str, &str)])] = &[
    (
        n!("Normal"),
        &[
            ("@down @up", n!("move")),
            ("@page_up @page_down", n!("move a page")),
            ("@half_page_down @half_page_up", n!("move half a page")),
            ("@top @bottom", n!("top / bottom")),
            ("@focus_left @focus_down @focus_up @focus_right", n!("move between panels")),
            ("@tab_library @tab_radio @tab_youtube", n!("Library · Radio · Youtube")),
            ("@tab_playlist @tab_manage", n!("Playlist · Manage")),
            ("@enter", n!("play selected track or album (else play/pause)")),
            ("@play_pause", n!("play / pause")),
            ("@stop", n!("stop")),
            ("@prev @next", n!("previous / next track")),
            ("@player.seek_back @player.seek_forward", n!("Player: seek ∓5 s · Tracks: columns")),
            ("@slower @faster", n!("slower / faster: 0.25× to 2×, same pitch")),
            ("@normal_speed", n!("back to 1×")),
            ("@ab_mark", n!("A-B repeat: set A · set B · off")),
            ("@ab_type", n!("A-B repeat: type A and B (m:ss)")),
            ("@toggle_time", n!("elapsed / remaining time")),
            ("@volume_up @volume_down", n!("volume")),
            ("@mute", n!("mute")),
            ("@shuffle", n!("shuffle")),
            ("@repeat", n!("repeat: all / one / off")),
            ("@equalizer", n!("equalizer: 10 bands, presets, on / off")),
            ("@add_to_playlist", n!("add to playlist")),
            ("@play_next", n!("play next (right after the current track)")),
            ("@edit_tags", n!("track info · edit tags")),
            ("@visual @visual_all", n!("select tracks · all (Tracks)")),
            ("@search", n!("search the library (playlist: find in it)")),
            ("@clear_search", n!("clear search")),
            ("@artist_mode", n!("artist / album artist")),
            ("@rescan", n!("rescan library")),
            ("@next_theme", n!("next theme (light or dark)")),
            ("@next_visualizer", n!("next visualizer: bars, mirror, mirror L/R, line, scope, meter, LED, dots, lumi")),
            ("@settings", n!("settings: folders, theme, fades, radio, YouTube")),
            ("@help", n!("this cheatsheet (type to filter it)")),
            ("@quit", n!("quit")),
        ],
    ),
    (
        n!("Go to   g …"),
        &[
            ("@go_now_playing", n!("Now Playing")),
            ("@go_current", n!("current track")),
            ("@go_playlist", n!("playlist")),
            ("@go_manage", n!("manage")),
            ("@go_artist", n!("artists")),
            ("@go_album", n!("albums")),
            ("@go_tracks", n!("tracks")),
            ("@top", n!("top of the list")),
        ],
    ),
    (
        n!("Playlist   tab 7"),
        &[
            ("@playlist.cut", n!("cut the track (it keeps playing)")),
            ("@playlist.paste_after @playlist.paste_before", n!("paste after / before the cursor")),
            ("@playlist.move_down @playlist.move_up", n!("move the track down / up")),
            ("@visual @visual_all", n!("select tracks · all")),
            ("", n!("VISUAL: d cut, J K move them, e play next")),
            ("@playlist.find", n!("find a track: jumps as you type")),
            ("@next_match @prev_match", n!("next / previous match")),
            ("@playlist.clear_find", n!("clear the match colors")),
        ],
    ),
    (
        n!("Playlists   1 2"),
        &[
            ("@save_playlist", n!("save over the one it came from")),
            ("@save_as", n!("save as a new one")),
            ("name*", n!("* = unsaved changes")),
            ("@manage.load", n!("Manage: load (replaces the playlist)")),
            ("@manage.append", n!("Manage: append to the playlist")),
            ("@manage.rename", n!("Manage: rename")),
            ("@manage.delete", n!("Manage: delete (asks first)")),
        ],
    ),
    (
        n!("Play next"),
        &[
            ("@play_next", n!("play a track, album, artist or playlist next")),
            ("", n!("they play before the rest goes on, then leave;")),
            ("", n!("Now Playing shows them in Up next")),
        ],
    ),
    (
        n!("Visual   v … (Tracks)"),
        &[
            ("j k", n!("move; with a range open, extend it")),
            ("Space", n!("pick / unpick a track · end the range")),
            ("v", n!("end the range · start a new one")),
            ("V", n!("select all")),
            ("i Enter", n!("edit their tags")),
            ("p", n!("add them to the playlist")),
            ("e", n!("play them next")),
            ("Esc", n!("cancel")),
        ],
    ),
    (
        n!("Tag editor   i"),
        &[
            (n!("on a track"), n!("its tags")),
            (n!("on an album"), n!("all its tracks (artist too)")),
            ("Tab ↑ ↓", n!("next / previous field")),
            ("Enter", n!("next field · save on the last")),
            ("Space", n!("toggle a checkbox")),
            ("Ctrl+s", n!("save (several: asks first)")),
            ("Ctrl+u", n!("clear (differs: on all)")),
            ("Ctrl+r", n!("undo the field")),
            ("Esc", n!("close")),
        ],
    ),
    (
        n!("Youtube   tab 3"),
        &[
            ("@youtube.filter", n!("search YouTube (Enter runs it)")),
            ("@youtube.play", n!("play the song now")),
            ("@youtube.add", n!("add it to the playlist")),
            ("@play_next", n!("play it next")),
            ("@copy_link", n!("copy its link (also in Playlist)")),
            ("@play_clipboard", n!("play the link on the clipboard")),
            ("", n!("pasting a link plays it too")),
            ("", n!("plays while it downloads (yt-dlp);")),
            ("", n!("seeking works once it's downloaded")),
            ("@focus_left @focus_right", n!("My YouTube pane · the results")),
            ("@my_youtube.open", n!("My YouTube: show the list's songs")),
            ("", n!("Enter on one plays the rest after it")),
            ("", n!("(search results: just that one)")),
            ("@my_youtube.filter", n!("My YouTube: filter your lists")),
            ("", n!("on a list's songs: filter them")),
            ("", n!("(Enter keeps it, Esc clears it)")),
            ("@my_youtube.reload", n!("My YouTube: load the lists again")),
            ("@my_youtube.next_profile", n!("My YouTube: next profile used")),
        ],
    ),
    (
        n!("YouTube   Space y …"),
        &[
            ("@youtube_search", n!("search YouTube (from any tab)")),
            ("@youtube_profile", n!("choose your profile")),
            ("@youtube_next_profile", n!("next profile used (P)")),
            ("@youtube_reload", n!("load My YouTube again")),
            ("@play_clipboard", n!("play the copied link (Ctrl+v)")),
        ],
    ),
    (
        n!("My YouTube: set it up"),
        &[
            ("1", n!("sign in to youtube.com in Firefox")),
            ("", n!("(or Chrome, Brave, Edge…)")),
            ("2", n!("Space y p: the profile picker")),
            ("", n!("(also in Settings → YouTube)")),
            ("3", n!("pick the browser profile you signed")),
            ("", n!("in with, Enter")),
            ("4", n!("3: your lists are on the left")),
            ("", n!("several accounts? one browser profile")),
            ("", n!("each; P in My YouTube switches")),
            ("", ""),
            ("Termux", n!("no browser there: use a cookies.txt")),
            ("1", n!("on a computer, add the browser add-on")),
            ("", n!("“Get cookies.txt LOCALLY”, allowed in")),
            ("", n!("private windows")),
            ("2", n!("private window: sign in to youtube.com,")),
            ("", n!("add-on → Export (youtube.com_cookies.txt)")),
            ("3", n!("close the window (don't sign out)")),
            ("4", n!("copy it to the phone; in the Profile")),
            ("", n!("picker: A cookies.txt file… (Tab")),
            ("", n!("completes the path)")),
        ],
    ),
    (
        n!("Radio   tab 2"),
        &[
            ("@radio.play", n!("play the station · again: stop")),
            ("@play_pause @stop", n!("stop / play it again")),
            ("@prev @next", n!("previous / next station")),
            ("@radio.add", n!("add a station")),
            ("@radio.edit", n!("edit its name and URL")),
            ("@radio.delete", n!("delete a station")),
            ("@radio.move_down @radio.move_up", n!("move it down / up")),
            ("@radio.record", n!("record from now · again: stop")),
            ("@radio.record_back", n!("record from minutes back")),
        ],
    ),
    (
        n!("Leader   Space …"),
        &[
            ("@save_playlist", n!("save playlist (Ctrl+s)")),
            ("@save_as", n!("save playlist as…")),
            ("@clear_playlist", n!("clear playlist")),
            ("@close_playlist", n!("close playlist (back to Untitled)")),
            ("@edit_tags", n!("edit tags")),
            ("@bulk_tags", n!("bulk edit: select tracks")),
            ("@sort_title", n!("sort albums by title")),
            ("@sort_year", n!("sort albums by year")),
            ("@next_visualizer", n!("next visualizer look")),
            ("␣ y …", n!("YouTube (see YouTube   Space y)")),
            ("@settings", n!("settings")),
        ],
    ),
    (
        n!("Search   / …"),
        &[
            (n!("words"), n!("match anywhere")),
            ("a: aa:", n!("artist · album artist")),
            ("al: t:", n!("album · title")),
            ("\"…\"", n!("exact phrase")),
            ("Enter", n!("keep the filter")),
            ("Esc", n!("clear it")),
        ],
    ),
    (
        n!("Mouse / touch"),
        &[
            (n!("tap"), n!("select, focus, press")),
            (n!("tap again"), n!("open / play the selected row")),
            (n!("tap a bar"), n!("seek · set volume")),
            (n!("tap the viz"), n!("next visualizer look")),
            (n!("wheel/swipe"), n!("scroll")),
        ],
    ),
];
/// Width of the keys column in the cheatsheet.
const HELP_KEY_WIDTH: usize = 14;

/// The open F1 cheatsheet.
#[derive(Default)]
struct Help {
    /// Scrolled down this many lines.
    top: usize,
    /// `/` filter: only rows whose keys, text or section match every word.
    filter: String,
    /// Typing the filter (keys go into it instead of scrolling).
    typing: bool,
}

/// The cheatsheet sections and rows matching `filter`, empty sections
/// dropped. Each word must appear in the row's keys, text or section name,
/// so "leader" lists the whole Leader section and "play" every play key.
fn filter_help(keymap: &keymap::Keymap, filter: &str) -> Vec<(&'static str, Vec<(String, &'static str)>)> {
    let words: Vec<String> = library::normalize(filter)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    HELP.iter()
        .map(|&(name, keys)| {
            // `@name` in the keys column: that action's keys, as changed
            // in config.toml.
            let name = i18n::tr(name);
            let rows = keys
                .iter()
                .map(|&(k, d)| {
                    let k = if k.contains('@') { keymap.expand(k, false) } else { i18n::tr(k).to_string() };
                    (k, if d.is_empty() { d } else { i18n::tr(d) })
                })
                .filter(|(k, d)| {
                    let hay = library::normalize(&format!("{name} {k} {d}"));
                    words.iter().all(|w| hay.contains(w.as_str()))
                })
                .collect::<Vec<_>>();
            (name, rows)
        })
        .filter(|(_, rows)| !rows.is_empty())
        .collect()
}

/// Lines a mouse wheel notch (or a swipe step in Termux) scrolls.
const WHEEL_ROWS: isize = 3;

/// The station playing, or tuning in.
struct Live {
    station: radio::Station,
    stream: radio::stream::Stream,
    /// Handed to the player yet (it waits for some audio to pile up).
    attached: bool,
    /// When we started tuning in.
    since: Instant,
    /// When the sound started.
    on_air: Option<Instant>,
}

/// Give up on a station that hasn't played a sound by then.
const TUNE_IN_TIMEOUT: Duration = Duration::from_secs(20);

/// A line of text being typed, with a cursor (counted in chars).
#[derive(Default)]
struct Field {
    text: String,
    cursor: usize,
}

impl Field {
    fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            cursor: text.chars().count(),
        }
    }

    /// Byte offset of char `i`, for editing the String.
    fn byte(&self, i: usize) -> usize {
        self.text.char_indices().nth(i).map_or(self.text.len(), |(b, _)| b)
    }

    /// The usual editing keys of a one-line field: letters, Backspace,
    /// Delete, the arrows, Home / End, Ctrl+a / e / u.
    fn edit(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let len = self.text.chars().count();
        match key.code {
            KeyCode::Char('u') if ctrl => *self = Field::default(),
            KeyCode::Char('a') if ctrl => self.cursor = 0,
            KeyCode::Char('e') if ctrl => self.cursor = len,
            KeyCode::Char(c) if !ctrl => self.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(len),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            _ => {}
        }
    }

    fn insert(&mut self, s: &str) {
        // A pasted line break would end up in the file; keep it one line.
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        let at = self.byte(self.cursor);
        self.text.insert_str(at, &s);
        self.cursor += s.chars().count();
    }

    fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            let at = self.byte(self.cursor);
            self.text.remove(at);
        }
    }

    fn delete(&mut self) {
        if self.cursor < self.text.chars().count() {
            let at = self.byte(self.cursor);
            self.text.remove(at);
        }
    }
}

/// The Add / Edit station dialog.
struct StationEdit {
    /// The row being edited; None when adding.
    index: Option<usize>,
    name: Field,
    url: Field,
    /// Typing into the URL (else the name).
    on_url: bool,
    /// Why the last Enter didn't save.
    error: Option<String>,
}

/// Playback speeds `[` and `]` step through.
const SPEEDS: [f32; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

/// `B`: the A-B repeat's start and end, typed.
struct AbDialog {
    a: Field,
    b: Field,
    /// Typing in B (else A).
    on_b: bool,
    error: Option<String>,
}

/// Typing a playlist's name: Save as, or Rename on the Manage tab.
struct NameDialog {
    field: Field,
    /// Renaming this saved playlist; `None` for Save as.
    rename: Option<String>,
    /// Save as a name that's taken: asking whether to replace it.
    replace: Option<String>,
    error: Option<String>,
}

/// A yes / no question about a saved playlist.
enum Confirm {
    Delete(String),
    /// Loading over a playlist with unsaved changes.
    Load(String),
    /// Closing a playlist with unsaved changes.
    Close,
}

/// VISUAL mode in the Tracks pane (`v`): tracks picked for a bulk edit
/// or to add to the playlist. Rows are indexes into `browser.tracks`, so
/// the selection goes away whenever that list changes.
#[derive(Default)]
struct Visual {
    /// Where a range started (`v`); it runs to the cursor while the
    /// cursor moves. `None`: moving doesn't select.
    anchor: Option<usize>,
    /// Rows picked one by one (Space), or ranges already closed.
    picked: BTreeSet<usize>,
}

impl Visual {
    /// Every selected row, in list order.
    fn rows(&self, cursor: usize) -> BTreeSet<usize> {
        let mut rows = self.picked.clone();
        if let Some(a) = self.anchor {
            rows.extend(a.min(cursor)..=a.max(cursor));
        }
        rows
    }

    /// Close the open range: its rows join the picked ones.
    fn commit(&mut self, cursor: usize) {
        self.picked = self.rows(cursor);
        self.anchor = None;
    }
}

/// What the desktop's media controls and Termux's notification show.
struct NowPlaying {
    /// Changes when the track (or radio song) does.
    key: String,
    title: String,
    artist: String,
    // Only MPRIS (desktop Linux) shows these; Termux's notification has
    // just the title and artist. Windows and macOS get media controls in
    // 1.0.0.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    album: String,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    secs: f64,
}

struct App {
    quit: bool,
    /// Asking "Quit while playing?" before `q` really quits.
    confirm_quit: bool,
    /// The F1 cheatsheet, when open.
    help: Option<Help>,
    /// The Settings dialog (`␣ ,`), when open.
    settings_dialog: Option<SettingsDialog>,
    /// The tag editor (`i`), when open.
    tag_edit: Option<TagEditor>,
    /// VISUAL mode in the Tracks pane (`v`).
    visual: Option<Visual>,
    /// VISUAL in the playlist: rows of `playlist.entries`. Its own, so
    /// the Tracks pane's keeps working as it did.
    pl_visual: Option<Visual>,
    /// Tracks cut with `dd` (or `d` in VISUAL), waiting for `p` / `P`.
    cut: Vec<Entry>,
    /// The playlist search (`/` in the playlist): what to look for, kept
    /// after Enter for `n` / `N`.
    pl_query: String,
    /// While typing it: the row the cursor was on, to go back to on Esc.
    pl_searching: Option<Option<usize>>,

    /// The left sidebar.
    side: Sidebar,
    /// How far the album view is scrolled, in rows.
    album_offset: usize,
    /// How far Now Playing's Up next is scrolled.
    np_offset: usize,
    /// The last frame had the whole Player on top (a tall screen), not
    /// the transport bar at the bottom.
    player_top: bool,
    /// A saved playlist's tracks, read for the sidebar's preview, and the
    /// cursor on them.
    saved_preview: Option<(String, Vec<Entry>)>,
    preview_state: TableState,
    /// `{` / `}` jumped to an album: the next frame puts it at the top.
    album_snap: bool,
    /// `f` / `F` was typed (forward / backward): the next key is the
    /// letter to jump to.
    find_letter: Option<bool>,
    /// The album view's covers.
    album_art: art::AlbumArt,

    // ── saved playlists ──
    playlists_dir: PathBuf,
    /// What the Manage tab lists.
    saved: Vec<saved::SavedList>,
    /// The saved playlist the playlist was loaded from or last saved as;
    /// `None` while it's Untitled.
    playlist_name: Option<String>,
    /// Its tracks as saved, to tell whether it has changed since.
    playlist_saved: Vec<PathBuf>,
    /// What the session files (see `session`) hold now: the playlist's
    /// paths and the rest, so they're only written when something changed.
    session_saved: SessionState,
    /// When the session was last checked for changes to write.
    session_at: Instant,
    name_dialog: Option<NameDialog>,
    confirm: Option<Confirm>,

    // ── play queue ──
    /// Tracks queued with `e`; they play before the playlist goes on.
    play_queue: Playlist,
    queue_state: TableState,
    /// While the queue plays: where playback was before it, to go back to.
    resume_from: Option<PlayFrom>,
    playing: bool,
    /// When the app started: Larry's loop counts from it.
    started: Instant,
    /// Larry blinks and smiles while music plays (Settings → General).
    larry_animation: bool,
    /// See `Settings::radio_examples`.
    radio_examples: Option<Vec<String>>,
    show_remaining: bool,
    position: f64, // seconds into current track
    playlist: Playlist,
    volume: u16,
    muted: bool,
    shuffle: bool,
    /// What shuffle has played, for Previous (see `shuffle`).
    shuffled: shuffle::Shuffle,
    /// The order tracks played from the library came in, so turning
    /// shuffle off can put the upcoming ones back in it.
    library_order: Vec<PathBuf>,
    repeat: Repeat,
    playlist_tab: usize, // 0 Playlist, 1 Manage, 2 Queue
    main_tab: usize,     // 0 Library, 1 Radio, 2 Youtube
    focus: Focus,
    playlist_state: TableState,
    saved_state: TableState,
    /// Index for `theme::get`.
    theme: usize,
    /// Which icons to draw (Settings → Theme, `i`).
    glyphs: glyphs::Mode,
    settings_files: settings::Files,
    /// Settings as last written to disk, to tell when they need saving.
    saved_settings: Settings,

    // ── library ──
    lib: Library,
    browser: Browser,
    /// Scroll position of each library pane. The selected row itself lives
    /// in `browser.sel`; these only remember how far each list is scrolled.
    pane_states: [ListState; 2],
    track_state: TableState,
    /// First scrolling column shown in the track table (see `columns`).
    track_col: usize,
    /// True while typing a search after `/`.
    searching: bool,
    /// Album art of the current track, once loaded (None if it has none).
    cover: Option<Cover>,
    /// Track the cover (or the load in progress) belongs to.
    cover_for: Option<PathBuf>,
    /// Cover being read on a background thread.
    cover_rx: Option<Receiver<(PathBuf, Option<Cover>)>>,
    /// When the current track came up, to time the title's side scroll.
    marquee_start: Instant,
    /// Playback speed (one of `SPEEDS`), kept for every track; live radio
    /// plays at 1× anyway. Shown under the sample rate.
    speed: f32,
    /// A-B repeat: A set, and B once set; between them it loops. Cleared
    /// when another track loads.
    ab: Option<(f64, Option<f64>)>,
    /// `B`: typing A and B.
    ab_dialog: Option<AbDialog>,
    /// The equalizer's curve and presets, and its dialog (`E`).
    eq: eq_dialog::Eq,
    eq_dialog: Option<eq_dialog::EqDialog>,
    /// Arrangement used for the last frame (see `Screen`).
    screen: Screen,
    /// Terminal width at the last frame.
    frame_width: u16,
    /// What the height leaves room for; see `Tier`.
    tier: Tier,
    /// The terminal's kitty graphics, for real album art; see
    /// `art::kitty_picker`.
    kitty: Option<ratatui_image::picker::Picker>,
    /// The panel that had focus when the screen got too short for it.
    hidden_focus: Option<Focus>,
    /// Where the panels went in the last frame (all but the status bar):
    /// a borderless panel leaves a free cell only toward a neighbour
    /// inside it, not at the screen's edge. See `draw_panel`.
    body: Rect,
    /// Library pane focused last (0 artist, 1 album, 2 tracks). On narrow
    /// screens it decides which panes are shown.
    last_lib_pane: usize,
    /// On short screens, whether Playlist (rather than Library) was the
    /// last of the two focused, so it's the one shown under the Player.
    last_was_playlist: bool,
    /// Keys typed so far of a multi-key command (`g…` go to, Space leader
    /// commands), waiting for the rest.
    pending: Option<keymap::Seq>,
    /// A message from startup, kept over the first scan's report.
    startup_note: Option<String>,
    /// What NORMAL mode's keys do (config.toml's [keys]).
    keys: keymap::Keymap,
    db_path: PathBuf,
    /// Folders this session scans: the saved `music_dirs`, or the ones
    /// given on the command line.
    roots: Vec<PathBuf>,
    /// Library folders as saved in the settings (Settings → General).
    music_dirs: Vec<PathBuf>,
    /// `roots` came from the command line rather than the settings.
    roots_from_cli: bool,
    /// The folders changed while a scan was running: scan again after it.
    rescan_queued: bool,
    /// When to hand freed memory back to the OS (see `memory`): set a
    /// little after a track change, once its loading is over.
    trim_at: Option<Instant>,
    /// Messages from the background scanner, while a scan is running.
    scan_rx: Option<Receiver<ScanEvent>>,
    scan_progress: Option<(usize, usize)>,
    /// One-line message shown on the right of the status bar.
    status: String,
    /// Clickable areas of the last frame, from back to front: when they
    /// overlap, the last one wins.
    hits: Vec<(Rect, Hit)>,
    /// Listens for `tuinamp ctl …` (media keys). None if it couldn't start.
    remote: Option<remote::Server>,
    /// Running in Termux: keep a media notification up to date.
    termux: bool,
    /// Track and play state the notification shows, to update it only
    /// when they change.
    notified: Option<(Option<String>, bool)>,
    /// Registered with the desktop as an MPRIS player (media keys, GNOME's
    /// media controls). None without a desktop session.
    #[cfg(target_os = "linux")]
    mpris: Option<mpris::Mpris>,
    /// What MPRIS was last told: track, loaded, playing, and the position
    /// at that moment, to notice seeks.
    #[cfg(target_os = "linux")]
    mpris_told: Option<(Option<String>, bool, bool, f64, Instant)>,

    // ── playback ──
    /// `None` if no sound output could be opened; the app still works,
    /// it just can't play.
    audio: Option<Audio>,
    /// Path of the file loaded in `audio`. Usually the playlist's current
    /// track, but not always: after adding to an empty playlist, a track is
    /// selected as current but nothing has been opened yet.
    loaded: Option<PathBuf>,
    /// Whether a play has been counted for the loaded track already.
    counted: bool,
    /// Our own connection to the library database, for saving play counts.
    db: Option<rusqlite::Connection>,
    play_from: PlayFrom,
    analyzer: Analyzer,
    /// Reused every frame for the samples read from the tap.
    samples: Vec<f32>,
    /// The visualizer's bars of the last frame, 0-100. The radio's grille
    /// lights up with them.
    viz_bars: Vec<u64>,
    /// The visualizer's look, and what it remembers between frames.
    vis: visualizer::Visualizer,

    // ── radio ──
    stations: radio::Stations,
    station_state: TableState,
    /// The Add / Edit station dialog, when open.
    station_edit: Option<StationEdit>,
    /// Asking "Delete this station?" about this row.
    confirm_delete: Option<usize>,
    /// The station on air, or tuning in.
    live: Option<Live>,

    // ── youtube ──
    yt: youtube::Youtube,
    /// The last search's results (or the open list's songs), and what
    /// was searched for. `yt_results` are the ones shown: those of
    /// `yt_all` that match `yt_filter`.
    yt_all: Vec<youtube::Song>,
    yt_results: Vec<youtube::Song>,
    /// `/` on an open list: only its songs with these words show.
    yt_filter: String,
    /// Typing a filter in the Youtube tab, and into which pane.
    yt_filtering: Option<YtFilter>,
    yt_state: TableState,
    yt_query: String,
    /// Typing a search in the Youtube tab, and what's typed so far.
    yt_typing: bool,
    yt_input: String,
    /// A search is on its way.
    yt_searching: bool,
    /// A link being looked up (its `yt_query`): play it once it's found.
    yt_play_found: Option<String>,
    /// The YouTube song loaded while it downloads: `load_current` found it
    /// wasn't on disk yet. Once it's downloaded it keeps streaming to the
    /// end; a seek reopens it as a file.
    yt_stream: Option<YtStream>,
    /// The stream played before it, kept until the next one starts, so a
    /// fade out (crossfade, stop) can finish: dropping a stream silences it.
    yt_prev: Option<radio::stream::Stream>,
    /// While the radio is what the player shows: its station, kept after
    /// stopping so `c` can tune in again. Cleared when a track plays.
    radio_resume: Option<radio::Station>,
    /// Where the dial's needle is drawn; slides to the station's spot.
    needle: f32,
    /// Set while drawing: something on screen moves by itself (a title
    /// sliding sideways, spectrum bars falling, the radio's needle), so
    /// the next frame is needed even if nothing else happens.
    animating: bool,
    record_back_minutes: u32,
    record_dir: Option<PathBuf>,
    /// Fade out on pause / stop, and crossfade between tracks, in tenths
    /// of a second (Settings → General).
    fade_out: u16,
    crossfade: u16,
    /// Days unplayed before a cached YouTube song goes (0: never).
    yt_clean_days: u32,
    /// How yt-dlp signs in for My YouTube (empty: no profile), and how
    /// it's shown ("Firefox · default-release").
    yt_profile: String,
    yt_profile_label: String,
    /// Profiles used before, most recent first, for `P`.
    yt_recent: Vec<String>,
    /// My YouTube: the fixed lists, then your playlists once they're in.
    /// `yt_lists` are the ones shown: those matching `yt_lists_filter`.
    yt_lists_all: Vec<youtube::List>,
    yt_lists: Vec<youtube::List>,
    yt_lists_filter: String,
    yt_lists_state: TableState,
    /// Your playlists were asked for (with this profile), are on their
    /// way, or couldn't be had.
    yt_lists_asked: bool,
    yt_lists_loading: bool,
    yt_lists_error: Option<String>,
    /// In the Youtube tab, focus is on My YouTube rather than the results.
    yt_side: bool,
    /// The results are one of your lists (its id), not a search.
    yt_open: Option<String>,
    /// Why the last search or list didn't come, shown in place of results.
    yt_failed: Option<String>,
    /// The crossfade into the next track has started for the loaded one.
    crossfading: bool,

    // ── seek-bar waveform ──
    /// The waveform shown, and the track it belongs to.
    waveform: Option<(PathBuf, waveform::Waveform)>,
    /// One being computed in the background, for that track.
    wave_job: Option<(PathBuf, Receiver<Result<waveform::Waveform, String>>)>,
    /// Track whose waveform couldn't be made; it keeps the plain bar.
    wave_failed: Option<PathBuf>,
}

impl App {
    fn new(
        db_path: PathBuf,
        roots: Vec<PathBuf>,
        roots_from_cli: bool,
        mut settings: Settings,
        settings_files: settings::Files,
        keys: keymap::Keymap,
    ) -> Self {
        // Load the cached library from SQLite: instant, no files are opened.
        // Then rescan in the background to pick up changes since last time.
        let (db, tracks, mut status) = match library::db::open(&db_path) {
            Ok(c) => match library::db::load_all(&c) {
                Ok(t) => (Some(c), t, String::new()),
                Err(e) => (Some(c), Vec::new(), t!("Library DB error: {e}", e = e)),
            },
            Err(e) => (None, Vec::new(), t!("Library DB error: {e}", e = e)),
        };
        let volume = settings.volume;
        let audio = match Audio::new() {
            Ok(a) => {
                a.set_volume(volume);
                a.set_eq(settings.eq_on, &settings.eq_curve);
                Some(a)
            }
            Err(e) => {
                status = t!("No sound output: {e}", e = e);
                None
            }
        };
        let lib = Library::new(tracks);
        let mut browser = Browser::new();
        browser.mode = settings.artist_mode;
        browser.album_sort = settings.album_sort;
        browser.track_sort = settings.track_sort;
        browser.track_desc = settings.track_desc;
        browser.rebuild(&lib);
        let scan_rx = Some(scan::spawn(db_path.clone(), roots.clone(), lib.len()));
        let music_dirs = settings.music_dirs.clone();
        let (stations, offered) = radio::Stations::load(
            settings_files.config_dir().join("stations.conf"),
            settings.radio_examples.as_deref(),
        );
        if settings.radio_examples.as_ref() != Some(&offered) {
            // Kept right away: a station added now and deleted before any
            // other setting changes mustn't come back next time.
            settings.radio_examples = Some(offered);
            let _ = settings.save(&settings_files);
        }
        let radio_examples = settings.radio_examples.clone();
        let station_state =
            TableState::default().with_selected((!stations.list.is_empty()).then_some(0));
        // A bare `firefox` from before the picker: pin it to a profile (see
        // `youtube::pin_profile`). Saved with the next settings change.
        let browser_profiles = youtube::browser_profiles();
        let yt_profile = youtube::pin_profile(&settings.yt_profile, &browser_profiles);
        let eq = eq_dialog::Eq {
            on: settings.eq_on,
            curve: settings.eq_curve,
            preset: settings.eq_preset.clone(),
            presets: settings.eq_presets.clone(),
        };
        let larry_animation = settings.larry_animation;
        Self {
            larry_animation,
            radio_examples,
            eq,
            record_back_minutes: settings.record_back_minutes,
            record_dir: settings.record_dir.clone(),
            fade_out: settings.fade_out,
            crossfade: settings.crossfade,
            yt_clean_days: settings.yt_clean_days,
            yt_profile_label: youtube::profile_label(&yt_profile, &browser_profiles),
            yt_lists_all: if yt_profile.is_empty() { Vec::new() } else { youtube::fixed_lists() },
            yt_lists: if yt_profile.is_empty() { Vec::new() } else { youtube::fixed_lists() },
            yt_lists_filter: String::new(),
            yt_profile,
            yt_recent: settings.yt_recent.clone(),
            yt_lists_state: TableState::default().with_selected(Some(0)),
            yt_lists_asked: false,
            yt_lists_loading: false,
            yt_lists_error: None,
            yt_side: false,
            yt_open: None,
            yt_failed: None,
            crossfading: false,
            stations,
            station_state,
            station_edit: None,
            confirm_delete: None,
            live: None,
            yt: youtube::Youtube::new(),
            yt_all: Vec::new(),
            yt_results: Vec::new(),
            yt_filter: String::new(),
            yt_filtering: None,
            yt_state: TableState::default(),
            yt_query: String::new(),
            yt_typing: false,
            yt_input: String::new(),
            yt_searching: false,
            yt_play_found: None,
            yt_stream: None,
            yt_prev: None,
            radio_resume: None,
            needle: 0.0,
            animating: false,
            viz_bars: Vec::new(),
            vis: visualizer::Visualizer::new(settings.visualizer),
            waveform: None,
            wave_job: None,
            wave_failed: None,
            quit: false,
            confirm_quit: false,
            playing: false,
            show_remaining: settings.show_remaining,
            position: 0.0,
            playlist: Playlist::default(),
            volume,
            muted: false,
            shuffle: settings.shuffle,
            shuffled: shuffle::Shuffle::new(),
            library_order: Vec::new(),
            repeat: settings.repeat,
            playlist_tab: 0,
            main_tab: 0,
            focus: Focus::Library(0),
            playlist_state: TableState::default(),
            saved_state: TableState::default().with_selected(Some(0)),
            theme: settings.theme,
            glyphs: settings.glyphs,
            settings_files,
            saved_settings: settings,
            lib,
            browser,
            pane_states: Default::default(),
            track_state: TableState::default(),
            track_col: 0,
            searching: false,
            pending: None,
            startup_note: None,
            keys,
            hits: Vec::new(),
            help: None,
            settings_dialog: None,
            tag_edit: None,
            visual: None,
            pl_visual: None,
            cut: Vec::new(),
            pl_query: String::new(),
            pl_searching: None,
            side: Sidebar::new(),
            album_offset: 0,
            np_offset: 0,
            player_top: false,
            saved_preview: None,
            preview_state: TableState::default(),
            album_snap: false,
            find_letter: None,
            album_art: art::AlbumArt::new(),
            playlists_dir: saved::default_dir(&db_path),
            saved: saved::list(&saved::default_dir(&db_path)),
            playlist_name: None,
            playlist_saved: Vec::new(),
            session_saved: Default::default(),
            session_at: Instant::now(),
            name_dialog: None,
            confirm: None,
            play_queue: Playlist::default(),
            queue_state: TableState::default(),
            resume_from: None,
            remote: None,
            termux: remote::in_termux(),
            notified: None,
            #[cfg(target_os = "linux")]
            mpris: None,
            #[cfg(target_os = "linux")]
            mpris_told: None,
            cover: None,
            cover_for: None,
            cover_rx: None,
            marquee_start: Instant::now(),
            started: Instant::now(),
            speed: 1.0,
            ab: None,
            ab_dialog: None,
            eq_dialog: None,
            screen: Screen::Wide,
            frame_width: 0,
            tier: Tier::Full,
            kitty: None,
            hidden_focus: None,
            body: Rect::default(),
            last_lib_pane: 0,
            last_was_playlist: false,
            db_path,
            roots,
            music_dirs,
            roots_from_cli,
            rescan_queued: false,
            trim_at: None,
            scan_rx,
            scan_progress: Some((0, 0)),
            status,
            audio,
            loaded: None,
            counted: false,
            db,
            play_from: PlayFrom::Playlist,
            analyzer: Analyzer::new(),
            samples: Vec::new(),
        }
    }

    /// The current theme. `'static` because themes live for the whole
    /// program (see `theme::get`), so this borrow never ends.
    fn t(&self) -> &'static Theme {
        theme::get(self.theme)
    }

    /// The icons in use. `'static` like `t()`.
    fn g(&self) -> &'static Glyphs {
        self.glyphs.glyphs()
    }

    fn settings(&self) -> Settings {
        Settings {
            music_dirs: self.music_dirs.clone(),
            theme: self.theme,
            album_sort: self.browser.album_sort,
            track_sort: self.browser.track_sort,
            track_desc: self.browser.track_desc,
            artist_mode: self.browser.mode,
            volume: self.volume,
            shuffle: self.shuffle,
            repeat: self.repeat,
            show_remaining: self.show_remaining,
            record_back_minutes: self.record_back_minutes,
            record_dir: self.record_dir.clone(),
            fade_out: self.fade_out,
            crossfade: self.crossfade,
            yt_clean_days: self.yt_clean_days,
            yt_profile: self.yt_profile.clone(),
            yt_recent: self.yt_recent.clone(),
            visualizer: self.vis.mode,
            glyphs: self.glyphs,
            language: i18n::current(),
            eq_on: self.eq.on,
            eq_curve: self.eq.curve,
            eq_preset: self.eq.preset.clone(),
            eq_presets: self.eq.presets.clone(),
            larry_animation: self.larry_animation,
            radio_examples: self.radio_examples.clone(),
        }
    }

    /// Write the settings file if anything in it changed since last time.
    fn save_settings(&mut self) {
        let now = self.settings();
        if now == self.saved_settings {
            return;
        }
        match now.save(&self.settings_files) {
            Ok(()) => self.saved_settings = now,
            Err(e) => self.status = t!("Couldn't save settings: {e}", e = e),
        }
    }

    /// Where the session files go: next to the library database.
    fn session_dir(&self) -> PathBuf {
        self.db_path.parent().map_or_else(|| PathBuf::from("."), PathBuf::from)
    }

    /// The session as it is now.
    fn session(&self) -> session::Session {
        let loaded = |e: Option<&Entry>| e.is_some_and(|e| Some(&e.path) == self.loaded.as_ref());
        // The position only means something if the playlist's track (or
        // the queued one playing) is the one in the player, not one
        // played from the library, say.
        let from_queue = self.queue_playing() && loaded(self.play_queue.entries.first());
        let in_player = from_queue || (!self.queue_playing() && loaded(self.playlist.current_entry()));
        session::Session {
            playlist_name: self.playlist_name.clone(),
            current: self.playlist.current,
            position: if in_player { self.position } else { 0.0 },
            from_queue,
        }
    }

    /// Everything the session files hold, to tell when they need writing.
    fn session_now(&self) -> SessionState {
        let paths = |p: &Playlist| p.entries.iter().map(|e| e.path.clone()).collect();
        (paths(&self.playlist), paths(&self.play_queue), self.session())
    }

    /// Write the session files if anything in them changed.
    fn save_session(&mut self) {
        self.session_at = Instant::now();
        let now = self.session_now();
        if now == self.session_saved {
            return;
        }
        let playlist = (now.0 != self.session_saved.0).then_some(self.playlist.entries.as_slice());
        let queue = (now.1 != self.session_saved.1).then_some(self.play_queue.entries.as_slice());
        match session::save(&self.session_dir(), &now.2, playlist, queue) {
            Ok(()) => self.session_saved = now,
            Err(e) => self.status = t!("Couldn't save the session: {e}", e = e),
        }
    }

    /// At startup: bring back the playlist and the queue as they were
    /// when tuinamp quit, with the track loaded at the same spot, paused.
    fn restore_session(&mut self) {
        let dir = self.session_dir();
        let s = session::load(&dir);
        let mut missing = 0;
        // No files yet (first run) is just an empty playlist and queue.
        if let Ok((entries, m)) = self.read_saved(&session::tracks_path(&dir)) {
            self.playlist.add(entries);
            missing += m;
        }
        if let Ok((entries, m)) = self.read_saved(&session::queue_path(&dir)) {
            self.play_queue.add(entries);
            // `add` marks the first one current; in the queue only the
            // one playing from it is.
            self.play_queue.current = None;
            self.queue_state.select((!self.play_queue.is_empty()).then_some(0));
            missing += m;
        }
        // Still "from" its saved playlist, if that's still there. Its file
        // is what unsaved changes (the `*`) are measured against.
        if let Some(name) = s.playlist_name
            && let Ok(items) = saved::read(&saved::file_for(&self.playlists_dir, &name))
        {
            self.playlist_name = Some(name);
            self.playlist_saved = items.into_iter().map(|i| i.path).collect();
        }
        if let Some(c) = s.current.filter(|&c| c < self.playlist.len()) {
            self.playlist.current = Some(c);
        }
        self.playlist_state.select(self.playlist.current);
        // A queued track was playing: it's the one loaded again, and the
        // playlist takes over after it, as it would have.
        if s.from_queue && !self.play_queue.is_empty() {
            self.play_queue.current = Some(0);
            self.play_from = PlayFrom::Queue;
            self.resume_from = Some(PlayFrom::Playlist);
        }
        self.clean_yt_cache();
        if self.load_current(false)
            && s.position > 0.0
            && let Some(audio) = &self.audio
            && audio.seek(s.position).is_ok()
        {
            self.position = s.position;
        }
        if missing > 0 {
            self.status = if missing == 1 {
                t!("A track in the playlist or queue can't be found").to_string()
            } else {
                t!("{missing} tracks in the playlist or queue can't be found", missing = missing)
            };
        }
        // What's on disk now, so the first check doesn't rewrite it.
        self.session_saved = self.session_now();
    }

    fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        match remote::Server::start() {
            Ok(server) => {
                self.remote = Some(server);
                // Only the first tuinamp registers, so media keys go to it.
                #[cfg(target_os = "linux")]
                {
                    self.mpris = mpris::Mpris::start();
                }
            }
            Err(e) => self.status = t!("Media keys off: {e}", e = e),
        }
        // Keys, media keys and background work are looked at every tick,
        // but the screen is only drawn when something may have changed:
        // a key (or mouse, paste, resize), a command, background work
        // underway or just finished, or something on it that moves (see
        // `animating`). Paused with nothing going on, that's once a second.
        let mut dirty = true;
        let mut was_busy = false;
        let mut drawn_at = Instant::now();
        while !self.quit {
            if dirty || self.animating || drawn_at.elapsed() >= IDLE_REDRAW {
                terminal.draw(|f| self.draw(f))?;
                drawn_at = Instant::now();
            }
            // Wait for a key, but at most one tick, so the animation keeps going.
            dirty = event::poll(TICK)?;
            if dirty {
                match event::read()? {
                    Event::Key(key) if key.kind == KeyEventKind::Press => self.on_key(key),
                    Event::Mouse(m) => self.on_mouse(m),
                    Event::Paste(text) => self.on_paste(&text),
                    _ => {}
                }
                self.save_settings();
            }
            // Once more after the work ends, to show how it ended.
            let busy = self.busy();
            dirty |= busy || was_busy;
            was_busy = busy;
            dirty |= self.poll_remote();
            self.poll_scan();
            self.tick_playback();
            self.tick_radio();
            dirty |= self.poll_youtube();
            self.sync_cover();
            dirty |= self.album_art.poll();
            self.sync_waveform();
            self.poll_tag_save();
            self.sync_notification();
            self.trim_memory();
            #[cfg(target_os = "linux")]
            self.sync_mpris();
            // Every few seconds too, not just on quit: closing the
            // terminal window kills tuinamp without letting it finish.
            if self.session_at.elapsed() >= SESSION_EVERY {
                self.save_session();
            }
        }
        // Finishes a recording's file.
        self.stop_radio();
        self.save_session();
        if self.termux && self.notified.is_some() {
            remote::remove_notification();
        }
        Ok(())
    }

    /// Carry out what `tuinamp ctl` and the desktop (media keys) asked for.
    /// Background work whose progress or result shows on screen, or
    /// playback, whose position does.
    fn busy(&self) -> bool {
        self.playing
            || self.scan_rx.is_some()
            || self.cover_rx.is_some()
            || self.album_art.busy()
            || self.wave_job.is_some()
            || self.live.is_some()
            || self.yt_stream.is_some()
            || self.yt_searching
            || self.yt.busy()
            || self.tag_edit.is_some()
    }

    /// Returns whether there were any commands.
    fn poll_remote(&mut self) -> bool {
        let cmds = self.remote.as_ref().map(|s| s.poll()).unwrap_or_default();
        #[cfg(target_os = "linux")]
        let cmds = {
            let mut cmds = cmds;
            if let Some(m) = &self.mpris {
                cmds.extend(m.poll());
            }
            cmds
        };
        let any = !cmds.is_empty();
        for cmd in cmds {
            self.run_cmd(cmd);
        }
        any
    }

    fn run_cmd(&mut self, cmd: remote::Cmd) {
        use remote::Cmd;
        match cmd {
            Cmd::PlayPause => self.toggle_play(),
            Cmd::Play if !self.playing => self.toggle_play(),
            Cmd::Pause if self.playing => self.toggle_play(),
            Cmd::Play | Cmd::Pause => {}
            Cmd::Stop => self.stop(),
            Cmd::Next => self.step(true),
            Cmd::Prev => self.step(false),
            Cmd::SeekBy(secs) => self.seek_by(secs),
            Cmd::SeekTo(secs) => self.seek_by(secs - self.position),
            Cmd::Volume(v) => {
                self.volume = v.min(100);
                self.muted = false;
                self.apply_volume();
            }
            Cmd::Quit => self.quit = true,
        }
    }

    /// Keep the desktop's media controls showing the current track and
    /// play state. Also resent after a seek, so its progress bar follows.
    #[cfg(target_os = "linux")]
    fn sync_mpris(&mut self) {
        // Taken out while we look at the queue (which borrows `self`),
        // and put back at the end.
        let Some(mut m) = self.mpris.take() else {
            return;
        };
        let now = self.now_playing();
        let key = now.as_ref().map(|n| n.key.clone());
        let loaded = self.loaded.is_some() || self.live.is_some();
        // The radio has no position to follow.
        let live = self.live.is_some();
        let fresh = self.mpris_told.as_ref().is_some_and(|(k, l, playing, pos, at)| {
            let expected = if *playing {
                pos + at.elapsed().as_secs_f64()
            } else {
                *pos
            };
            *k == key
                && *l == loaded
                && *playing == self.playing
                && (live || (self.position - expected).abs() < 2.0)
        });
        if !fresh {
            let track = now.as_ref().map(|n| mpris::Track {
                title: &n.title,
                artist: &n.artist,
                album: &n.album,
                secs: n.secs,
            });
            m.update(track, loaded, self.playing, self.position);
            self.mpris_told = Some((key, loaded, self.playing, self.position, Instant::now()));
        }
        self.mpris = Some(m);
    }

    /// In Termux, keep the media notification showing the current track,
    /// with a play or pause button to match.
    fn sync_notification(&mut self) {
        if !self.termux {
            return;
        }
        let np = self.now_playing();
        let now = (np.as_ref().map(|n| n.key.clone()), self.playing);
        if self.notified.as_ref() == Some(&now) {
            return;
        }
        match np {
            Some(n) => remote::notify(&n.title, &n.artist, self.playing),
            None => remote::notify("TUInamp Jukebox", t!("Nothing loaded"), false),
        }
        self.notified = Some(now);
    }

    /// The radio's song (or the station), else the queue's current track.
    fn now_playing(&self) -> Option<NowPlaying> {
        if let Some(st) = &self.radio_resume {
            let song = self.live.as_ref().and_then(|l| l.stream.title());
            return Some(NowPlaying {
                key: format!("{}\n{}", st.url, song.as_deref().unwrap_or("")),
                title: song.unwrap_or_else(|| st.name.clone()),
                artist: st.name.clone(),
                album: t!("Radio").into(),
                secs: 0.0,
            });
        }
        let e = self.queue().current_entry()?;
        Some(NowPlaying {
            key: e.path.display().to_string(),
            title: e.title.clone(),
            artist: e.artist.clone(),
            album: e.album.clone(),
            secs: e.secs(),
        })
    }

    /// Keep the seek bar's waveform for the current track: from the cache
    /// if it's there, else computed in the background. One at a time, so
    /// skipping through tracks quickly doesn't start a pile of decoders;
    /// a finished one is cached even if the track has changed meanwhile.
    fn sync_waveform(&mut self) {
        let current = match self.radio_resume {
            Some(_) => None,
            None => self.queue().current_entry().map(|e| e.path.clone()),
        };
        if let Some((path, rx)) = &self.wave_job {
            match rx.try_recv() {
                Ok(result) => {
                    let path = path.clone();
                    self.wave_job = None;
                    match result {
                        Ok(w) => {
                            if let (Some(db), Some((mtime, size))) = (&self.db, fingerprint(&path)) {
                                let _ = library::db::save_waveform(db, &path, mtime, size, &w.to_bytes());
                            }
                            if Some(&path) == current.as_ref() {
                                self.waveform = Some((path, w));
                            }
                        }
                        Err(_) => self.wave_failed = Some(path),
                    }
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.wave_job = None,
            }
        }
        let Some(path) = current else { return };
        let shown = self.waveform.as_ref().is_some_and(|(p, _)| *p == path);
        if shown || self.wave_failed.as_ref() == Some(&path) {
            return;
        }
        let cached = self.db.as_ref().zip(fingerprint(&path)).and_then(|(db, (mtime, size))| {
            library::db::load_waveform(db, &path, mtime, size)
        });
        match cached.as_deref().and_then(waveform::Waveform::from_bytes) {
            Some(w) => self.waveform = Some((path, w)),
            None => self.wave_job = Some((path.clone(), waveform::spawn(path))),
        }
    }

    /// Give freed memory back once a track change has settled, and not
    /// while its cover or waveform is still being worked on.
    fn trim_memory(&mut self) {
        let busy = self.cover_rx.is_some() || self.wave_job.is_some() || self.scan_rx.is_some();
        if busy || self.trim_at.is_none_or(|t| Instant::now() < t) {
            return;
        }
        self.trim_at = None;
        memory::trim();
    }

    /// When the current track changes, start reading its cover (and restart
    /// the title's side scroll); pick up a cover that has finished loading.
    fn sync_cover(&mut self) {
        let current = self.queue().current_entry().map(|e| e.path.clone());
        if current != self.cover_for {
            self.cover = None;
            self.cover_rx = current.clone().map(art::spawn_load);
            self.cover_for = current;
            self.marquee_start = Instant::now();
            self.trim_at = Some(Instant::now() + TRIM_AFTER);
        }
        if let Some(rx) = &self.cover_rx {
            match rx.try_recv() {
                Ok((path, cover)) => {
                    if Some(&path) == self.cover_for.as_ref() {
                        self.cover = cover;
                    }
                    self.cover_rx = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.cover_rx = None,
            }
        }
    }

    // ───────────────────────────── playback ─────────────────────────────

    /// Called every frame: read the position from the audio thread, count
    /// plays, and move on when a track ends.
    fn tick_playback(&mut self) {
        let Some(audio) = &self.audio else { return };
        audio.tick();
        if self.loaded.is_none() {
            return;
        }
        self.position = audio.position();
        let finished = audio.finished();
        self.maybe_count_play();
        if self.playing
            && let Some((a, Some(b))) = self.ab
            && self.position >= b
        {
            match self.seek_to(a) {
                Ok(()) => self.position = a,
                Err(e) => self.status = t!("A-B repeat: {e}", e = e),
            }
            return;
        }
        if self.playing && finished {
            self.track_ended();
        } else if self.playing && self.crossfade_due() {
            // The next track starts now, fading in, while this one fades
            // out over what's left of it.
            self.crossfading = true;
            let len = self.queue().current_entry().map_or(0.0, Entry::secs);
            let left = (len - self.position).max(0.1) as f32;
            if let Some(a) = &self.audio {
                a.crossfade(left, self.crossfade as f32 / 10.0);
            }
            self.track_ended();
        }
    }

    /// Time to start crossfading into the next track: crossfade is on,
    /// the track is within that much of its end, and something follows it.
    fn crossfade_due(&self) -> bool {
        // Looping A-B: it's not ending.
        let looping = matches!(self.ab, Some((_, Some(_))));
        if self.crossfade == 0 || self.crossfading || self.live.is_some() || looping {
            return false;
        }
        let secs = self.crossfade as f64 / 10.0;
        let len = self.queue().current_entry().map_or(0.0, Entry::secs);
        // Too short to fade over (or the length isn't known).
        if len <= secs * 2.0 {
            return false;
        }
        len - self.position <= secs && !self.stops_after_this()
    }

    /// Whether playback stops when the loaded track ends (rather than
    /// going on to another one), following `track_ended`.
    fn stops_after_this(&self) -> bool {
        if self.repeat == Repeat::Single {
            return false;
        }
        let from = match &self.play_from {
            // More queued after this one.
            PlayFrom::Queue if self.play_queue.len() > 1 => return false,
            // The queue runs out: what it interrupted decides (`leave_queue`).
            PlayFrom::Queue => self.resume_from.as_ref().unwrap_or(&PlayFrom::Playlist),
            _ if !self.play_queue.is_empty() => return false,
            from => from,
        };
        let list = match from {
            PlayFrom::Playlist | PlayFrom::Queue => &self.playlist,
            PlayFrom::Library(q) => q,
        };
        let at_end = if self.shuffle && matches!(from, PlayFrom::Playlist) {
            self.shuffled.done(&self.playlist.entries)
        } else {
            list.current == Some(list.len().saturating_sub(1))
        };
        list.is_empty() || (self.repeat == Repeat::Off && at_end)
    }

    /// Fade out on pause and stop, in seconds.
    fn fade_secs(&self) -> f32 {
        self.fade_out as f32 / 10.0
    }

    /// The list playback is going through: the playlist, or what was
    /// queued from the library.
    fn queue(&self) -> &Playlist {
        match &self.play_from {
            PlayFrom::Playlist => &self.playlist,
            PlayFrom::Library(q) => q,
            PlayFrom::Queue => &self.play_queue,
        }
    }

    fn queue_mut(&mut self) -> &mut Playlist {
        match &mut self.play_from {
            PlayFrom::Playlist => &mut self.playlist,
            PlayFrom::Library(q) => q,
            PlayFrom::Queue => &mut self.play_queue,
        }
    }

    /// Open the queue's current track, and start it if `start`.
    /// Returns false (and says why in the status bar) if it can't be played.
    fn load_current(&mut self, start: bool) -> bool {
        // A track takes over from the radio.
        self.end_radio();
        self.position = 0.0;
        self.ab = None;
        self.counted = false;
        self.crossfading = false;
        self.loaded = None;
        self.playing = false;
        if let PlayFrom::Playlist = self.play_from {
            self.playlist_state.select(self.playlist.current);
        }
        let entry = match &self.play_from {
            PlayFrom::Playlist => self.playlist.current_entry(),
            PlayFrom::Library(q) => q.current_entry(),
            PlayFrom::Queue => self.play_queue.current_entry(),
        };
        let Some(entry) = entry else {
            return false;
        };
        // Played now, as far as cleaning up the cache goes.
        youtube::touch(&entry.path, &entry.title, &entry.artist);
        // The next one, if it's a YouTube song, downloads meanwhile, so it
        // starts right away (and can crossfade) when this one ends. Only
        // when the next one is the entry after this: not when shuffle
        // picks it, repeat plays this one again, or queued songs (already
        // downloading since they were queued) come first.
        let q = self.queue();
        let in_order = !self.shuffling()
            && self.repeat != Repeat::Single
            && (self.queue_playing() || self.play_queue.is_empty());
        if in_order
            && let Some(next) = q.current.and_then(|c| q.entries.get(c + 1))
            && let Some(id) = youtube::id_of(&next.path)
        {
            let id = id.to_string();
            self.yt.fetch(&id);
        }
        if let Some(old) = self.yt_stream.take() {
            self.yt_prev = Some(old.stream);
        }
        // A YouTube song that isn't downloaded yet: play it as it
        // downloads. `poll_youtube` hands it to the player once a bit of
        // it is in.
        if let Some(id) = youtube::id_of(&entry.path)
            && !entry.path.exists()
        {
            let (path, title) = (entry.path.clone(), entry.title.clone());
            let id = id.to_string();
            if let Some(reader) = self.yt.stream(&id) {
                self.yt_stream = Some(YtStream {
                    path,
                    stream: radio::stream::Stream::from_reader(reader, "audio/mp4"),
                    start,
                    attached: false,
                });
                self.status = t!("Loading “{title}” from YouTube…", title = title);
                return true;
            }
        }
        // Shuffle remembers what played, for Previous.
        if self.shuffle && matches!(self.play_from, PlayFrom::Playlist) {
            self.shuffled.record(&entry.path);
        }
        let Some(audio) = &self.audio else {
            self.status = t!("No sound output").into();
            return false;
        };
        match audio.load(&entry.path) {
            Ok(()) => {
                if start {
                    audio.play();
                }
                self.playing = start;
                self.loaded = Some(entry.path.clone());
                true
            }
            Err(e) => {
                self.status = t!("Can't play “{title}”: {e}", title = entry.title, e = e);
                false
            }
        }
    }

    /// Next / previous track, keeping playing if we were. Files that can't
    /// be played (missing, or a format we can't decode) are skipped, going
    /// at most once around the list.
    fn step(&mut self, forward: bool) {
        if self.radio_resume.is_some() {
            return self.step_station(forward);
        }
        let start = self.playing || self.yt_stream.as_ref().is_some_and(|y| !y.attached && y.start);
        // Queued tracks go first. Back stays with the queued track
        // (from its start): the queue has nothing behind it.
        if matches!(self.play_from, PlayFrom::Queue) {
            if !forward {
                self.load_current(start);
                return;
            }
            // Done with this one: it leaves the queue.
            if !self.play_queue.is_empty() {
                self.play_queue.entries.remove(0);
            }
            return self.play_queued_first(start);
        }
        if forward && !self.play_queue.is_empty() {
            self.resume_from = Some(std::mem::replace(&mut self.play_from, PlayFrom::Queue));
            return self.play_queued_first(start);
        }
        let tries = if self.audio.is_some() {
            self.queue().len()
        } else {
            1 // can't open anything anyway; just move the marker
        };
        for _ in 0..tries {
            if !self.advance(forward) {
                // Shuffle back at the first track it played: nothing
                // before it, so that one starts over.
                self.load_current(start);
                return;
            }
            if self.load_current(start) {
                return;
            }
        }
    }

    /// Move the marker of the list that's playing to the next / previous
    /// track: in order, wrapping around, or (shuffling the playlist)
    /// wherever shuffle says. False when shuffle has nothing before.
    fn advance(&mut self, forward: bool) -> bool {
        if self.shuffling() {
            let entries = &self.playlist.entries;
            let pick = if forward { self.shuffled.next(entries) } else { self.shuffled.prev(entries) };
            let moved = pick.is_some();
            if pick.is_some() {
                self.playlist.current = pick;
            }
            return moved;
        }
        if forward {
            self.queue_mut().next();
        } else {
            self.queue_mut().prev();
        }
        true
    }

    /// Shuffle is on and the playlist is what's playing. (What's played
    /// from the library shuffles by reordering its snapshot instead, see
    /// `mix_library`; the queue never shuffles.)
    fn shuffling(&self) -> bool {
        self.shuffle && matches!(self.play_from, PlayFrom::Playlist)
    }

    /// On the last track of the list that's playing, where it stops
    /// without repeat. Shuffling: once every track has played.
    fn at_end(&self) -> bool {
        if self.shuffling() {
            return self.shuffled.done(&self.playlist.entries);
        }
        let q = self.queue();
        q.current == Some(q.len().saturating_sub(1))
    }

    /// `s` / the shuffle button. Each time it's turned on, a new round
    /// starts from the track that's on now.
    fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.shuffled.reset();
        if self.shuffling()
            && let Some(e) = self.playlist.current_entry()
        {
            self.shuffled.record(&e.path);
        }
        self.mix_library();
    }

    /// Playing from the library (or about to go back to it after the
    /// queue): the tracks after the current one are put in a random order
    /// with shuffle on, or back in the order they came in with it off.
    /// What already played stays where it is, so Previous still walks back
    /// through it.
    fn mix_library(&mut self) {
        let q = match (&mut self.play_from, &mut self.resume_from) {
            (PlayFrom::Library(q), _) | (PlayFrom::Queue, Some(PlayFrom::Library(q))) => q,
            _ => return,
        };
        let from = q.current.map_or(0, |c| c + 1).min(q.entries.len());
        let upcoming = &mut q.entries[from..];
        if self.shuffle {
            self.shuffled.mix(upcoming);
        } else {
            let order = &self.library_order;
            upcoming.sort_by_key(|e| order.iter().position(|p| p == &e.path).unwrap_or(usize::MAX));
        }
    }

    /// Play the queue's first track; files that can't be played are
    /// dropped. With the queue empty, go back to where playback was.
    fn play_queued_first(&mut self, start: bool) {
        while !self.play_queue.is_empty() {
            self.play_queue.current = Some(0);
            if self.load_current(start) {
                return;
            }
            self.play_queue.entries.remove(0);
        }
        self.play_queue.current = None;
        self.leave_queue(start);
    }

    /// The queue ran out: back to the playlist (or the library), on the
    /// track after the one the queue interrupted.
    fn leave_queue(&mut self, start: bool) {
        self.play_from = self.resume_from.take().unwrap_or(PlayFrom::Playlist);
        if self.queue().is_empty() || (self.at_end() && self.repeat == Repeat::Off) {
            // Nothing after it: the end, like the end of the playlist.
            self.stop();
            return;
        }
        // `step` takes "keep playing" from `playing`.
        self.playing = start;
        self.step(true);
    }

    /// The loaded track played to the end. What's next depends on repeat.
    fn track_ended(&mut self) {
        // Something queued (or a queued track just ended): the queue
        // decides, whatever repeat says about the playlist.
        if self.repeat != Repeat::Single
            && (matches!(self.play_from, PlayFrom::Queue) || !self.play_queue.is_empty())
        {
            return self.step(true);
        }
        let last = self.at_end();
        match self.repeat {
            Repeat::Single => {
                self.load_current(true);
            }
            Repeat::Off if last => self.stop(),
            Repeat::Off | Repeat::Playlist => self.step(true),
        }
    }

    fn stop(&mut self) {
        if self.live.is_some() {
            self.stop_radio();
            return;
        }
        if let Some(a) = &self.audio {
            a.stop(self.fade_secs());
        }
        // The download goes on, into the cache.
        if let Some(old) = self.yt_stream.take() {
            self.yt_prev = Some(old.stream);
        }
        self.loaded = None;
        self.playing = false;
        self.position = 0.0;
    }

    fn toggle_play(&mut self) {
        // The radio can't pause (it's live), so it stops, and plays again.
        if self.live.is_some() {
            self.stop_radio();
            return;
        }
        if let Some(st) = self.radio_resume.clone() {
            return self.play_station(st);
        }
        // Still loading: whether it starts once enough is in.
        if let Some(y) = &mut self.yt_stream
            && !y.attached
        {
            y.start = !y.start;
            self.status = if y.start { t!("Plays once it's loaded") } else { t!("Paused (still loading)") }.into();
            return;
        }
        if self.playing {
            if let Some(a) = &self.audio {
                a.pause(self.fade_secs());
            }
            self.playing = false;
            return;
        }
        // Resume if the current track is the one that's loaded and paused;
        // otherwise (after stop, or a fresh playlist) open it first.
        let current = self.queue().current_entry().map(|e| &e.path);
        match &self.audio {
            Some(a) if self.loaded.is_some() && self.loaded.as_ref() == current => {
                a.play();
                self.playing = true;
            }
            _ => {
                self.load_current(true);
            }
        }
    }

    /// ⏎ in the playlist: play the selected row.
    fn play_selected(&mut self) {
        match self.playlist_state.selected() {
            Some(i) if i < self.playlist.len() => {
                self.play_from = PlayFrom::Playlist;
                self.playlist.current = Some(i);
                self.load_current(true);
            }
            _ => {}
        }
    }

    /// Enter in the Tracks pane. On the track that's loaded it's plain
    /// pause/resume; on any other row it starts that track.
    fn enter_in_tracks(&mut self) {
        let b = &self.browser;
        let selected = b
            .tracks
            .get(b.sel[2])
            .map(|&i| &self.lib.items[i].track.path);
        if selected.is_none() || selected == self.loaded.as_ref() {
            self.toggle_play();
        } else {
            self.play_from_library();
        }
    }

    /// Play the selected track in the Tracks pane, then the rest of the
    /// Tracks pane after it. The playlist isn't touched, and doesn't
    /// follow on: when the Tracks pane is done, playback stops.
    fn play_from_library(&mut self) {
        let b = &self.browser;
        let lib = &self.lib;
        let mut q = Playlist::default();
        q.add(b.tracks.iter().map(|&i| Entry::from_item(&lib.items[i])));
        q.current = Some(b.sel[2]).filter(|&i| i < q.len());
        if q.current.is_none() {
            return;
        }
        self.library_order = q.entries.iter().map(|e| e.path.clone()).collect();
        self.play_from = PlayFrom::Library(q);
        self.mix_library();
        self.load_current(true);
    }

    /// Enter in the Album pane: play the whole album (everything the Tracks
    /// pane shows) from its first track. Like playing from the Tracks pane,
    /// it's a snapshot that leaves the playlist alone, and playback stops
    /// once the album is done.
    fn play_album(&mut self) {
        let lib = &self.lib;
        let tracks = &self.browser.tracks;
        let mut q = Playlist::default();
        q.add(tracks.iter().map(|&i| Entry::from_item(&lib.items[i])));
        if q.is_empty() {
            self.status = t!("Nothing to play").into();
            return;
        }
        self.library_order = q.entries.iter().map(|e| e.path.clone()).collect();
        // Shuffling: the whole album, so it doesn't always start on track 1.
        if self.shuffle {
            self.shuffled.mix(&mut q.entries);
        }
        q.current = Some(0);
        self.status = if self.browser.sel[1] == 0 {
            t!("Playing all {n} tracks", n = q.len())
        } else {
            t!("Playing album “{album}”", album = lib.items[tracks[0]].album)
        };
        self.play_from = PlayFrom::Library(q);
        self.load_current(true);
    }

    /// h/l with the player focused: jump `delta` seconds.
    fn seek_by(&mut self, delta: f64) {
        if self.audio.is_none() {
            return;
        }
        if self.radio_resume.is_some() {
            return; // live: nothing to seek in
        }
        if self.loaded.is_none() {
            return;
        }
        let len = self.queue().current_entry().map_or(0.0, Entry::secs);
        let target = (self.position + delta).clamp(0.0, len);
        match self.seek_to(target) {
            Ok(()) => self.position = target,
            Err(e) => self.status = t!("Can't seek: {e}", e = e),
        }
    }

    /// `g 0`…`g 9`: jump to that tenth of the track (`g 5` is halfway).
    fn seek_fraction(&mut self, tenths: u8) {
        if self.loaded.is_none() {
            return;
        }
        if self.radio_resume.is_some() {
            self.status = t!("The radio is live: nothing to seek in").into();
            return;
        }
        let len = self.queue().current_entry().map_or(0.0, Entry::secs);
        if len <= 0.0 {
            self.status = t!("This track's length is unknown").into();
            return;
        }
        self.seek_by(len * tenths as f64 / 10.0 - self.position);
    }

    /// `[` / `]`: the next slower or faster of `SPEEDS`.
    fn step_speed(&mut self, delta: isize) {
        let at = SPEEDS.iter().position(|&s| s >= self.speed).unwrap_or(3) as isize;
        let to = (at + delta).clamp(0, SPEEDS.len() as isize - 1) as usize;
        self.set_speed(SPEEDS[to]);
    }

    /// Play at `speed`, keeping the pitch. Not the radio: it's live.
    fn set_speed(&mut self, speed: f32) {
        if self.radio_resume.is_some() {
            self.status = t!("The radio is live: it plays at 1×").into();
            return;
        }
        self.speed = speed;
        if let Some(a) = &self.audio {
            a.set_speed(speed);
        }
        self.status = match speed {
            1.0 => t!("Speed 1× (normal)").into(),
            _ => t!("Speed {speed}× · same pitch · [ ] change it, Backspace back to 1×", speed = speed),
        };
    }

    /// `b`: set A where it's playing, then B, then turn A-B repeat off.
    fn mark_ab(&mut self) {
        if self.radio_resume.is_some() || self.loaded.is_none() {
            self.status = t!("A-B repeat needs a track playing").into();
            return;
        }
        let here = self.position;
        self.ab = match self.ab {
            None => {
                self.status = t!("A at {time} · b again sets B", time = mmss(here));
                Some((here, None))
            }
            Some((a, None)) if here > a + 0.5 => {
                self.status = t!("Looping {a}–{b} · b turns it off", a = mmss(a), b = mmss(here));
                Some((a, Some(here)))
            }
            Some((a, None)) => {
                self.status = t!("B has to come after A ({a}): seek past it first", a = mmss(a));
                Some((a, None))
            }
            Some((_, Some(_))) => {
                self.status = t!("A-B repeat off").into();
                None
            }
        };
    }

    /// `E`: the equalizer.
    fn open_eq(&mut self) {
        self.eq_dialog = Some(eq_dialog::EqDialog::new());
    }

    /// Hand the equalizer's curve to the player.
    fn apply_eq(&mut self) {
        if let Some(a) = &self.audio {
            a.set_eq(self.eq.on, &self.eq.curve);
        }
    }

    fn eq_outcome(&mut self, outcome: eq_dialog::Outcome) {
        match outcome {
            eq_dialog::Outcome::Nothing => {}
            eq_dialog::Outcome::Changed => self.apply_eq(),
            eq_dialog::Outcome::Close => self.eq_dialog = None,
        }
    }

    fn on_eq_key(&mut self, key: KeyEvent) {
        let Some(d) = &mut self.eq_dialog else { return };
        let outcome = d.on_key(&mut self.eq, key);
        self.eq_outcome(outcome);
    }

    /// `B`: type A and B, starting from the ones set (or A here).
    fn open_ab_dialog(&mut self) {
        if self.radio_resume.is_some() || self.loaded.is_none() {
            self.status = t!("A-B repeat needs a track playing").into();
            return;
        }
        let (a, b) = match self.ab {
            Some((a, b)) => (mmss(a), b.map(mmss).unwrap_or_default()),
            None => (mmss(self.position), String::new()),
        };
        let on_b = !a.is_empty();
        self.ab_dialog = Some(AbDialog { a: Field::new(&a), b: Field::new(&b), on_b, error: None });
    }

    /// Keys while typing A and B.
    fn on_ab_key(&mut self, key: KeyEvent) {
        let Some(d) = &mut self.ab_dialog else { return };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        d.error = None;
        let field = if d.on_b { &mut d.b } else { &mut d.a };
        let len = field.text.chars().count();
        match key.code {
            KeyCode::Esc => self.ab_dialog = None,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => d.on_b = !d.on_b,
            KeyCode::Enter if !d.on_b => d.on_b = true,
            KeyCode::Enter => self.set_ab_typed(),
            KeyCode::Char('u') if ctrl => *field = Field::default(),
            KeyCode::Char(c) if !ctrl => field.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => field.backspace(),
            KeyCode::Delete => field.delete(),
            KeyCode::Left => field.cursor = field.cursor.saturating_sub(1),
            KeyCode::Right => field.cursor = (field.cursor + 1).min(len),
            KeyCode::Home => field.cursor = 0,
            KeyCode::End => field.cursor = len,
            _ => {}
        }
    }

    /// Enter on B: check both times and loop between them. Both empty:
    /// A-B repeat off.
    fn set_ab_typed(&mut self) {
        let Some(d) = &mut self.ab_dialog else { return };
        let (ta, tb) = (d.a.text.trim().to_string(), d.b.text.trim().to_string());
        if ta.is_empty() && tb.is_empty() {
            self.ab_dialog = None;
            self.ab = None;
            self.status = t!("A-B repeat off").into();
            return;
        }
        let len = self.queue().current_entry().map_or(0.0, Entry::secs);
        let Some(d) = &mut self.ab_dialog else { return };
        let (a, b) = match (parse_time(&ta), parse_time(&tb)) {
            (Some(a), Some(b)) => (a, b),
            (None, _) => return d.error = Some(t!("A: a time like 1:23 (or 83 seconds)").into()),
            (_, None) => return d.error = Some(t!("B: a time like 1:23 (or 83 seconds)").into()),
        };
        if b <= a {
            return d.error = Some(t!("B has to come after A").into());
        }
        if len > 0.0 && a >= len {
            return d.error = Some(t!("A is past the end ({length})", length = mmss(len)));
        }
        let b = if len > 0.0 { b.min(len) } else { b };
        self.ab_dialog = None;
        self.ab = Some((a, Some(b)));
        self.status = t!("Looping {a}–{b} · b turns it off", a = mmss(a), b = mmss(b));
        // Outside the loop: start it now.
        if self.position < a || self.position >= b {
            match self.seek_to(a) {
                Ok(()) => self.position = a,
                Err(e) => self.status = t!("A-B repeat: {e}", e = e),
            }
        }
    }

    fn apply_volume(&self) {
        if let Some(a) = &self.audio {
            a.set_volume(if self.muted { 0 } else { self.volume });
        }
    }

    /// Count a play once you've heard half the track or 4 minutes, whichever
    /// comes first (the rule Last.fm uses), so skipping after a few seconds
    /// doesn't count. At most once per time the track is started.
    fn maybe_count_play(&mut self) {
        if self.counted {
            return;
        }
        let Some(entry) = self.queue().current_entry() else {
            return;
        };
        if self.loaded.as_ref() != Some(&entry.path) {
            return;
        }
        // Unknown length (broken tags): count after 30 seconds.
        let threshold = match entry.secs() {
            0.0 => 30.0,
            secs => (secs / 2.0).min(240.0),
        };
        if self.position < threshold {
            return;
        }
        // Copy the path first: `entry` borrows all of `self` (through
        // `queue()`), and that borrow has to end before we change `self`.
        let path = entry.path.clone();
        self.counted = true;
        let now = library::scan::unix_now();
        if let Some(db) = &self.db
            && let Err(e) = library::db::record_play(db, &path, now)
        {
            self.status = t!("Couldn't save play count: {e}", e = e);
        }
        // Update the in-memory copy too, so the Plays column changes now
        // and not only after the next rescan.
        if let Some(it) = self.lib.items.iter_mut().find(|it| it.track.path == path) {
            it.track.play_count += 1;
            it.track.last_played = Some(now);
        }
    }

    /// Enter in the library: add what's selected to the end of the playlist,
    /// skipping tracks it already has.
    /// In the Tracks pane that's one track; in the Artist or Album pane it's
    /// every track the Tracks pane currently shows (all of the album, all of
    /// the artist, or everything matching the search).
    fn add_to_playlist(&mut self, pane: usize) {
        let b = &self.browser;
        let from_visual: Vec<usize>;
        let picked: &[usize] = if pane == 2
            && let Some(v) = &self.visual
        {
            from_visual = v.rows(b.sel[2]).into_iter().filter_map(|r| b.tracks.get(r).copied()).collect();
            &from_visual
        } else if pane == 2 {
            match b.tracks.get(b.sel[2]) {
                Some(i) => std::slice::from_ref(i),
                None => &[],
            }
        } else {
            &b.tracks
        };
        let lib = &self.lib;
        let n = self
            .playlist
            .add(picked.iter().map(|&i| Entry::from_item(&lib.items[i])));
        if self.playlist_state.selected().is_none() {
            self.playlist_state.select(self.playlist.current);
        }
        let skipped = picked.len() - n;
        self.status = match (picked, n) {
            ([], _) => t!("Nothing to add").into(),
            ([i], 1) => t!("Added “{title}”", title = lib.items[*i].title),
            ([i], _) => t!("“{title}” is already in the playlist", title = lib.items[*i].title),
            (_, 0) => t!("All {skipped} tracks are already in the playlist", skipped = skipped),
            (_, n) if skipped > 0 => t!("Added {n} tracks ({skipped} already there)", n = n, skipped = skipped),
            (_, n) => t!("Added {n} tracks", n = n),
        };
        // Step to the next track, so pressing p repeatedly adds a run of
        // songs. Also when it was already there, so you never get stuck.
        // A VISUAL selection is done with once it's added.
        if self.visual.take().is_some() {
        } else if pane == 2 {
            self.browser.move_selection(&self.lib, 2, 1);
        }
    }

    /// The playlist rows a command works on: the VISUAL selection, or
    /// the row under the cursor.
    fn pl_rows(&self) -> BTreeSet<usize> {
        let cursor = self.playlist_state.selected();
        match (&self.pl_visual, cursor) {
            (Some(v), Some(c)) => v.rows(c),
            (None, Some(c)) if c < self.playlist.len() => BTreeSet::from([c]),
            _ => BTreeSet::new(),
        }
    }

    /// `dd` / Delete, or `d` in VISUAL: take the tracks out of the
    /// playlist and keep them for `p` / `P`, so cut and paste moves them.
    /// The track playing keeps going on its own (as when clearing), and
    /// pasting it back puts it in charge again.
    fn cut_playlist(&mut self) {
        let rows = self.pl_rows();
        let Some(&first) = rows.first() else { return };
        if self.playlist.current.is_some_and(|c| rows.contains(&c)) && self.radio_resume.is_none() {
            self.detach_playing();
        }
        self.cut = self.playlist.take(&rows);
        self.pl_visual = None;
        // The cursor stays on the same row, so dd again cuts the next one.
        let len = self.playlist.len();
        self.playlist_state.select((len > 0).then(|| first.min(len - 1)));
        self.status = match self.cut.as_slice() {
            [e] => t!("Cut “{title}” · p pastes it", title = e.title),
            c => t!("Cut {n} tracks · p pastes them", n = c.len()),
        };
    }

    /// `p` (after the cursor) / `P` (before it) in the playlist: put the
    /// cut tracks back in.
    fn paste_playlist(&mut self, after: bool) {
        if self.cut.is_empty() {
            self.status = t!("Nothing to paste: dd cuts a track").into();
            return;
        }
        let at = match self.playlist_state.selected() {
            Some(i) if !self.playlist.is_empty() => i + after as usize,
            _ => self.playlist.len(),
        };
        let cut = std::mem::take(&mut self.cut);
        let total = cut.len();
        let landed = self.playlist.insert(at, cut);
        // The cut track that kept playing on its own: in charge again,
        // so the playlist goes on from its new place.
        if let PlayFrom::Library(q) = &self.play_from
            && q.len() == 1
            && let Some(i) = landed.clone().find(|&i| Some(&self.playlist.entries[i].path) == self.loaded.as_ref())
        {
            self.playlist.current = Some(i);
            self.play_from = PlayFrom::Playlist;
        }
        self.pl_visual = None;
        let n = landed.len();
        self.playlist_state.select((n > 0).then_some(landed.start).or(self.playlist_state.selected()));
        self.status = match (n, total - n) {
            (0, _) => t!("They're all in the playlist again already").into(),
            (1, 0) => t!("Pasted “{title}”", title = self.playlist.entries[landed.start].title),
            (n, 0) => t!("Pasted {n} tracks", n = n),
            (n, skipped) => t!("Pasted {n} tracks ({skipped} were already back in)", n = n, skipped = skipped),
        };
    }

    /// `J` / `K` in the playlist: move the track, or the VISUAL selection,
    /// a row down / up.
    fn move_in_playlist(&mut self, up: bool) {
        let rows = self.pl_rows();
        if !self.playlist.shift(&rows, up) {
            return;
        }
        let step = |r: usize| if up { r - 1 } else { r + 1 };
        if let Some(c) = self.playlist_state.selected() {
            self.playlist_state.select(Some(step(c)));
        }
        // The selection moves along with its tracks.
        if let Some(v) = &mut self.pl_visual {
            v.anchor = v.anchor.map(step);
            v.picked = v.picked.iter().copied().map(step).collect();
        }
    }

    /// Ctrl+d / Ctrl+u: half the focused panel's height, in rows.
    fn half_page(&self) -> isize {
        let height = self
            .hits
            .iter()
            .find(|(_, h)| matches!(h, Hit::Panel(f) if *f == self.focus))
            .map_or(20, |(r, _)| r.height);
        // Minus the borders, title and bottom rows.
        (height.saturating_sub(4) / 2).max(1) as isize
    }

    // ───────────────────────────── radio ─────────────────────────────

    /// Tune in to `st`. The sound starts a moment later, see `tick_radio`.
    fn play_station(&mut self, st: radio::Station) {
        self.end_radio();
        self.stop();
        if self.audio.is_none() {
            self.status = t!("No sound output").into();
            return;
        }
        self.status = t!("Tuning in to {name}…", name = st.name);
        self.live = Some(Live {
            stream: radio::stream::Stream::start(st.url.clone(), self.record_back_minutes),
            station: st.clone(),
            attached: false,
            since: Instant::now(),
            on_air: None,
        });
        self.radio_resume = Some(st);
        self.playing = true;
        self.marquee_start = Instant::now();
    }

    /// Stop the radio, keeping its station for `c`. A recording is
    /// finished, and the status bar says where it went.
    fn stop_radio(&mut self) -> Option<String> {
        let live = self.live.take()?;
        if let Some(a) = &self.audio {
            a.stop(self.fade_secs());
        }
        self.playing = false;
        let saved = live.stream.stop_recording().map(|p| t!("Saved “{name}”", name = file_name(&p)));
        if let Some(s) = &saved {
            self.status = s.clone();
        }
        saved
    }

    // ───────────────────────────── youtube ─────────────────────────────

    /// Every frame: take in search results, and play a song that was
    /// waiting to be fetched. True if anything came in (to redraw).
    fn poll_youtube(&mut self) -> bool {
        // Your playlists, the first time the Youtube tab shows.
        let ask = self.main_tab == 2 && !self.yt_lists_asked && !self.yt_profile.is_empty();
        if ask {
            self.load_yt_lists();
        }
        let events = self.yt.poll();
        let any = ask || !events.is_empty();
        for event in events {
            match event {
                youtube::Event::Found { query, result } => {
                    // An older search finishing after a newer one started.
                    if query != self.yt_query {
                        continue;
                    }
                    self.yt_searching = false;
                    self.yt_failed = result.as_ref().err().cloned();
                    match result {
                        Ok(songs) => {
                            self.status = match (songs.len(), self.open_list_title()) {
                                (0, Some(list)) => t!("Nothing playable in “{list}”", list = list),
                                (n, Some(list)) => t!("{n} songs in “{list}”", n = n, list = list),
                                (0, None) => t!("Nothing found for “{query}”", query = query),
                                (n, None) => t!("{n} results for “{query}”", n = n, query = query),
                            };
                            self.yt_state.select(None);
                            *self.yt_state.offset_mut() = 0;
                            self.yt_all = songs;
                            self.filter_yt_songs();
                            if self.yt_play_found.take().is_some() {
                                self.play_song();
                            }
                        }
                        Err(e) if self.yt_play_found.take().is_some() => {
                            self.status = t!("Can't play that link: {e}", e = e)
                        }
                        Err(e) if self.yt_open.is_some() => {
                            self.clear_yt_results();
                            self.status = t!("Couldn't load the list: {e}", e = e)
                        }
                        Err(e) => self.status = t!("YouTube search failed: {e}", e = e),
                    }
                }
                youtube::Event::Lists { profile, result } => {
                    // Asked with a profile changed since.
                    if profile != self.yt_profile {
                        continue;
                    }
                    self.yt_lists_loading = false;
                    let mut lists = youtube::fixed_lists();
                    match result {
                        Ok(mine) => {
                            // The playlist shown isn't among these (another
                            // account's, or deleted): it goes too.
                            if let Some(open) = &self.yt_open
                                && !mine.iter().any(|l| &l.id == open)
                                && !lists.iter().any(|l| &l.id == open)
                            {
                                self.close_yt_list();
                            }
                            lists.extend(mine);
                        }
                        Err(e) => self.yt_lists_error = Some(e),
                    }
                    self.yt_lists_all = lists;
                    self.filter_yt_lists();
                }
                youtube::Event::Fetched { id, result } => match result {
                    // The waveform couldn't be read while the file wasn't
                    // there: try again now that it is.
                    Ok(()) => {
                        let path = youtube::path_for(&id);
                        if self.wave_failed.as_ref() == Some(&path) {
                            self.wave_failed = None;
                        }
                    }
                    Err(e) => self.status = t!("Couldn't fetch a YouTube song: {e}", e = e),
                },
                youtube::Event::Named { id, title, channel } => {
                    if let Some(d) = &mut self.settings_dialog
                        && let Some(list) = &mut d.yt_cache
                        && let Some(song) = list.iter_mut().find(|s| s.id == id)
                    {
                        song.title = title;
                        song.channel = channel;
                    }
                }
            }
        }
        self.tick_yt_stream();
        any
    }

    /// Every frame, for the song streaming as it downloads: hand it to the
    /// player once enough is decoded to play without stuttering, and say
    /// if it fails.
    fn tick_yt_stream(&mut self) {
        let Some(y) = &mut self.yt_stream else { return };
        if let Some(e) = y.stream.error() {
            // Once: the stream goes. If it was playing, the song ends there
            // and the next track plays.
            self.status = t!("YouTube: {e}", e = e);
            self.yt_stream = None;
            return;
        }
        if y.attached || !y.stream.ready() {
            return;
        }
        let (Some(audio), Some(src)) = (&self.audio, y.stream.source()) else { return };
        audio.load_song(src);
        if y.start {
            audio.play();
        }
        y.attached = true;
        self.playing = y.start;
        self.loaded = Some(y.path.clone());
        self.status.clear();
    }

    /// Jump to `target` seconds. A song still streaming can't seek; once
    /// its download is done, it's reopened as a file, which can.
    fn seek_to(&mut self, target: f64) -> Result<(), String> {
        let Some(audio) = &self.audio else { return Ok(()) };
        if let Some(y) = &self.yt_stream {
            if !y.path.exists() {
                return Err(t!("still downloading, try again in a moment").into());
            }
            audio.load(&y.path)?;
            if self.playing {
                audio.play();
            }
            if let Some(old) = self.yt_stream.take() {
                self.yt_prev = Some(old.stream);
            }
        }
        audio.seek(target)
    }

    /// Start downloading the YouTube songs among `entries`, so they're
    /// ready by the time they play.
    fn prefetch(&mut self, entries: &[Entry]) {
        for e in entries {
            if let Some(id) = youtube::id_of(&e.path) {
                youtube::touch(&e.path, &e.title, &e.artist);
                self.yt.fetch(id);
            }
        }
    }

    /// The result selected in the Youtube tab, as a playlist entry.
    fn selected_song_entry(&self) -> Option<Entry> {
        self.yt_results.get(self.yt_state.selected()?).map(song_entry)
    }

    /// The YouTube songs that mustn't be deleted from the cache: the one
    /// loaded (or streaming), and those downloading.
    fn yt_in_use(&self) -> HashSet<String> {
        let loaded = [self.loaded.as_ref(), self.yt_stream.as_ref().map(|y| &y.path)];
        let mut ids: HashSet<String> =
            loaded.into_iter().flatten().filter_map(|p| youtube::id_of(p)).map(String::from).collect();
        ids.extend(self.yt.fetching_ids());
        if let Some(e) = self.queue().current_entry()
            && let Some(id) = youtube::id_of(&e.path)
        {
            ids.insert(id.to_string());
        }
        ids
    }

    /// What's in the YouTube cache, for Settings. Songs fetched before
    /// their titles were kept (no `.info`) get theirs from the playlist,
    /// the queue or a saved playlist that has them, and keep it. (The
    /// rest are looked up with yt-dlp, see `Youtube::name`.)
    fn read_yt_cache(&self) -> Vec<youtube::Cached> {
        let mut songs = youtube::cached();
        if songs.iter().all(|s| !s.title.is_empty()) {
            return songs;
        }
        let mut known: HashMap<PathBuf, Entry> = HashMap::new();
        let saved = self.saved.iter().filter_map(|l| self.read_saved(&l.path).ok()).flat_map(|(e, _)| e);
        let open = self.playlist.entries.iter().chain(&self.play_queue.entries).cloned();
        for e in open.chain(saved) {
            if youtube::is_youtube(&e.path) && !e.title.is_empty() {
                known.entry(e.path.clone()).or_insert(e);
            }
        }
        for song in songs.iter_mut().filter(|s| s.title.is_empty()) {
            if let Some(e) = known.get(&youtube::path_for(&song.id)) {
                youtube::remember(&e.path, &e.title, &e.artist);
                song.title = e.title.clone();
                song.channel = e.artist.clone();
            }
        }
        songs
    }

    /// At startup: delete the cached YouTube songs not played in
    /// `yt_clean_days` days.
    fn clean_yt_cache(&mut self) {
        let (n, bytes) = youtube::clean(self.yt_clean_days, &self.yt_in_use());
        if n > 0 {
            let days = self.yt_clean_days;
            let size = youtube::size(bytes);
            self.status = if n == 1 {
                t!("Cleaned up a YouTube song not played in {days} days ({size})", days = days, size = size)
            } else {
                t!("Cleaned up {n} YouTube songs not played in {days} days ({size})", n = n, days = days, size = size)
            };
        }
    }

    /// `-` / `+` on "Clean up": step through `settings::CLEAN_DAYS`.
    fn change_clean_days(&mut self, delta: isize) {
        let steps = settings::CLEAN_DAYS;
        let at = steps.iter().position(|&d| d >= self.yt_clean_days).unwrap_or(steps.len() - 1) as isize;
        self.yt_clean_days = steps[(at + delta).clamp(0, steps.len() as isize - 1) as usize];
        self.status = match self.yt_clean_days {
            0 => t!("YouTube songs stay in the cache until you delete them").into(),
            _ => t!("YouTube songs {when} are deleted at startup", when = settings_dialog::clean_days(self.yt_clean_days)),
        };
    }

    /// `d` on a cached song in Settings: delete it.
    fn delete_cached(&mut self) {
        let in_use = self.yt_in_use();
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(song) = d.yt_selected().cloned() else { return };
        if in_use.contains(&song.id) {
            d.error = Some(t!("That one is playing; it stays").into());
            return;
        }
        match youtube::remove(&song.id) {
            Ok(()) => {
                let name = if song.title.is_empty() { song.id.clone() } else { song.title.clone() };
                self.status = t!("Deleted “{name}” from the cache ({size})", name = name, size = youtube::size(song.bytes));
                if let Some(list) = &mut d.yt_cache {
                    list.retain(|s| s.id != song.id);
                }
                d.move_yt(0);
            }
            Err(e) => d.error = Some(t!("Can't delete it: {e}", e = e)),
        }
    }

    /// `y` after `D`: empty the cache, but for what's in use.
    fn clear_yt_cache(&mut self) {
        let in_use = self.yt_in_use();
        let Some(d) = &mut self.settings_dialog else { return };
        d.confirm_clear = false;
        let (mut n, mut bytes) = (0, 0);
        for song in d.yt_cache.take().unwrap_or_default() {
            if !in_use.contains(&song.id) && youtube::remove(&song.id).is_ok() {
                n += 1;
                bytes += song.bytes;
            }
        }
        d.yt_row = settings_dialog::CLEAN;
        d.yt_top = 0;
        let size = youtube::size(bytes);
        self.status = if n == 1 {
            t!("Deleted a YouTube song from the cache ({size})", size = size)
        } else {
            t!("Deleted {n} YouTube songs from the cache ({size})", n = n, size = size)
        };
    }

    /// Ask for your playlists (again), with the profile.
    fn load_yt_lists(&mut self) {
        self.yt_lists_asked = true;
        if self.yt_profile.is_empty() {
            return;
        }
        self.yt_lists_loading = true;
        self.yt_lists_error = None;
        self.yt.lists(&self.yt_profile);
    }

    /// The profile changed: start My YouTube over.
    fn reset_yt_lists(&mut self) {
        self.yt_lists_all = if self.yt_profile.is_empty() { Vec::new() } else { youtube::fixed_lists() };
        self.yt_lists_filter.clear();
        self.yt_lists_state.select(Some(0));
        self.filter_yt_lists();
        self.yt_lists_asked = false;
        self.yt_lists_loading = false;
        self.yt_lists_error = None;
    }

    /// The list selected in My YouTube.
    fn selected_yt_list(&self) -> Option<&youtube::List> {
        self.yt_lists.get(self.yt_lists_state.selected()?)
    }

    /// The title of the list the results come from, if they do.
    fn open_list_title(&self) -> Option<String> {
        let id = self.yt_open.as_ref()?;
        Some(self.yt_lists_all.iter().find(|l| &l.id == id).map_or_else(|| id.clone(), |l| l.title.clone()))
    }

    /// Enter in My YouTube: show the selected list's songs in the results.
    fn open_yt_list(&mut self) {
        let Some(list) = self.selected_yt_list().cloned() else { return };
        self.open_list(list);
    }

    /// Show one of your lists' songs in the results.
    fn open_list(&mut self, list: youtube::List) {
        self.yt_typing = false;
        self.yt_play_found = None;
        self.yt_open = Some(list.id.clone());
        // Like a search's, so an older search or list coming in late is
        // told apart.
        self.yt_query = format!("list:{}", list.id);
        self.yt_searching = true;
        self.clear_yt_results();
        self.status = t!("Loading “{title}”…", title = list.title);
        self.yt.open_list(&self.yt_profile, &self.yt_query, &list.id);
    }

    /// Enter in Settings → YouTube's profile field.
    fn set_yt_profile(&mut self) {
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(field) = &d.adding else { return };
        let profile = match youtube::check_profile(&field.text) {
            Ok(p) => p,
            Err(e) => return d.error = Some(e),
        };
        d.adding = None;
        self.use_yt_profile(profile);
    }

    /// Sign in to My YouTube with `profile` (empty: none). The one used
    /// until now goes first in the ones `P` switches between.
    fn use_yt_profile(&mut self, profile: String) {
        let profile = youtube::pin_profile(&profile, &youtube::browser_profiles());
        let old = std::mem::replace(&mut self.yt_profile, profile);
        if !old.is_empty() && old != self.yt_profile {
            self.yt_recent.retain(|p| *p != old);
            self.yt_recent.insert(0, old.clone());
        }
        self.yt_recent.retain(|p| *p != self.yt_profile);
        self.yt_recent.truncate(settings::RECENT_PROFILES);
        self.profile_changed(old);
    }

    /// `P` in My YouTube: the next of the profiles used, round and round.
    fn next_yt_profile(&mut self) {
        if self.yt_recent.is_empty() {
            self.status = "Only one YouTube profile so far: choose another with ␣ y p \
                           and P switches between them"
                .into();
            return;
        }
        let next = self.yt_recent.remove(0);
        let old = std::mem::replace(&mut self.yt_profile, next);
        if !old.is_empty() {
            self.yt_recent.push(old.clone());
        }
        self.profile_changed(old);
    }

    /// After the profile changed from `old`: start My YouTube over, and
    /// say so.
    fn profile_changed(&mut self, old: String) {
        self.yt_profile_label = youtube::profile_label(&self.yt_profile, &youtube::browser_profiles());
        self.status = if self.yt_profile.is_empty() {
            t!("No YouTube profile: My YouTube stays empty").into()
        } else if self.yt_recent.is_empty() {
            t!("YouTube profile: {profile} · your lists are in My YouTube (tab 3)", profile = self.yt_profile_label)
        } else {
            let n = self.yt_recent.len() + 1;
            t!("YouTube profile: {profile} · P in My YouTube switches ({n} profiles)", profile = self.yt_profile_label, n = n)
        };
        if old == self.yt_profile {
            return;
        }
        self.reset_yt_lists();
        // The list shown was the other account's.
        if self.yt_open.is_some() {
            self.close_yt_list();
        }
    }

    /// Empty the results of the list shown from My YouTube.
    fn close_yt_list(&mut self) {
        self.yt_open = None;
        self.clear_yt_results();
        self.yt_query.clear();
        self.yt_searching = false;
        self.yt_failed = None;
    }

    /// No results (and no filter on them).
    fn clear_yt_results(&mut self) {
        self.yt_all.clear();
        self.yt_results.clear();
        self.yt_filter.clear();
        self.yt_state.select(None);
    }

    /// Show the lists matching the filter, keeping the same one selected
    /// if it's still there.
    fn filter_yt_lists(&mut self) {
        let sel = self.selected_yt_list().map(|l| l.id.clone());
        let words = filter_words(&self.yt_lists_filter);
        self.yt_lists = self.yt_lists_all.iter().filter(|l| matches_words(&words, &l.title)).cloned().collect();
        let at = sel.and_then(|id| self.yt_lists.iter().position(|l| l.id == id)).unwrap_or(0);
        self.yt_lists_state.select(Some(at));
    }

    /// Show the songs matching the filter, keeping the same one selected
    /// if it's still there.
    fn filter_yt_songs(&mut self) {
        let sel = self.yt_state.selected().and_then(|i| self.yt_results.get(i)).map(|s| s.id.clone());
        let words = filter_words(&self.yt_filter);
        self.yt_results = self
            .yt_all
            .iter()
            .filter(|s| matches_words(&words, &format!("{} {}", s.title, s.channel)))
            .cloned()
            .collect();
        let at = sel.and_then(|id| self.yt_results.iter().position(|s| s.id == id)).unwrap_or(0);
        self.yt_state.select((!self.yt_results.is_empty()).then_some(at));
    }

    /// `/` in the Youtube tab: in My YouTube, filter your lists; on an
    /// open list's songs, filter them; otherwise search YouTube.
    fn start_yt_filter(&mut self) {
        if self.yt_side && !self.yt_lists_all.is_empty() {
            self.yt_filtering = Some(YtFilter::Lists);
        } else if self.yt_open.is_some() && !self.yt_searching {
            self.yt_filtering = Some(YtFilter::Songs);
        } else {
            self.start_yt_search();
        }
    }

    /// Keys while typing a Youtube tab filter: it filters as you type,
    /// Enter keeps it, Esc clears it.
    fn on_yt_filter_key(&mut self, code: KeyCode) {
        let Some(pane) = self.yt_filtering else { return };
        let filter = match pane {
            YtFilter::Lists => &mut self.yt_lists_filter,
            YtFilter::Songs => &mut self.yt_filter,
        };
        match code {
            KeyCode::Enter => self.yt_filtering = None,
            KeyCode::Esc => {
                self.yt_filtering = None;
                filter.clear();
            }
            KeyCode::Backspace => {
                filter.pop();
            }
            KeyCode::Char(c) => filter.push(c),
            _ => return,
        }
        self.refilter_yt(pane);
    }

    fn refilter_yt(&mut self, pane: YtFilter) {
        match pane {
            YtFilter::Lists => self.filter_yt_lists(),
            YtFilter::Songs => self.filter_yt_songs(),
        }
    }

    /// Esc in the Youtube tab: drop the focused pane's filter.
    fn clear_yt_filter(&mut self) {
        let (filter, pane) = if self.yt_side {
            (&mut self.yt_lists_filter, YtFilter::Lists)
        } else {
            (&mut self.yt_filter, YtFilter::Songs)
        };
        if !filter.is_empty() {
            filter.clear();
            self.refilter_yt(pane);
        }
    }

    /// `␣ y p`: the profile picker straight away, without the rest of
    /// Settings: it closes once a profile is chosen.
    fn quick_yt_profile(&mut self) {
        let mut d = SettingsDialog::new(self.theme);
        d.show(settings_dialog::YOUTUBE);
        d.picker = Some(settings_dialog::ProfilePicker::new(&self.yt_profile));
        d.quick = true;
        self.settings_dialog = Some(d);
    }

    /// The Settings dialog opened by `␣ y p` is done with: close it.
    fn end_quick_settings(&mut self) {
        if self.settings_dialog.as_ref().is_some_and(|d| d.quick && d.picker.is_none() && d.adding.is_none()) {
            self.settings_dialog = None;
        }
    }

    /// `␣ y u`: load My YouTube's lists again, from any tab.
    fn reload_yt_lists(&mut self) {
        if self.yt_profile.is_empty() {
            self.status = t!("No YouTube profile: ␣ y p chooses one").into();
            return;
        }
        self.load_yt_lists();
        self.status = t!("Loading your YouTube lists again…").into();
    }

    /// Enter in the profile picker.
    fn choose_yt_profile(&mut self) {
        use settings_dialog::Pick;
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(picker) = d.picker.take() else { return };
        match picker.pick(picker.row) {
            Pick::Found(i) => self.use_yt_profile(picker.found[i].profile.clone()),
            Pick::File => {
                let start = if self.yt_profile.contains('/') && !self.yt_profile.contains(':') {
                    settings_dialog::shown_profile(&self.yt_profile)
                } else {
                    "~/".into()
                };
                d.adding = Some(Field::new(&start));
            }
            Pick::Type => d.adding = Some(Field::new(&settings_dialog::shown_profile(&self.yt_profile))),
            Pick::None => self.use_yt_profile(String::new()),
        }
    }

    /// `/` in the Youtube tab: type a search.
    fn start_yt_search(&mut self) {
        self.main_tab = 2;
        self.focus = Focus::Library(self.last_lib_pane);
        self.yt_side = false;
        self.yt_typing = true;
        // A new search, like vim's `/`; Esc keeps the old one.
        self.yt_input.clear();
    }

    fn on_yt_search_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Enter => {
                self.yt_typing = false;
                let q = self.yt_input.trim().to_string();
                if q.is_empty() {
                    return;
                }
                if let Some(id) = youtube::id_from_link(&q) {
                    return self.play_link(&id);
                }
                self.yt_play_found = None;
                self.yt_open = None;
                self.yt_filter.clear();
                self.yt_query = q;
                self.yt_searching = true;
                self.status = t!("Searching YouTube for “{query}”…", query = self.yt_query);
                self.yt.search(&self.yt_query);
            }
            KeyCode::Esc => self.yt_typing = false,
            KeyCode::Backspace => {
                self.yt_input.pop();
            }
            KeyCode::Char(c) => self.yt_input.push(c),
            _ => {}
        }
    }

    /// Play a YouTube link: look the video up (its title and length; it
    /// starts downloading meanwhile), show it in the Youtube tab as the
    /// only result, and play it once it's in.
    fn play_link(&mut self, id: &str) {
        self.main_tab = 2;
        self.focus = Focus::Library(self.last_lib_pane);
        self.yt_side = false;
        self.yt_typing = false;
        self.yt_filtering = None;
        self.yt_open = None;
        self.yt_filter.clear();
        self.yt_query = youtube::link(id);
        self.yt_searching = true;
        self.yt_play_found = Some(self.yt_query.clone());
        self.status = t!("Looking up the YouTube link…").into();
        self.yt.fetch(id);
        self.yt.lookup(&self.yt_query, id);
    }

    /// Ctrl+v: play the YouTube link on the clipboard.
    fn play_clipboard(&mut self) {
        match clipboard::paste() {
            Ok(text) => match youtube::id_from_link(&text) {
                Some(id) => self.play_link(&id),
                None => self.status = t!("There's no YouTube link on the clipboard").into(),
            },
            Err(e) => self.status = t!("Clipboard: {e}", e = e),
        }
    }

    /// `y`: copy the YouTube link of the selected song (a result, a
    /// playlist or queue row), or of the playing one from the Player.
    fn copy_link(&mut self) {
        if self.main_tab == 2 && self.yt_side && matches!(self.focus, Focus::Library(_)) {
            let Some(list) = self.selected_yt_list() else { return };
            let title = list.title.clone();
            self.status = match clipboard::copy(&youtube::list_link(&list.id)) {
                Ok(_) => t!("Copied the link to “{title}”", title = title),
                Err(e) => t!("Clipboard: {e}", e = e),
            };
            return;
        }
        let (path, title) = match self.focus {
            Focus::Library(_) if self.main_tab == 2 => match self.selected_song_entry() {
                Some(e) => (e.path, e.title),
                None => return self.status = t!("Nothing to copy").into(),
            },
            Focus::Playlist if self.playlist_tab != 1 => {
                let (list, sel) = if self.playlist_tab == 0 {
                    (&self.playlist, self.playlist_state.selected())
                } else {
                    (&self.play_queue, self.queue_state.selected())
                };
                match sel.and_then(|i| list.entries.get(i)) {
                    Some(e) => (e.path.clone(), e.title.clone()),
                    None => return self.status = t!("Nothing to copy").into(),
                }
            }
            _ => match self.queue().current_entry() {
                Some(e) if self.radio_resume.is_none() => (e.path.clone(), e.title.clone()),
                _ => return self.status = t!("Nothing to copy").into(),
            },
        };
        let Some(id) = youtube::id_of(&path) else {
            return self.status = t!("That's not a YouTube song: it has no link").into();
        };
        self.status = match clipboard::copy(&youtube::link(id)) {
            Ok(_) if title.is_empty() => t!("Copied its YouTube link").into(),
            Ok(_) => t!("Copied the link to “{title}”", title = title),
            Err(e) => t!("Clipboard: {e}", e = e),
        };
    }

    /// Enter on a result: play it now, like a track from the library
    /// (it stops after it; the playlist doesn't follow on).
    /// Enter on a result: play it. On one of your lists' songs, the rest
    /// of the list (the songs shown, if filtered) follows, like the
    /// Tracks pane; a search's result plays alone.
    fn play_song(&mut self) {
        let Some(entry) = self.selected_song_entry() else { return };
        if self.loaded.as_ref() == Some(&entry.path) {
            return self.toggle_play();
        }
        let mut q = Playlist::default();
        if self.yt_open.is_some() {
            q.add(self.yt_results.iter().map(song_entry));
            q.current = self.yt_state.selected().filter(|&i| i < q.len());
        } else {
            q.add([entry]);
        }
        self.library_order = q.entries.iter().map(|e| e.path.clone()).collect();
        self.play_from = PlayFrom::Library(q);
        self.mix_library();
        self.load_current(true);
    }

    /// `p` on a result: add it to the playlist (and start fetching it),
    /// then step down, like `p` in the Tracks pane.
    fn add_song(&mut self) {
        let Some(entry) = self.selected_song_entry() else {
            self.status = t!("Nothing to add").into();
            return;
        };
        let title = entry.title.clone();
        self.prefetch(std::slice::from_ref(&entry));
        self.status = if self.playlist.add([entry]) == 1 {
            t!("Added “{title}”", title = title)
        } else {
            t!("“{title}” is already in the playlist", title = title)
        };
        if self.playlist_state.selected().is_none() {
            self.playlist_state.select(self.playlist.current);
        }
        move_table(&mut self.yt_state, self.yt_results.len(), 1);
    }

    /// Done with the radio altogether: a track is about to play.
    fn end_radio(&mut self) {
        self.stop_radio();
        self.radio_resume = None;
    }

    /// Every frame: start the sound once enough has arrived, and notice
    /// when a station fails or goes quiet.
    fn tick_radio(&mut self) {
        let Some(live) = &mut self.live else { return };
        let name = live.station.name.clone();
        if let Some(e) = live.stream.take_record_error() {
            self.status = e;
        }
        let problem = if let Some(e) = live.stream.error() {
            Some(e)
        } else if !live.attached {
            match (&self.audio, live.stream.source()) {
                (Some(audio), Some(src)) if live.stream.ready() => {
                    audio.load_live(src);
                    audio.play();
                    live.attached = true;
                    live.on_air = Some(Instant::now());
                    self.status = t!("On air: {name}", name = name);
                    None
                }
                _ if live.since.elapsed() > TUNE_IN_TIMEOUT => {
                    Some(t!("no sound after {secs} s", secs = TUNE_IN_TIMEOUT.as_secs()))
                }
                _ => None,
            }
        } else if self.audio.as_ref().is_some_and(Audio::finished) {
            Some(t!("the station stopped sending").into())
        } else {
            None
        };
        if let Some(e) = problem {
            let saved = self.stop_radio();
            self.status = match saved {
                Some(s) => format!("{name}: {e} · {s}"),
                None => format!("{name}: {e}"),
            };
        }
    }

    /// `r` / `R` in the Radio tab: start recording the station on air (with
    /// `from_back`, from minutes ago), or stop recording.
    fn toggle_recording(&mut self, from_back: bool) {
        let Some(live) = &self.live else {
            self.status = t!("Play a station first (Enter), then r records it").into();
            return;
        };
        if let Some(p) = live.stream.stop_recording() {
            self.status = t!("Saved “{name}”", name = file_name(&p));
            return;
        }
        if !live.attached {
            self.status = t!("Wait until the station is playing").into();
            return;
        }
        let dir = self.record_dir.clone().unwrap_or_else(radio::record::default_dir);
        self.status = match live.stream.start_recording(&dir, &live.station.name, from_back) {
            Ok(p) => t!("Recording to “{file}”", file = file_name(&p)),
            Err(e) => e,
        };
    }

    fn selected_station(&self) -> Option<usize> {
        self.station_state
            .selected()
            .filter(|&i| i < self.stations.list.len())
    }

    /// Row of the station the radio is on (or was last), if still listed.
    fn radio_row(&self) -> Option<usize> {
        let url = &self.radio_resume.as_ref()?.url;
        self.stations.list.iter().position(|s| &s.url == url)
    }

    /// Enter in the Radio tab: play the selected station, or stop it if
    /// it's the one on air.
    fn enter_in_radio(&mut self) {
        let Some(i) = self.selected_station() else {
            self.status = t!("No stations yet: press a to add one").into();
            return;
        };
        let st = self.stations.list[i].clone();
        if self.live.as_ref().is_some_and(|l| l.station.url == st.url) {
            self.stop_radio();
        } else {
            self.play_station(st);
        }
    }

    /// `<` `>` and the media keys while on the radio: the station above or
    /// below in the list, wrapping around. Plays it if the radio was on.
    fn step_station(&mut self, forward: bool) {
        let n = self.stations.list.len();
        if n == 0 {
            return;
        }
        let i = match self.radio_row().or(self.selected_station()) {
            Some(c) if forward => (c + 1) % n,
            Some(c) => (c + n - 1) % n,
            None => 0,
        };
        self.station_state.select(Some(i));
        let st = self.stations.list[i].clone();
        if self.live.is_some() {
            self.play_station(st);
        } else {
            self.radio_resume = Some(st);
        }
    }

    fn save_stations(&mut self) {
        if let Err(e) = self.stations.save() {
            self.status = t!("Couldn't save the stations: {e}", e = e);
        }
    }

    /// `a` (None) or `e` (the selected row): open the station dialog.
    fn open_station_edit(&mut self, index: Option<usize>) {
        let (name, url) = match index.and_then(|i| self.stations.list.get(i)) {
            Some(st) => (st.name.as_str(), st.url.as_str()),
            None => ("", ""),
        };
        self.station_edit = Some(StationEdit {
            index,
            name: Field::new(name),
            url: Field::new(url),
            on_url: false,
            error: None,
        });
    }

    /// Keys while the station dialog is open.
    fn on_station_edit_key(&mut self, key: KeyEvent) {
        let Some(ed) = &mut self.station_edit else { return };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let field = if ed.on_url { &mut ed.url } else { &mut ed.name };
        let len = field.text.chars().count();
        match key.code {
            KeyCode::Esc => self.station_edit = None,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => ed.on_url = !ed.on_url,
            KeyCode::Enter if !ed.on_url => ed.on_url = true,
            KeyCode::Enter => self.save_station_edit(),
            KeyCode::Char('u') if ctrl => *field = Field::default(),
            KeyCode::Char('a') if ctrl => field.cursor = 0,
            KeyCode::Char('e') if ctrl => field.cursor = len,
            KeyCode::Char(c) if !ctrl => field.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => field.backspace(),
            KeyCode::Delete => field.delete(),
            KeyCode::Left => field.cursor = field.cursor.saturating_sub(1),
            KeyCode::Right => field.cursor = (field.cursor + 1).min(len),
            KeyCode::Home => field.cursor = 0,
            KeyCode::End => field.cursor = len,
            _ => {}
        }
    }

    /// Text pasted into the terminal: into the field being typed in. With
    /// none, a YouTube link plays; other text in the Youtube tab starts a
    /// search with it.
    fn on_paste(&mut self, text: &str) {
        if !self.input_open() {
            if let Some(id) = youtube::id_from_link(text) {
                return self.play_link(&id);
            }
            if self.main_tab == 2 && matches!(self.focus, Focus::Library(_)) && !text.trim().is_empty() {
                self.start_yt_search();
                self.yt_input = text.trim().to_string();
            }
            return;
        }
        if self.yt_typing {
            self.yt_input.push_str(text.trim());
        }
        if let Some(pane) = self.yt_filtering {
            match pane {
                YtFilter::Lists => self.yt_lists_filter.push_str(text.trim()),
                YtFilter::Songs => self.yt_filter.push_str(text.trim()),
            }
            self.refilter_yt(pane);
        }
        if let Some(d) = &mut self.eq_dialog {
            d.on_paste(text.trim());
        }
        if let Some(SettingsDialog { adding: Some(field), .. }) = &mut self.settings_dialog {
            field.insert(text.trim());
        }
        if let Some(ed) = &mut self.station_edit {
            let field = if ed.on_url { &mut ed.url } else { &mut ed.name };
            field.insert(text.trim());
        }
        if let Some(ed) = &mut self.tag_edit
            && ed.ask.is_none()
            && ed.saving.is_none()
        {
            ed.insert(text.trim());
        }
        if let Some(d) = &mut self.name_dialog
            && d.replace.is_none()
        {
            d.field.insert(text.trim());
        }
    }

    /// Enter on the URL: check it, then add or update the station.
    fn save_station_edit(&mut self) {
        let Some(ed) = &mut self.station_edit else { return };
        let url = ed.url.text.trim().to_string();
        if !radio::valid_url(&url) {
            ed.error = Some(t!("The URL should start with http:// or https://").into());
            ed.on_url = true;
            return;
        }
        if let Some(other) = self
            .stations
            .list
            .iter()
            .enumerate()
            .find(|(i, s)| s.url == url && Some(*i) != ed.index)
        {
            ed.error = Some(t!("Already in the list, as “{name}”", name = other.1.name));
            return;
        }
        let name = match ed.name.text.trim() {
            "" => radio::name_for_url(&url),
            n => n.to_string(),
        };
        let st = radio::Station { name, url };
        let i = match ed.index {
            Some(i) if i < self.stations.list.len() => {
                self.stations.list[i] = st.clone();
                self.status = t!("Saved “{name}”", name = st.name);
                i
            }
            _ => {
                self.stations.list.push(st.clone());
                self.status = t!("Added “{title}”", title = st.name);
                self.stations.list.len() - 1
            }
        };
        self.station_edit = None;
        self.station_state.select(Some(i));
        self.save_stations();
    }

    /// Keys while asking whether to delete a station.
    fn on_confirm_delete_key(&mut self, i: usize, code: KeyCode) {
        match code {
            KeyCode::Char('y' | 'Y' | 'd') | KeyCode::Enter => {
                self.confirm_delete = None;
                if i >= self.stations.list.len() {
                    return;
                }
                // Playing it doesn't stop: the radio has its own copy.
                let st = self.stations.list.remove(i);
                self.status = t!("Deleted “{name}”", name = st.name);
                let len = self.stations.list.len();
                self.station_state.select((len > 0).then(|| i.min(len - 1)));
                self.save_stations();
            }
            KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => self.confirm_delete = None,
            _ => {}
        }
    }

    /// `J` / `K`: move the selected station down / up the list.
    fn move_station(&mut self, delta: isize) {
        let Some(i) = self.selected_station() else { return };
        let j = i as isize + delta;
        if j < 0 || j as usize >= self.stations.list.len() {
            return;
        }
        self.stations.list.swap(i, j as usize);
        self.station_state.select(Some(j as usize));
        self.save_stations();
    }

    /// Drain any messages the scanner thread has sent, without waiting.
    fn poll_scan(&mut self) {
        let Some(rx) = &self.scan_rx else { return };
        loop {
            match rx.try_recv() {
                Ok(ScanEvent::Progress { done, total }) => self.scan_progress = Some((done, total)),
                Ok(ScanEvent::Done { report, tracks }) => {
                    // No tracks: nothing changed, the library loaded is right.
                    if let Some(tracks) = tracks {
                        self.lib = Library::new(tracks);
                        self.browser.reload(&self.lib);
                        self.visual = None;
                    }
                    // Something from the start (a settings or keys problem)
                    // matters more than the library's numbers.
                    self.status = self.startup_note.take().unwrap_or_else(|| report_line(&report, self.lib.len()));
                    self.finish_scan();
                    return;
                }
                Ok(ScanEvent::Failed(e)) => {
                    self.status = t!("Scan failed: {e}", e = e);
                    self.finish_scan();
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.status = t!("Scan stopped unexpectedly").into();
                    self.finish_scan();
                    return;
                }
            }
        }
    }

    fn finish_scan(&mut self) {
        self.scan_rx = None;
        // Covers may have changed with the files.
        self.album_art.clear();
        self.scan_progress = None;
        if std::mem::take(&mut self.rescan_queued) {
            self.rescan();
        }
        // A scan and a library reload free a lot of memory at once; give
        // it back rather than staying at the peak (see `memory`).
        memory::trim();
    }

    fn rescan(&mut self) {
        if self.scan_rx.is_none() {
            self.scan_rx = Some(scan::spawn(self.db_path.clone(), self.roots.clone(), self.lib.len()));
            self.scan_progress = Some((0, 0));
        } else {
            // The running scan uses the old folders; do another after it.
            self.rescan_queued = true;
        }
    }

    /// `T`: the next theme, staying with light or dark ones. To switch
    /// between them, pick one in Settings (`␣ ,`).
    fn cycle_theme(&mut self) {
        self.theme = theme::next_alike(self.theme);
        let kind = if self.t().light { t!("light") } else { t!("dark") };
        self.status = t!("Theme: {name} · {kind} themes · ␣ , for all", name = self.t().name, kind = kind);
    }

    // ───────────────────────────── input ─────────────────────────────

    /// Keys while typing a search: everything goes into the query.
    fn on_search_key(&mut self, code: KeyCode) {
        let mut query = self.browser.query.clone();
        match code {
            KeyCode::Enter => self.searching = false, // keep the filter
            KeyCode::Esc => {
                self.searching = false;
                self.browser.clear_query(&self.lib);
                return;
            }
            KeyCode::Backspace => {
                query.pop();
            }
            KeyCode::Char(c) => query.push(c),
            _ => {}
        }
        if query != self.browser.query {
            self.browser.set_query(&self.lib, query);
        }
    }

    /// Ctrl+h/j/k/l: move focus to the panel in that direction. Tracks
    /// counts as under Artist and Album, even where it takes their place.
    fn move_focus(&mut self, dir: char) {
        use Focus::*;
        // revamp-ui: the sidebar left of the view, the Player above both.
        // The view is a single pane.
        // A tall screen: the Player over both.
        if self.player_top {
            self.focus = match (self.focus, dir) {
                (Player, 'j') => self.content_focus(),
                (Sidebar | Library(_) | Playlist, 'k') => Player,
                (Sidebar, 'l') => self.content_focus(),
                (Library(_) | Playlist, 'h') => Sidebar,
                (f, _) => f,
            };
            return;
        }
        // The transport bar is under both (in Now Playing, the Player
        // is the view itself).
        self.focus = match (self.focus, dir) {
            (Player, 'k') if !self.side.now_playing => self.content_focus(),
            (Player, 'h') => Sidebar,
            (Sidebar, 'l') => self.content_focus(),
            (Sidebar, 'j') if !self.side.now_playing => Player,
            (Library(_) | Playlist, 'h') => Sidebar,
            (Library(_) | Playlist, 'j') => Player,
            (f, _) => f,
        };
    }

    /// The layout before revamp-ui, kept to compare.
    #[allow(dead_code)]
    fn move_focus_tabs(&mut self, dir: char) {
        use Focus::*;
        // With the Player alone, the panels take turns in its place, laid
        // out as on a narrow screen.
        let wide = self.screen == Screen::Wide && self.tier.has_panels();
        let library = self.main_tab == 0;
        // Radio has no Playlist.
        let playlist = self.main_tab != 1;
        // The Youtube tab: My YouTube on the left, the results beside it.
        if self.main_tab == 2 {
            match (self.focus, dir) {
                (Library(_), 'h') => return self.yt_side = true,
                (Library(_), 'l') if wide && !self.yt_side => return self.focus = Playlist,
                (Library(_), 'l') => return self.yt_side = false,
                (Playlist, 'h') if wide => {
                    self.focus = Library(self.last_lib_pane);
                    return self.yt_side = false;
                }
                _ => {}
            }
        }
        self.focus = match (self.focus, dir) {
            (Player, 'j') => Library(self.last_lib_pane),
            (Library(0), 'l') if library => Library(1),
            (Library(1), 'h') if library => Library(0),
            (Library(0 | 1), 'j') if library => Library(2),
            (Library(2), 'k') if library => Library(1),
            // Wide: the Playlist on the right.
            (Library(1 | 2), 'l') if wide && library => Playlist,
            (Playlist, 'h') if wide => Library(self.last_lib_pane),
            // Narrow: the Playlist under the main panel.
            (Library(_), 'j') if !wide && playlist => Playlist,
            (Playlist, 'k') if !wide => Library(self.last_lib_pane),
            (Library(_) | Playlist, 'k') => Player,
            (f, _) => f,
        };
    }

    /// j/k/PgUp/PgDn/g/G: move the selection in the focused panel.
    fn scroll(&mut self, delta: isize) {
        match self.focus {
            Focus::Sidebar => self.side_scroll(delta),
            Focus::Library(_) if self.main_tab == 1 => {
                move_table(&mut self.station_state, self.stations.list.len(), delta)
            }
            Focus::Library(_) if self.main_tab == 2 && self.yt_side => {
                move_table(&mut self.yt_lists_state, self.yt_lists.len(), delta)
            }
            Focus::Library(_) if self.main_tab == 2 => {
                move_table(&mut self.yt_state, self.yt_results.len(), delta)
            }
            Focus::Library(pane) => self.browser.move_selection(&self.lib, pane, delta),
            Focus::Playlist if self.side.preview.is_some() => {
                let n = self.saved_preview.as_ref().map_or(0, |(_, e)| e.len());
                move_table(&mut self.preview_state, n, delta)
            }
            Focus::Playlist => match self.playlist_tab {
                0 => move_table(&mut self.playlist_state, self.playlist.len(), delta),
                1 => move_table(&mut self.saved_state, self.saved.len(), delta),
                _ => move_table(&mut self.queue_state, self.play_queue.len(), delta),
            },
            Focus::Player => {}
        }
    }

    /// Keys while the "Quit while playing?" dialog is open: only yes or no.
    fn on_confirm_quit_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('y' | 'Y' | 'q') | KeyCode::Enter => self.quit = true,
            KeyCode::Char('n' | 'N') | KeyCode::Esc => self.confirm_quit = false,
            _ => {}
        }
    }

    /// Next key of a multi-key command. Anything unknown (or Esc) just
    /// cancels the prefix.
    /// Keys while the cheatsheet is open. It opens filtering: what you
    /// type narrows it straight away, the arrows scroll, Enter keeps the
    /// filter (then j/k scroll and `/` types again), and Esc clears it,
    /// or closes the cheatsheet when there's nothing to clear. F1 (or `?`)
    /// with nothing typed closes it too.
    fn on_help_key(&mut self, code: KeyCode) {
        let Some(h) = &mut self.help else { return };
        if h.typing {
            match code {
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::F(1) if h.filter.is_empty() => {
                    self.help = None;
                    return;
                }
                KeyCode::Enter => h.typing = false,
                KeyCode::Esc => h.filter.clear(),
                KeyCode::Backspace => {
                    h.filter.pop();
                }
                KeyCode::Char(c) => h.filter.push(c),
                KeyCode::Down => h.top += 1,
                KeyCode::Up => h.top = h.top.saturating_sub(1),
                KeyCode::PageDown => h.top += 10,
                KeyCode::PageUp => h.top = h.top.saturating_sub(10),
                _ => {}
            }
            if matches!(code, KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Esc) {
                h.top = 0;
            }
            return;
        }
        match code {
            KeyCode::Char('j') | KeyCode::Down => h.top += 1,
            KeyCode::Char('k') | KeyCode::Up => h.top = h.top.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => h.top += 10,
            KeyCode::PageUp => h.top = h.top.saturating_sub(10),
            KeyCode::Home | KeyCode::Char('g') => h.top = 0,
            KeyCode::Char('/') => h.typing = true,
            KeyCode::Esc if !h.filter.is_empty() => {
                h.filter.clear();
                h.top = 0;
            }
            KeyCode::Esc | KeyCode::Char('?' | 'q') | KeyCode::F(1) | KeyCode::Enter => self.help = None,
            _ => {}
        }
    }

    // ───────────────────────────── settings dialog ─────────────────────────────

    fn open_settings(&mut self) {
        self.settings_dialog = Some(SettingsDialog::new(self.theme));
    }

    /// Keys while the Settings dialog is open.
    fn on_settings_key(&mut self, key: KeyEvent) {
        use settings_dialog::{
            BACK_MINUTES, CLEAN, LIBRARY, PLAYBACK, PROFILE, RADIO, RECORD_DIR, TABS, THEME, YOUTUBE,
        };
        let themes_dir = self.themes_dir();
        let Some(d) = &mut self.settings_dialog else { return };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        d.error = None;

        // Making or changing a theme of yours.
        if let Some(ed) = &mut d.theme_edit {
            ed.error = None;
            match key.code {
                KeyCode::Esc if ed.path_anchor.is_some() => ed.path_anchor = None,
                KeyCode::Esc => d.theme_edit = None,
                KeyCode::Enter => self.save_theme_edit(),
                KeyCode::Char('s') if ctrl => self.save_theme_edit(),
                KeyCode::Tab | KeyCode::Down => ed.move_row(1),
                KeyCode::BackTab | KeyCode::Up => ed.move_row(-1),
                _ if ed.row == theme_edit::FILE => match key.code {
                    KeyCode::Char('h') | KeyCode::Left => ed.move_path(-1),
                    KeyCode::Char('l') | KeyCode::Right => ed.move_path(1),
                    KeyCode::Char('b') => ed.move_path(-10),
                    KeyCode::Char('w') => ed.move_path(10),
                    KeyCode::Char('0') | KeyCode::Home => ed.move_path(isize::MIN / 2),
                    KeyCode::Char('$') | KeyCode::End => ed.move_path(isize::MAX / 2),
                    KeyCode::Char('v') => {
                        ed.path_anchor = if ed.path_anchor.is_some() { None } else { Some(ed.path_cursor) }
                    }
                    KeyCode::Char('y') => {
                        let text = ed.yanked();
                        ed.path_anchor = None;
                        self.status = match clipboard::copy(&text) {
                            Ok(_) => t!("Copied {text}", text = text),
                            Err(e) => t!("Couldn't copy: {e}", e = e),
                        };
                    }
                    _ => {}
                },
                _ => {
                    if let Some(field) = ed.field() {
                        field.edit(key);
                    }
                }
            }
            return;
        }
        // "Delete this theme of yours?"
        if let Some(i) = d.confirm_delete_theme {
            match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => {
                    d.confirm_delete_theme = None;
                    self.delete_theme(i);
                }
                KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => d.confirm_delete_theme = None,
                _ => {}
            }
            return;
        }

        // Typing a folder's path.
        let page = d.page();
        if let Some(field) = &mut d.adding {
            let len = field.text.chars().count();
            match key.code {
                KeyCode::Esc => {
                    d.adding = None;
                    self.end_quick_settings();
                }
                KeyCode::Enter if page == RADIO => self.set_record_dir(),
                KeyCode::Enter if page == YOUTUBE => {
                    self.set_yt_profile();
                    self.end_quick_settings();
                }
                KeyCode::Enter => self.add_music_dir(),
                KeyCode::Tab => {
                    let files = page == YOUTUBE;
                    if settings_dialog::complete(field, files) == 0 {
                        d.error = Some(if files { t!("No file starts like that") } else { t!("No folder starts like that") }.into());
                    }
                }
                KeyCode::Char('u') if ctrl => *field = Field::default(),
                KeyCode::Char('a') if ctrl => field.cursor = 0,
                KeyCode::Char('e') if ctrl => field.cursor = len,
                KeyCode::Char(c) if !ctrl => field.insert(c.encode_utf8(&mut [0; 4])),
                KeyCode::Backspace => field.backspace(),
                KeyCode::Delete => field.delete(),
                KeyCode::Left => field.cursor = field.cursor.saturating_sub(1),
                KeyCode::Right => field.cursor = (field.cursor + 1).min(len),
                KeyCode::Home => field.cursor = 0,
                KeyCode::End => field.cursor = len,
                _ => {}
            }
            return;
        }
        // Choosing the YouTube profile.
        if let Some(picker) = &mut d.picker {
            match key.code {
                KeyCode::Char('j') | KeyCode::Down => picker.move_by(1),
                KeyCode::Char('k') | KeyCode::Up => picker.move_by(-1),
                KeyCode::Char('g') | KeyCode::Home => picker.move_by(isize::MIN / 2),
                KeyCode::Char('G') | KeyCode::End => picker.move_by(isize::MAX / 2),
                KeyCode::Enter | KeyCode::Char(' ') => self.choose_yt_profile(),
                KeyCode::Esc | KeyCode::Char('q' | 'h') | KeyCode::Left => d.picker = None,
                _ => {}
            }
            return self.end_quick_settings();
        }
        // "Delete the whole YouTube cache?"
        if d.confirm_clear {
            match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => self.clear_yt_cache(),
                KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => d.confirm_clear = false,
                _ => {}
            }
            return;
        }
        // "Remove this folder?"
        if let Some(i) = d.confirm_remove {
            match key.code {
                KeyCode::Char('y' | 'Y' | 'd') | KeyCode::Enter => {
                    d.confirm_remove = None;
                    self.remove_music_dir(i);
                }
                KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => d.confirm_remove = None,
                _ => {}
            }
            return;
        }

        let folders = self.music_dirs.len();
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.settings_dialog = None,
            // On a cached song, h / l scroll its name instead (Tab still
            // goes to the next tab).
            KeyCode::Char('h') | KeyCode::Left if d.page() == YOUTUBE && d.yt_selected().is_some() => d.scroll_yt(-4),
            KeyCode::Char('l') | KeyCode::Right if d.page() == YOUTUBE && d.yt_selected().is_some() => d.scroll_yt(4),
            KeyCode::Tab | KeyCode::Char('l') | KeyCode::Right => d.tab = (d.tab + 1) % TABS.len(),
            KeyCode::BackTab | KeyCode::Char('h') | KeyCode::Left => {
                d.tab = (d.tab + TABS.len() - 1) % TABS.len()
            }
            KeyCode::Char(c @ '1'..='5') => d.tab = c as usize - '1' as usize,
            // General: one list across its three sections.
            _ if matches!(d.page(), LIBRARY | RADIO | PLAYBACK)
                && matches!(
                    key.code,
                    KeyCode::Char('j' | 'k' | 'g' | 'G') | KeyCode::Down | KeyCode::Up | KeyCode::Home | KeyCode::End
                ) =>
            {
                let delta = match key.code {
                    KeyCode::Char('j') | KeyCode::Down => 1,
                    KeyCode::Char('k') | KeyCode::Up => -1,
                    KeyCode::Char('g') | KeyCode::Home => isize::MIN / 2,
                    _ => isize::MAX / 2,
                };
                d.move_general(delta, folders);
            }
            _ if d.page() == settings_dialog::LANGUAGE => match key.code {
                KeyCode::Char('j') | KeyCode::Down => d.language = (d.language + 1).min(i18n::Lang::ALL.len() - 1),
                KeyCode::Char('k') | KeyCode::Up => d.language = d.language.saturating_sub(1),
                KeyCode::Char('g') | KeyCode::Home => d.language = 0,
                KeyCode::Char('G') | KeyCode::End => d.language = i18n::Lang::ALL.len() - 1,
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let lang = i18n::Lang::ALL[d.language];
                    self.set_language(lang);
                }
                _ => {}
            },
            _ if d.page() == YOUTUBE => match key.code {
                KeyCode::Char('j') | KeyCode::Down => d.move_yt(1),
                KeyCode::Char('k') | KeyCode::Up => d.move_yt(-1),
                KeyCode::PageDown => d.move_yt(10),
                KeyCode::PageUp => d.move_yt(-10),
                KeyCode::Char('g') | KeyCode::Home => d.move_yt(isize::MIN / 2),
                KeyCode::Char('G') | KeyCode::End => d.move_yt(isize::MAX / 2),
                KeyCode::Enter | KeyCode::Char('e') if d.yt_row == PROFILE => {
                    d.picker = Some(settings_dialog::ProfilePicker::new(&self.yt_profile));
                }
                KeyCode::Char('d') | KeyCode::Delete if d.yt_row == PROFILE => {
                    if !self.yt_profile.is_empty() {
                        self.use_yt_profile(String::new());
                    }
                }
                KeyCode::Char('+' | '=') if d.yt_row == CLEAN => self.change_clean_days(1),
                KeyCode::Char('-') if d.yt_row == CLEAN => self.change_clean_days(-1),
                KeyCode::Char('d') | KeyCode::Delete if d.yt_row > CLEAN => self.delete_cached(),
                KeyCode::Char('D') if d.yt_cache.as_ref().is_some_and(|c| !c.is_empty()) => d.confirm_clear = true,
                KeyCode::Char('u') => d.yt_cache = None,
                KeyCode::Char('s') => d.next_yt_sort(),
                KeyCode::Char('S') => d.flip_yt_sort(),
                _ => {}
            },
            _ if d.page() == PLAYBACK && d.playback_row == settings_dialog::LARRY_ANIMATION => match key.code {
                KeyCode::Enter | KeyCode::Char(' ' | '+' | '=' | '-' | 'd') | KeyCode::Delete => self.toggle_larry(),
                _ => {}
            },
            _ if d.page() == PLAYBACK => match key.code {
                KeyCode::Char('+' | '=') => self.change_fade(1),
                KeyCode::Char('-') => self.change_fade(-1),
                KeyCode::Char('d') | KeyCode::Delete => self.change_fade(i32::MIN / 2),
                _ => {}
            },
            _ if d.page() == RADIO => match key.code {
                KeyCode::Enter | KeyCode::Char('e') if d.radio_row == RECORD_DIR => {
                    let dir = self.record_dir.clone().unwrap_or_else(radio::record::default_dir);
                    d.adding = Some(Field::new(&settings_dialog::tilde(&dir)));
                }
                KeyCode::Char('d') | KeyCode::Delete if d.radio_row == RECORD_DIR => {
                    self.record_dir = None;
                    let dir = settings_dialog::tilde(&radio::record::default_dir());
                    self.status = t!("Recordings go to {dir} (the default)", dir = dir);
                }
                KeyCode::Char('+' | '=') | KeyCode::Enter if d.radio_row == BACK_MINUTES => {
                    self.change_back_minutes(1)
                }
                KeyCode::Char('-') if d.radio_row == BACK_MINUTES => self.change_back_minutes(-1),
                _ => {}
            },
            _ if d.page() == THEME => match key.code {
                KeyCode::Char('j') | KeyCode::Down => d.move_theme(1),
                KeyCode::Char('k') | KeyCode::Up => d.move_theme(-1),
                KeyCode::PageDown => d.move_theme(10),
                KeyCode::PageUp => d.move_theme(-10),
                KeyCode::Char('g') | KeyCode::Home => d.move_theme(isize::MIN / 2),
                KeyCode::Char('G') | KeyCode::End => d.move_theme(isize::MAX / 2),
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let pick = d.theme;
                    self.apply_theme(pick);
                }
                KeyCode::Char('i') => self.set_glyphs(self.glyphs.next()),
                KeyCode::Char('n') => {
                    d.theme_edit = Some(ThemeEditor::new(themes_dir, t!("My theme"), None))
                }
                KeyCode::Char('c') => {
                    let from = theme::get(d.theme);
                    d.theme_edit = Some(ThemeEditor::new(themes_dir, &t!("{name} copy", name = from.name), Some(from)));
                }
                KeyCode::Char('e') | KeyCode::Char('d') | KeyCode::Delete => {
                    let th = theme::get(d.theme);
                    if th.file.is_none() {
                        d.error = Some(t!("{name} is built in, so it can't be changed: c makes a copy you can", name = th.name));
                    } else if key.code == KeyCode::Char('e') {
                        d.theme_edit = Some(ThemeEditor::edit(themes_dir, th));
                    } else {
                        d.confirm_delete_theme = Some(d.theme);
                    }
                }
                _ => {}
            },
            _ if d.page() == LIBRARY => match key.code {
                KeyCode::Char('a') => d.adding = Some(Field::new("~/")),
                KeyCode::Enter if d.folder == folders => d.adding = Some(Field::new("~/")),
                KeyCode::Char('d') | KeyCode::Delete if d.folder < folders => {
                    if folders == 1 {
                        d.error = Some(t!("That's the only folder; add another one first").into());
                    } else {
                        d.confirm_remove = Some(d.folder);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Enter in the recordings folder's field. Empty, or the default
    /// folder itself, means the default (so it follows ~/Music if that moves).
    fn set_record_dir(&mut self) {
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(field) = &d.adding else { return };
        let tilde = settings_dialog::tilde;
        if field.text.trim().is_empty() {
            d.adding = None;
            self.record_dir = None;
            self.status = format!("Recordings go to {} (the default)", tilde(&radio::record::default_dir()));
            return;
        }
        let path = settings_dialog::expand(&field.text);
        if path.exists() && !path.is_dir() {
            d.error = Some(t!("{path} is a file, not a folder", path = tilde(&path)));
            return;
        }
        d.adding = None;
        let note = if path.is_dir() { "" } else { t!(" (created on the first recording)") };
        self.status = t!("Recordings go to {folder}{note}", folder = tilde(&path), note = note);
        self.record_dir = (path != radio::record::default_dir()).then_some(path);
    }

    /// `-` / `+` on "From back": minutes R reaches back, 1 to the most
    /// the radio keeps.
    fn change_back_minutes(&mut self, delta: i32) {
        let max = radio::record::MAX_BACK_MINUTES as i32;
        self.record_back_minutes = (self.record_back_minutes as i32 + delta).clamp(1, max) as u32;
        let note = if self.live.is_some() { t!(" · from the next station you tune in") } else { "" };
        self.status = t!("R records from {minutes} min back{note}", minutes = self.record_back_minutes, note = note);
    }

    /// Enter on "Larry moves": his blinks and smiles on or off.
    fn toggle_larry(&mut self) {
        self.larry_animation = !self.larry_animation;
        self.status = if self.larry_animation {
            t!("Larry blinks and smiles while music plays").into()
        } else {
            t!("Larry keeps still").into()
        };
    }

    /// `-` / `+` on a Playback row: `delta` tenths of a second, 0 to 5 s.
    fn change_fade(&mut self, delta: i32) {
        let Some(d) = &self.settings_dialog else { return };
        let crossfade = d.playback_row == settings_dialog::CROSSFADE;
        let v = if crossfade { &mut self.crossfade } else { &mut self.fade_out };
        *v = (*v as i32).saturating_add(delta).clamp(0, settings::MAX_FADE as i32) as u16;
        let secs = settings::tenths(*v);
        self.status = match (crossfade, *v) {
            (true, 0) => t!("Crossfade off").into(),
            (true, _) => t!("Crossfade {secs} s", secs = secs),
            (false, 0) => t!("Pause and stop at once (no fade out)").into(),
            (false, _) => t!("Fade out {secs} s on pause and stop", secs = secs),
        };
    }

    fn apply_theme(&mut self, i: usize) {
        self.theme = i;
        self.status = t!("Theme: {name}", name = self.t().name);
    }

    /// `~/.config/tuinamp/themes/`.
    fn themes_dir(&self) -> PathBuf {
        theme::user_dir(&self.settings_files.config_dir())
    }

    /// Read your themes again after one was saved or deleted, keeping the
    /// theme in use (by name: `renamed` is its new one, if it changed) and
    /// selecting `select` in the list. Gives the first file that couldn't
    /// be read, if any.
    fn reload_themes(&mut self, renamed: Option<(&str, &str)>, select: Option<&str>) -> Option<String> {
        let mut current = self.t().name.to_string();
        if let Some((old, new)) = renamed
            && old == current
        {
            current = new.to_string();
            if let Err(e) = settings::rename_theme(&self.settings_files, old, new) {
                return Some(t!("Couldn't save settings: {e}", e = e));
            }
        }
        let problems = theme::load_user(&self.themes_dir());
        self.theme = theme::named(&current).unwrap_or(0);
        if let Some(d) = &mut self.settings_dialog {
            d.theme = select.and_then(theme::named).unwrap_or(self.theme);
        }
        problems.into_iter().next()
    }

    /// Enter in the theme editor: write the file and use the new colors.
    fn save_theme_edit(&mut self) {
        let Some(ed) = self.settings_dialog.as_mut().and_then(|d| d.theme_edit.as_mut()) else { return };
        let name = ed.name.text.trim().to_string();
        let taken = theme::named(&name).is_some_and(|i| Some(theme::get(i).name.as_ref()) != ed.editing.as_deref());
        let colors = ed.parsed();
        let err = if name.is_empty() {
            Some(t!("Give it a name").to_string())
        } else if taken {
            Some(t!("There's already a theme called {name}", name = name))
        } else {
            colors.err().map(|role| t!("{role} isn't a color like #89b4fa", role = role))
        };
        if let Some(e) = err {
            ed.error = Some(e);
            return;
        }
        let path = ed.path();
        let text = theme::file_text(&name, &colors.expect("checked above"));
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, text));
        if let Err(e) = written {
            ed.error = Some(t!("Couldn't save {file}: {e}", file = path.display(), e = e));
            return;
        }
        let old = ed.editing.clone();
        if let Some(d) = &mut self.settings_dialog {
            d.theme_edit = None;
        }
        let problem = self.reload_themes(old.as_deref().map(|o| (o, name.as_str())), Some(&name));
        self.status =
            problem.unwrap_or_else(|| t!("Saved the theme {name} to {file}", name = name, file = settings_dialog::tilde(&path)));
    }

    /// `y` on "Delete this theme?": remove its file.
    fn delete_theme(&mut self, i: usize) {
        let th = theme::get(i);
        let Some(path) = &th.file else { return };
        if let Err(e) = std::fs::remove_file(path) {
            self.status = t!("Couldn't delete {file}: {e}", file = path.display(), e = e);
            return;
        }
        let name = th.name.to_string();
        let problem = self.reload_themes(None, None);
        self.status = problem.unwrap_or_else(|| t!("Deleted the theme {name}", name = name));
    }

    /// Settings → Language: every text in it from the next frame on.
    fn set_language(&mut self, lang: i18n::Lang) {
        i18n::set(lang);
        self.status = lang.name().to_string();
    }

    fn set_glyphs(&mut self, mode: glyphs::Mode) {
        self.glyphs = mode;
        self.status = t!("Icons: {icons}", icons = mode.label());
    }

    /// Enter in the path field: check the folder, add it, rescan.
    fn add_music_dir(&mut self) {
        let Some(d) = &mut self.settings_dialog else { return };
        let Some(field) = &d.adding else { return };
        let path = settings_dialog::expand(&field.text);
        let err = if field.text.trim().is_empty() {
            Some(t!("Type a folder's path").to_string())
        } else if !path.is_dir() {
            Some(t!("{path} isn't a folder", path = settings_dialog::tilde(&path)))
        } else {
            // Overlapping folders would scan the same files twice over.
            let tilde = settings_dialog::tilde;
            self.music_dirs.iter().find_map(|have| {
                if *have == path {
                    Some(t!("Already in the list").to_string())
                } else if path.starts_with(have) {
                    Some(t!("Already scanned, as part of {folder}", folder = tilde(have)))
                } else if have.starts_with(&path) {
                    Some(t!("{folder} is inside it; remove that one first", folder = tilde(have)))
                } else {
                    None
                }
            })
        };
        if let Some(e) = err {
            d.error = Some(e);
            return;
        }
        d.adding = None;
        self.status = t!("Added {folder} · scanning", folder = settings_dialog::tilde(&path));
        self.music_dirs.push(path);
        d.folder = self.music_dirs.len() - 1;
        self.use_music_dirs();
    }

    fn remove_music_dir(&mut self, i: usize) {
        if i >= self.music_dirs.len() || self.music_dirs.len() == 1 {
            return;
        }
        let gone = self.music_dirs.remove(i);
        self.status = t!("Removed {folder} · scanning", folder = settings_dialog::tilde(&gone));
        if let Some(d) = &mut self.settings_dialog {
            d.folder = d.folder.min(self.music_dirs.len() - 1);
        }
        self.use_music_dirs();
    }

    /// The saved folders changed: scan those from now on. The scan drops
    /// tracks from folders no longer listed and reads the new ones.
    fn use_music_dirs(&mut self) {
        self.roots = self.music_dirs.clone();
        self.roots_from_cli = false;
        self.rescan();
    }

    /// Each saved folder with its track count, for the Library tab.
    fn folder_info(&self) -> Vec<FolderInfo> {
        let mut counts = vec![0; self.music_dirs.len()];
        for item in &self.lib.items {
            if let Some(i) = self.music_dirs.iter().position(|d| item.track.path.starts_with(d)) {
                counts[i] += 1;
            }
        }
        self.music_dirs
            .iter()
            .zip(counts)
            .map(|(path, tracks)| FolderInfo { path: path.clone(), tracks, exists: path.is_dir() })
            .collect()
    }

    /// A tap in the Settings dialog: select a row; tap it again to use it.
    fn on_settings_tap(&mut self, hit: Hit) {
        use settings_dialog::{LIBRARY, PLAYBACK, RADIO, RECORD_DIR, THEME, YOUTUBE};
        let folders = self.music_dirs.len();
        let Some(d) = &mut self.settings_dialog else { return };
        if let (Some(picker), Hit::SettingsRow(i)) = (&mut d.picker, hit) {
            if i < picker.rows() {
                if picker.row == i {
                    self.choose_yt_profile();
                    self.end_quick_settings();
                } else {
                    picker.row = i;
                }
            }
            return;
        }
        if d.adding.is_some() || d.confirm_remove.is_some() || d.confirm_clear || d.picker.is_some() {
            return;
        }
        match hit {
            Hit::SettingsTab(i) => d.tab = i,
            Hit::SettingsRow(i) if d.page() == settings_dialog::LANGUAGE => {
                if d.language == i {
                    self.set_language(i18n::Lang::ALL[i]);
                } else {
                    d.language = i;
                }
            }
            Hit::SettingsRow(i) if d.page() == YOUTUBE => {
                if d.yt_row == i && i == settings_dialog::PROFILE {
                    d.picker = Some(settings_dialog::ProfilePicker::new(&self.yt_profile));
                }
                d.yt_row = i;
            }
            Hit::SettingsGlyphs(mode) => self.set_glyphs(mode),
            Hit::SettingsRow(i) if d.page() == THEME => {
                if d.theme == i {
                    self.apply_theme(i);
                } else {
                    d.theme = i;
                }
            }
            // General: rows count across its three sections. A tap on
            // the selected one acts on it, where that does something.
            Hit::SettingsRow(i) if matches!(d.page(), LIBRARY | RADIO | PLAYBACK) => {
                let again = d.general_row(folders) == i;
                d.select_general(i, folders);
                if !again {
                    return;
                }
                if d.section == LIBRARY && d.folder == folders {
                    d.adding = Some(Field::new("~/"));
                } else if d.section == RADIO && d.radio_row == RECORD_DIR {
                    let dir = self.record_dir.clone().unwrap_or_else(radio::record::default_dir);
                    d.adding = Some(Field::new(&settings_dialog::tilde(&dir)));
                } else if d.section == PLAYBACK && d.playback_row == settings_dialog::LARRY_ANIMATION {
                    self.toggle_larry();
                }
            }
            _ => {}
        }
    }

    /// `g c`: show the current track where it's playing from: its row in
    /// the playlist, or in the Tracks pane when played from the library.
    fn go_to_current(&mut self) {
        let path = match &self.play_from {
            PlayFrom::Playlist => {
                let Some(cur) = self.playlist.current else {
                    self.status = t!("Nothing playing").into();
                    return;
                };
                self.focus = Focus::Playlist;
                self.playlist_tab = 0;
                self.playlist_state.select(Some(cur));
                return;
            }
            PlayFrom::Library(q) => match q.current_entry() {
                Some(e) => e.path.clone(),
                None => return,
            },
            // Playing a track marked to play next: Now Playing shows it.
            PlayFrom::Queue => {
                self.side.now_playing = true;
                self.side.playlists = false;
                self.focus = Focus::Player;
                return;
            }
        };
        if let Some(id) = youtube::id_of(&path) {
            return self.go_to_current_song(id.to_string());
        }
        let Some(item) = self.lib.items.iter().position(|it| it.track.path == path) else {
            self.status = t!("The current track isn't in the library any more").into();
            return;
        };
        match self.browser.reveal(&self.lib, item) {
            Some(dropped_search) => {
                self.main_tab = 0;
                self.focus = Focus::Library(2);
                if dropped_search {
                    self.status = t!("Search cleared to show the current track").into();
                }
            }
            None => self.status = t!("Can't find the current track in the library").into(),
        }
    }

    /// `g c` on a YouTube song: its row in the Youtube tab's results (the
    /// open list or the search it was played from). A filter hiding it
    /// is cleared.
    fn go_to_current_song(&mut self, id: String) {
        if !self.yt_results.iter().any(|s| s.id == id) {
            if !self.yt_all.iter().any(|s| s.id == id) {
                self.status = t!("The current song isn't in the Youtube tab's results any more").into();
                return;
            }
            self.yt_filter.clear();
            self.filter_yt_songs();
            self.status = t!("Filter cleared to show the current song").into();
        }
        let at = self.yt_results.iter().position(|s| s.id == id);
        self.main_tab = 2;
        self.focus = Focus::Library(self.last_lib_pane);
        self.yt_side = false;
        self.yt_typing = false;
        self.yt_filtering = None;
        self.yt_state.select(at);
    }

    /// `Space p c`: empty the playlist. A track playing from it keeps
    /// going on its own, and playback stops when it ends.
    fn clear_playlist(&mut self) {
        let n = self.playlist.len();
        if n == 0 {
            self.status = t!("The playlist is already empty").into();
            return;
        }
        self.detach_playing();
        self.playlist = Playlist::default();
        self.playlist_state.select(None);
        *self.playlist_state.offset_mut() = 0;
        self.status = t!("Cleared the playlist ({n} tracks)", n = n);
    }

    /// `Space p x`: close the playlist: empty it and go back to Untitled,
    /// so what you add next doesn't end up in the saved one. Unlike
    /// `Space p c`, which empties it but keeps it the same saved playlist.
    /// Asks first if that loses unsaved changes (`confirmed` once it has).
    fn close_playlist(&mut self, confirmed: bool) {
        if self.playlist.is_empty() && self.playlist_name.is_none() {
            self.status = t!("No playlist to close").into();
            return;
        }
        if !confirmed && self.playlist_dirty() && !self.playlist.is_empty() {
            self.confirm = Some(Confirm::Close);
            return;
        }
        self.detach_playing();
        self.playlist = Playlist::default();
        self.playlist_saved.clear();
        self.playlist_state.select(None);
        *self.playlist_state.offset_mut() = 0;
        let name = self.playlist_name.take().unwrap_or_else(|| t!("Untitled").into());
        self.status = t!("Closed “{name}”", name = name);
    }

    /// Before the playlist is replaced: a track playing from it keeps
    /// going on its own, and playback stops when it ends.
    fn detach_playing(&mut self) {
        if let PlayFrom::Playlist = self.play_from
            && let Some(e) = self.playlist.current_entry()
            && Some(&e.path) == self.loaded.as_ref()
        {
            let mut q = Playlist::default();
            q.add([e.clone()]);
            q.current = Some(0);
            self.play_from = PlayFrom::Library(q);
        }
    }

    /// `/` in the playlist: find a track by title, artist or album, like
    /// vim's search: the cursor jumps to the first match as you type, and
    /// `n` / `N` go on to the next / previous one afterwards. Unlike the
    /// library's search, nothing is hidden.
    fn start_pl_search(&mut self) {
        self.pl_searching = Some(self.playlist_state.selected());
        self.pl_query.clear();
    }

    fn on_pl_search_key(&mut self, code: KeyCode) {
        let Some(start) = self.pl_searching else { return };
        match code {
            KeyCode::Enter => {
                self.pl_searching = None;
                if !self.pl_query.is_empty() {
                    self.status = self.match_count();
                }
                return;
            }
            // Back where it was, no search kept.
            KeyCode::Esc => {
                self.pl_searching = None;
                self.pl_query.clear();
                self.playlist_state.select(start);
                return;
            }
            KeyCode::Backspace => {
                self.pl_query.pop();
            }
            KeyCode::Char(c) => self.pl_query.push(c),
            _ => return,
        }
        // Each key searches again from where the search started.
        let from = start.unwrap_or(0);
        match self.find_in_playlist(from, true, true) {
            Some(i) => self.playlist_state.select(Some(i)),
            None => self.playlist_state.select(start),
        }
    }

    /// Whether playlist row `i` matches the search: its title, artist or
    /// album contains it, ignoring case and accents.
    fn pl_matches(&self, i: usize, needle: &str) -> bool {
        let e = &self.playlist.entries[i];
        [&e.title, &e.artist, &e.album].iter().any(|f| library::normalize(f).contains(needle))
    }

    /// The first match from row `from`, going down (or up), wrapping
    /// around. `here` counts `from` itself.
    fn find_in_playlist(&self, from: usize, down: bool, here: bool) -> Option<usize> {
        let n = self.playlist.len();
        let needle = library::normalize(&self.pl_query);
        if n == 0 || needle.is_empty() {
            return None;
        }
        let first = if here { 0 } else { 1 };
        (first..n + first)
            .map(|k| if down { (from + k) % n } else { (from + n * 2 - k) % n })
            .find(|&i| self.pl_matches(i, &needle))
    }

    /// `n` / `N`: the next / previous match of the playlist search.
    fn next_match(&mut self, down: bool) {
        if self.pl_query.is_empty() {
            self.status = t!("Nothing to repeat: / in the playlist searches it").into();
            return;
        }
        let from = self.playlist_state.selected().unwrap_or(0);
        match self.find_in_playlist(from, down, false) {
            Some(i) => {
                self.focus = Focus::Playlist;
                self.playlist_tab = 0;
                self.playlist_state.select(Some(i));
                self.status = self.match_count();
            }
            None => self.status = t!("No match for “{query}”", query = self.pl_query),
        }
    }

    /// "Match 2 of 5", for the row the cursor is on.
    fn match_count(&self) -> String {
        let needle = library::normalize(&self.pl_query);
        let matches: Vec<usize> = (0..self.playlist.len()).filter(|&i| self.pl_matches(i, &needle)).collect();
        let at = self.playlist_state.selected().and_then(|c| matches.iter().position(|&m| m == c));
        match (at, matches.len()) {
            (_, 0) => t!("No match for “{query}”", query = self.pl_query),
            (Some(k), n) => t!("Match {k} of {n} for “{query}”", k = k + 1, n = n, query = self.pl_query),
            (None, n) => t!("{n} matches for “{query}”", n = n, query = self.pl_query),
        }
    }

    fn start_search(&mut self) {
        self.main_tab = 0;
        self.searching = true;
        if !matches!(self.focus, Focus::Library(_)) {
            self.focus = Focus::Library(0);
        }
    }

    fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Playlist => Repeat::Single,
            Repeat::Single => Repeat::Off,
            Repeat::Off => Repeat::Playlist,
        }
    }

    // ───────────────────────────── play queue ─────────────────────────────

    /// Playing a queued track right now (it's the queue's first one).
    fn queue_playing(&self) -> bool {
        matches!(self.play_from, PlayFrom::Queue)
    }

    /// `e`: add what's selected to the end of the queue. Like `p`, but it
    /// plays next, before the playlist goes on, and leaves once played.
    fn enqueue(&mut self) {
        let b = &self.browser;
        let lib = &self.lib;
        let from_lib = |rows: Vec<usize>| -> Vec<Entry> {
            rows.into_iter().map(|i| Entry::from_item(&lib.items[i])).collect()
        };
        let mut step_down = false;
        let entries = match self.focus {
            Focus::Library(_) if self.main_tab == 2 => {
                step_down = true;
                self.selected_song_entry().into_iter().collect()
            }
            Focus::Library(_) if self.main_tab != 0 => return,
            Focus::Library(2) => match &self.visual {
                Some(v) => from_lib(v.rows(b.sel[2]).into_iter().filter_map(|r| b.tracks.get(r).copied()).collect()),
                None => {
                    step_down = true;
                    from_lib(b.tracks.get(b.sel[2]).copied().into_iter().collect())
                }
            },
            Focus::Library(_) => from_lib(b.tracks.clone()),
            Focus::Playlist if self.playlist_tab == 0 => {
                step_down = self.pl_visual.is_none();
                self.pl_rows().into_iter().filter_map(|i| self.playlist.entries.get(i)).cloned().collect()
            }
            Focus::Playlist if self.playlist_tab == 1 => {
                let Some(path) = self.selected_saved().map(|s| s.path.clone()) else { return };
                match self.read_saved(&path) {
                    Ok((entries, _)) => entries,
                    Err(e) => {
                        self.status = t!("Couldn't read the playlist: {e}", e = e);
                        return;
                    }
                }
            }
            _ => {
                self.status = t!("Nothing to play next here").into();
                return;
            }
        };
        // revamp-ui: "play next". The queue is no longer shown; it's what
        // plays before the rest goes on. These go after the ones marked
        // already, so marking tracks one after the other keeps their
        // order; ones marked already stay where they are.
        let total = entries.len();
        let first = entries.first().map(|e| e.title.clone());
        // `add` makes the first track "current" in an empty list; in the
        // queue only the track playing from it is.
        let current = self.play_queue.current;
        self.prefetch(&entries);
        let n = self.play_queue.add(entries);
        self.play_queue.current = current;
        self.status = match (total, n, first) {
            (0, _, _) => t!("Nothing to play next").into(),
            (1, 0, Some(t)) => t!("“{t}” is marked to play next already", t = t),
            (_, 0, _) => t!("All of them are marked to play next already").into(),
            (1, _, Some(t)) => t!("Plays next: “{t}”", t = t),
            (_, n, _) => t!("{n} tracks play next", n = n),
        };
        self.visual = None;
        self.pl_visual = None;
        if step_down {
            match self.focus {
                Focus::Library(_) if self.main_tab == 2 => {
                    move_table(&mut self.yt_state, self.yt_results.len(), 1)
                }
                Focus::Library(2) => self.browser.move_selection(&self.lib, 2, 1),
                _ => move_table(&mut self.playlist_state, self.playlist.len(), 1),
            }
        }
    }

    /// Enter on the Queue tab: play that one now. The queued track that
    /// was playing counts as played (it leaves); the rest keep their order.
    fn play_queued(&mut self, i: usize) {
        if i >= self.play_queue.len() {
            return;
        }
        if self.queue_playing() {
            if i == 0 {
                return self.toggle_play();
            }
            self.play_queue.entries.remove(0);
            let e = self.play_queue.entries.remove(i - 1);
            self.play_queue.entries.insert(0, e);
        } else {
            let e = self.play_queue.entries.remove(i);
            self.play_queue.entries.insert(0, e);
            self.resume_from = Some(std::mem::replace(&mut self.play_from, PlayFrom::Queue));
        }
        self.queue_state.select(Some(0));
        self.play_queued_first(true);
    }

    /// `␣ q c` / Clear: empty the queue. A queued track that's playing
    /// finishes first.
    fn clear_queue(&mut self) {
        let keep = self.queue_playing() as usize;
        let n = self.play_queue.len().saturating_sub(keep);
        if n == 0 {
            self.status = t!("The queue is already empty").into();
            return;
        }
        self.play_queue.entries.truncate(keep);
        self.queue_state.select((keep > 0).then_some(0));
        self.status = if n == 1 {
            t!("Cleared the queue (1 track)").to_string()
        } else {
            t!("Cleared the queue ({n} tracks)", n = n)
        };
    }

    // ───────────────────────────── saved playlists ─────────────────────────────

    /// Changed since it was loaded or saved. An Untitled playlist counts
    /// as changed as soon as it has tracks.
    fn playlist_dirty(&self) -> bool {
        match self.playlist_name {
            None => !self.playlist.is_empty(),
            Some(_) => !self.playlist.entries.iter().map(|e| &e.path).eq(self.playlist_saved.iter()),
        }
    }

    /// Read the playlists folder again, keeping the selection on `select`
    /// (a name) if given, else near where it was.
    fn refresh_saved(&mut self, select: Option<&str>) {
        self.saved = saved::list(&self.playlists_dir);
        let n = self.saved.len();
        let at = select
            .and_then(|name| self.saved.iter().position(|s| s.name == name))
            .or(self.saved_state.selected().map(|i| i.min(n.saturating_sub(1))));
        self.saved_state.select(if n == 0 { None } else { at.or(Some(0)) });
    }

    fn selected_saved(&self) -> Option<&saved::SavedList> {
        self.saved_state.selected().and_then(|i| self.saved.get(i))
    }

    /// Ctrl+s / `␣ p s` / Save: write over the playlist it came from. An
    /// Untitled one asks for a name instead.
    fn save_playlist(&mut self) {
        match self.playlist_name.clone() {
            None => self.open_save_as(),
            Some(_) if !self.playlist_dirty() => self.status = t!("No changes to save").into(),
            Some(name) => {
                self.write_playlist(&name);
            }
        }
    }

    /// `␣ p a` / Save as: ask for a name.
    fn open_save_as(&mut self) {
        if self.playlist.is_empty() {
            self.status = t!("The playlist is empty: add some tracks first").into();
            return;
        }
        self.name_dialog = Some(NameDialog {
            field: Field::new(self.playlist_name.as_deref().unwrap_or("")),
            rename: None,
            replace: None,
            error: None,
        });
    }

    /// `R` / Rename on the Manage tab.
    fn open_rename(&mut self) {
        let Some(name) = self.selected_saved().map(|s| s.name.clone()) else { return };
        self.name_dialog = Some(NameDialog {
            field: Field::new(&name),
            rename: Some(name),
            replace: None,
            error: None,
        });
    }

    /// Save the playlist as `name`; it becomes the one it's "from".
    fn write_playlist(&mut self, name: &str) -> bool {
        match saved::write(&self.playlists_dir, name, &self.playlist.entries) {
            Ok(_) => {
                self.playlist_name = Some(name.to_string());
                self.playlist_saved = self.playlist.entries.iter().map(|e| e.path.clone()).collect();
                self.refresh_saved(Some(name));
                let n = self.playlist.len();
                self.status = if n == 1 {
                    t!("Saved “{name}” · 1 track", name = name)
                } else {
                    t!("Saved “{name}” · {n} tracks", name = name, n = n)
                };
                true
            }
            Err(e) => {
                self.status = t!("Couldn't save “{name}”: {e}", name = name, e = e);
                false
            }
        }
    }

    /// Keys while the name dialog is open.
    fn on_name_key(&mut self, key: KeyEvent) {
        let Some(d) = &mut self.name_dialog else { return };
        if d.replace.is_some() {
            match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => self.submit_name(true),
                KeyCode::Char('n' | 'N') | KeyCode::Esc => d.replace = None,
                _ => {}
            }
            return;
        }
        d.error = None;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let field = &mut d.field;
        let len = field.text.chars().count();
        match key.code {
            KeyCode::Esc => self.name_dialog = None,
            KeyCode::Enter => self.submit_name(false),
            KeyCode::Char('u') if ctrl => *field = Field::default(),
            KeyCode::Char('a') if ctrl => field.cursor = 0,
            KeyCode::Char('e') if ctrl => field.cursor = len,
            KeyCode::Char(c) if !ctrl => field.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => field.backspace(),
            KeyCode::Delete => field.delete(),
            KeyCode::Left => field.cursor = field.cursor.saturating_sub(1),
            KeyCode::Right => field.cursor = (field.cursor + 1).min(len),
            KeyCode::Home => field.cursor = 0,
            KeyCode::End => field.cursor = len,
            _ => {}
        }
    }

    /// Enter in the name dialog. `replace`: the user said yes to writing
    /// over a playlist with that name.
    fn submit_name(&mut self, replace: bool) {
        let Some(d) = &mut self.name_dialog else { return };
        let name = match saved::clean_name(&d.field.text) {
            Ok(n) => n,
            Err(e) => {
                d.error = Some(e);
                return;
            }
        };
        // Names are compared ignoring case, so "Mix" and "mix" don't end
        // up as two files that look the same.
        let taken = self
            .saved
            .iter()
            .find(|s| s.name.to_lowercase() == name.to_lowercase())
            .map(|s| (s.name.clone(), s.path.clone()));
        match d.rename.clone() {
            Some(old) => {
                if name == old {
                    self.name_dialog = None;
                    return;
                }
                if let Some((other, _)) = taken.as_ref().filter(|(n, _)| *n != old) {
                    d.error = Some(t!("There's already a playlist called “{other}”", other = other));
                    return;
                }
                let from = saved::file_for(&self.playlists_dir, &old);
                let to = saved::file_for(&self.playlists_dir, &name);
                if let Err(e) = std::fs::rename(&from, &to) {
                    d.error = Some(t!("Couldn't rename it: {e}", e = e));
                    return;
                }
                self.name_dialog = None;
                if self.playlist_name.as_deref() == Some(old.as_str()) {
                    self.playlist_name = Some(name.clone());
                }
                self.refresh_saved(Some(&name));
                self.status = t!("Renamed “{old}” to “{name}”", old = old, name = name);
            }
            None => {
                let same = self.playlist_name.as_deref() == taken.as_ref().map(|(n, _)| n.as_str());
                if let Some((other, _)) = &taken
                    && !replace
                    && !same
                {
                    d.replace = Some(other.clone());
                    return;
                }
                if self.write_playlist(&name) {
                    // Replaced one spelled differently: drop the old file.
                    if let Some((other, path)) = taken
                        && other != name
                    {
                        let _ = std::fs::remove_file(path);
                        self.refresh_saved(Some(&name));
                    }
                    self.name_dialog = None;
                }
            }
        }
    }

    /// A saved playlist's tracks, and how many of their files are missing.
    fn read_saved(&self, path: &std::path::Path) -> std::io::Result<(Vec<Entry>, usize)> {
        let items = saved::read(path)?;
        // YouTube songs that aren't downloaded yet aren't missing: they're
        // fetched when they play.
        let missing = items.iter().filter(|i| !i.path.exists() && !youtube::is_youtube(&i.path)).count();
        let by_path: HashMap<&PathBuf, &library::Item> =
            self.lib.items.iter().map(|it| (&it.track.path, it)).collect();
        let entries = items
            .into_iter()
            .map(|item| match by_path.get(&item.path) {
                Some(it) => Entry::from_item(it),
                None => {
                    // Not in the library: what the file says about it.
                    let (artist, title) = match &item.label {
                        Some(l) => saved::split_label(l),
                        None => (String::new(), file_name(&item.path)),
                    };
                    Entry {
                        title,
                        artist,
                        album: String::new(),
                        duration_ms: item.secs.unwrap_or(0) as u32 * 1000,
                        bitrate: None,
                        sample_rate: None,
                        path: item.path,
                    }
                }
            })
            .collect();
        Ok((entries, missing))
    }

    /// Enter / Load (replace the playlist) or `a` / Append on the Manage tab.
    fn load_saved(&mut self, append: bool, confirmed: bool) {
        let Some(list) = self.selected_saved() else { return };
        let (name, path) = (list.name.clone(), list.path.clone());
        if !append && !confirmed && self.playlist_dirty() && !self.playlist.is_empty() {
            self.confirm = Some(Confirm::Load(name));
            return;
        }
        let (entries, missing) = match self.read_saved(&path) {
            Ok(r) => r,
            Err(e) => {
                self.status = t!("Couldn't read “{name}”: {e}", name = name, e = e);
                return;
            }
        };
        let missing_note = match missing {
            0 => String::new(),
            n => t!(" · {n} missing", n = n),
        };
        if append {
            let n = self.playlist.add(entries);
            self.status = t!("Added {n} tracks from “{name}”{missing_note}", n = n, name = name, missing_note = missing_note);
            if self.playlist_state.selected().is_none() {
                self.playlist_state.select(self.playlist.current);
            }
            return;
        }
        self.detach_playing();
        self.playlist = Playlist::default();
        self.playlist.add(entries);
        self.playlist_name = Some(name.clone());
        self.playlist_saved = self.playlist.entries.iter().map(|e| e.path.clone()).collect();
        self.playlist_state.select((!self.playlist.is_empty()).then_some(0));
        *self.playlist_state.offset_mut() = 0;
        self.go_to_tab(0);
        let n = self.playlist.len();
        self.status = if n == 1 {
            t!("Loaded “{name}” · 1 track", name = name) + &missing_note
        } else {
            t!("Loaded “{name}” · {n} tracks", name = name, n = n) + &missing_note
        };
    }

    /// `d` / Delete on the Manage tab: ask first.
    fn ask_delete_saved(&mut self) {
        if let Some(name) = self.selected_saved().map(|s| s.name.clone()) {
            self.confirm = Some(Confirm::Delete(name));
        }
    }

    fn on_confirm_key(&mut self, code: KeyCode) {
        let Some(c) = self.confirm.take() else { return };
        let yes = matches!(code, KeyCode::Char('y' | 'Y') | KeyCode::Enter);
        let no = matches!(code, KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc);
        if !yes {
            if !no {
                self.confirm = Some(c); // some other key: keep asking
            }
            return;
        }
        match c {
            Confirm::Load(_) => self.load_saved(false, true),
            Confirm::Close => self.close_playlist(true),
            Confirm::Delete(name) => {
                match std::fs::remove_file(saved::file_for(&self.playlists_dir, &name)) {
                    Ok(()) => {
                        // The playlist itself stays; it's Untitled now.
                        if self.playlist_name.as_deref() == Some(name.as_str()) {
                            self.playlist_name = None;
                        }
                        self.status = t!("Deleted “{name}”", name = name);
                    }
                    Err(e) => self.status = t!("Couldn't delete “{name}”: {e}", name = name, e = e),
                }
                self.refresh_saved(None);
            }
        }
    }

    fn press(&mut self, b: PlButton) {
        match b {
            PlButton::Save => self.save_playlist(),
            PlButton::SaveAs => self.open_save_as(),
            PlButton::Load => self.load_saved(false, false),
            PlButton::Append => self.load_saved(true, false),
            PlButton::Rename => self.open_rename(),
            PlButton::Delete => self.ask_delete_saved(),
            PlButton::ClearQueue => self.clear_queue(),
        }
    }

    // ───────────────────────────── tag editor ─────────────────────────────

    /// The files `i` edits, depending on where you are: the track, the
    /// VISUAL selection, or everything an artist or album holds.
    fn tag_targets(&self) -> Vec<PathBuf> {
        let b = &self.browser;
        let path = |i: &usize| self.lib.items[*i].track.path.clone();
        match self.focus {
            Focus::Library(_) if self.main_tab != 0 => Vec::new(),
            Focus::Library(2) => match &self.visual {
                Some(v) => v
                    .rows(b.sel[2])
                    .into_iter()
                    .filter_map(|r| b.tracks.get(r))
                    .map(path)
                    .collect(),
                None => b.tracks.get(b.sel[2]).map(path).into_iter().collect(),
            },
            Focus::Library(_) => b.tracks.iter().map(path).collect(),
            Focus::Playlist if self.playlist_tab == 0 => self
                .pl_rows()
                .into_iter()
                .filter_map(|i| self.playlist.entries.get(i))
                .map(|e| e.path.clone())
                .collect(),
            Focus::Player if self.radio_resume.is_none() => {
                self.queue().current_entry().map(|e| e.path.clone()).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// `i`: open the tag editor on what's selected.
    fn open_tags(&mut self) {
        let paths = self.tag_targets();
        if paths.is_empty() {
            self.status = t!("Nothing to edit here").into();
            return;
        }
        let mut ed = TagEditor::open(&paths);
        if ed.files.is_empty() {
            let (path, why) = &ed.unreadable[0];
            self.status = t!("Can't read the tags of {file}: {why}", file = file_name(path), why = why);
            return;
        }
        if !ed.bulk() {
            let path = &ed.files[0].path;
            ed.plays = self
                .lib
                .items
                .iter()
                .find(|it| &it.track.path == path)
                .map(|it| (it.track.play_count, it.track.last_played));
        }
        self.tag_edit = Some(ed);
    }

    /// `␣ t b`: edit the selection. In the Tracks pane without one, start
    /// selecting first (VISUAL); in the Artist or Album pane, it's all of it.
    fn bulk_tags(&mut self) {
        if self.visual.is_none() && self.focus == Focus::Library(2) && self.main_tab == 0 {
            self.start_visual(false);
        } else {
            self.open_tags();
        }
    }

    /// `v` (a range from here) or `V` (every track) in the Tracks pane,
    /// or the same in the playlist.
    fn start_visual(&mut self, all: bool) {
        if self.focus == Focus::Playlist && self.playlist_tab == 0 {
            let (Some(cursor), len) = (self.playlist_state.selected(), self.playlist.len()) else { return };
            if len == 0 {
                return;
            }
            self.pl_visual = Some(if all {
                Visual { anchor: None, picked: (0..len).collect() }
            } else {
                Visual { anchor: Some(cursor), picked: BTreeSet::new() }
            });
            return;
        }
        if self.main_tab != 0 || self.focus != Focus::Library(2) || self.browser.tracks.is_empty() {
            return;
        }
        self.visual = Some(if all {
            Visual {
                anchor: None,
                picked: (0..self.browser.tracks.len()).collect(),
            }
        } else {
            Visual {
                anchor: Some(self.browser.sel[2]),
                picked: BTreeSet::new(),
            }
        });
    }

    /// Keys in the playlist's VISUAL mode, like the Tracks pane's (see
    /// `on_visual_key`), plus cutting and moving the selection.
    fn on_pl_visual_key(&mut self, code: KeyCode) -> bool {
        let Some(cursor) = self.playlist_state.selected() else { return false };
        let len = self.playlist.len();
        let Some(v) = &mut self.pl_visual else { return false };
        match code {
            KeyCode::Esc => self.pl_visual = None,
            KeyCode::Char('v') => match v.anchor {
                Some(_) => v.commit(cursor),
                None => v.anchor = Some(cursor),
            },
            KeyCode::Char(' ') if v.anchor.is_some() => v.commit(cursor),
            KeyCode::Char(' ') => {
                if !v.picked.remove(&cursor) {
                    v.picked.insert(cursor);
                }
                move_table(&mut self.playlist_state, len, 1);
            }
            KeyCode::Char('V') => {
                v.anchor = None;
                v.picked = (0..len).collect();
            }
            KeyCode::Char('d') | KeyCode::Char('x') | KeyCode::Delete => self.cut_playlist(),
            KeyCode::Char('J') => self.move_in_playlist(false),
            KeyCode::Char('K') => self.move_in_playlist(true),
            KeyCode::Char('i') => self.open_tags(),
            KeyCode::Char('e') => self.enqueue(),
            _ => return false,
        }
        true
    }

    /// Keys in VISUAL mode. Returns false for the ones it leaves to the
    /// normal handling (moving, playback...).
    fn on_visual_key(&mut self, code: KeyCode) -> bool {
        let cursor = self.browser.sel[2];
        let Some(v) = &mut self.visual else { return false };
        match code {
            KeyCode::Esc => self.visual = None,
            // End the range (keeping it), or start a new one here.
            KeyCode::Char('v') => match v.anchor {
                Some(_) => v.commit(cursor),
                None => v.anchor = Some(cursor),
            },
            // With a range open, Space ends it; otherwise it picks or
            // unpicks this track and moves on, so a run of Spaces picks
            // a run of tracks.
            KeyCode::Char(' ') if v.anchor.is_some() => v.commit(cursor),
            KeyCode::Char(' ') => {
                if !v.picked.remove(&cursor) {
                    v.picked.insert(cursor);
                }
                self.browser.move_selection(&self.lib, 2, 1);
            }
            KeyCode::Char('V') => {
                v.anchor = None;
                v.picked = (0..self.browser.tracks.len()).collect();
            }
            KeyCode::Char('i') | KeyCode::Enter => self.open_tags(),
            KeyCode::Char('p') => self.add_to_playlist(2),
            KeyCode::Char('e') => self.enqueue(),
            _ => return false,
        }
        true
    }

    /// Keys while the tag editor is open.
    fn on_tag_edit_key(&mut self, key: KeyEvent) {
        use tag_edit::{Ask, CursorMove};
        let Some(ed) = &mut self.tag_edit else { return };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ed.saving.is_some() {
            return;
        }
        if !ed.failed.is_empty() {
            if matches!(key.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
                self.tag_edit = None;
            }
            return;
        }
        ed.error = None;
        if let Some(ask) = &ed.ask {
            match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => match ask {
                    Ask::Save => {
                        ed.ask = None;
                        ed.start_save();
                    }
                    Ask::Discard => self.tag_edit = None,
                },
                KeyCode::Char('n' | 'N') | KeyCode::Esc => ed.ask = None,
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Esc if ed.dirty() => ed.ask = Some(Ask::Discard),
            KeyCode::Esc => self.tag_edit = None,
            KeyCode::Char('s') if ctrl => self.save_tags(),
            KeyCode::Enter if ed.focus == ed.last_row() => self.save_tags(),
            KeyCode::Enter | KeyCode::Tab | KeyCode::Down => ed.move_focus(1),
            KeyCode::BackTab | KeyCode::Up => ed.move_focus(-1),
            KeyCode::Char('u') if ctrl => ed.clear(),
            KeyCode::Char('r') if ctrl => ed.revert(),
            KeyCode::Char('a') if ctrl => ed.cursor(CursorMove::Home),
            KeyCode::Char('e') if ctrl => ed.cursor(CursorMove::End),
            KeyCode::Char(c) if !ctrl => ed.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Backspace => ed.backspace(),
            KeyCode::Delete => ed.delete(),
            KeyCode::Left => ed.cursor(CursorMove::Left),
            KeyCode::Right => ed.cursor(CursorMove::Right),
            KeyCode::Home => ed.cursor(CursorMove::Home),
            KeyCode::End => ed.cursor(CursorMove::End),
            _ => {}
        }
    }

    /// Ctrl+s: one track is saved straight away; several are confirmed first.
    fn save_tags(&mut self) {
        let Some(ed) = &mut self.tag_edit else { return };
        if !ed.dirty() {
            ed.error = Some(t!("Nothing changed yet").into());
        } else if let Some(e) = ed.pattern_error() {
            ed.error = Some(e);
        } else if !ed.bulk() {
            ed.start_save();
        } else if ed.plan().is_empty() {
            ed.error = Some(t!("Nothing to change: the files already have these values").into());
        } else {
            ed.ask = Some(tag_edit::Ask::Save);
        }
    }

    /// A save finished: refresh everything that shows those tags, and
    /// follow the files that were renamed. Files that failed stay listed
    /// in the dialog.
    fn poll_tag_save(&mut self) {
        let Some(results) = self.tag_edit.as_mut().and_then(TagEditor::poll) else {
            return;
        };
        let mut written = Vec::new();
        let mut moves = Vec::new();
        let mut failed = Vec::new();
        for d in results {
            let now = d.moved.clone().unwrap_or_else(|| d.path.clone());
            if d.written {
                written.push(now);
            }
            if let Some(to) = d.moved {
                moves.push((d.path.clone(), to));
            }
            if let Some(e) = d.error {
                failed.push((d.path, e));
            }
        }
        self.apply_saved_tags(&written, &moves);
        let (n, m) = (written.len(), moves.len());
        let mut done = match (n, m) {
            (0, 0) => t!("Nothing saved").to_string(),
            (1, 0) => t!("Saved the tags of 1 file").to_string(),
            (n, 0) => t!("Saved the tags of {n} files", n = n),
            (0, 1) => t!("Renamed 1 file").to_string(),
            (0, m) => t!("Renamed {m} files", m = m),
            (1, m) => t!("Saved the tags of 1 file, renamed {m}", m = m),
            (n, m) => t!("Saved the tags of {n} files, renamed {m}", n = n, m = m),
        };
        if failed.is_empty() {
            self.tag_edit = None;
        } else {
            done = t!("{done}; {failed} failed", done = done, failed = failed.len());
            if let Some(ed) = &mut self.tag_edit {
                ed.failed = failed;
            }
        }
        self.status = done;
    }

    /// Files were saved (`written`, at their new names) and renamed
    /// (`moves`: old, new): update the database, the library, the lists
    /// and the player with what they are now.
    fn apply_saved_tags(&mut self, written: &[PathBuf], moves: &[(PathBuf, PathBuf)]) {
        self.album_art.clear();
        if written.is_empty() && moves.is_empty() {
            return;
        }
        let moved: HashMap<PathBuf, PathBuf> = moves.iter().cloned().collect();
        let mv = |p: &mut PathBuf| {
            if let Some(to) = moved.get(p) {
                *p = to.clone();
            }
        };
        if !moves.is_empty()
            && let Some(db) = &mut self.db
            && let Err(e) = library::db::rename_paths(db, moves)
        {
            self.status = t!("Couldn't update the library database: {e}", e = e);
        }
        let changed: HashSet<PathBuf> = written.iter().chain(moved.values()).cloned().collect();
        let rewritten: HashSet<&PathBuf> = written.iter().collect();
        let now = library::scan::unix_now();
        let mut upserts = Vec::new();
        let tracks: Vec<_> = self
            .lib
            .items
            .iter()
            .map(|it| {
                let mut old = it.track.clone();
                mv(&mut old.path);
                if !rewritten.contains(&old.path) {
                    return old;
                }
                match library::scan::read_path(&old.path, now) {
                    Some(mut t) => {
                        // Ours, not the file's.
                        t.date_added = old.date_added;
                        t.play_count = old.play_count;
                        t.last_played = old.last_played;
                        upserts.push(t.clone());
                        t
                    }
                    None => old,
                }
            })
            .collect();
        // New mtime and size too, so the next scan doesn't read them again.
        if let Some(db) = &mut self.db
            && let Err(e) = library::db::apply_changes(db, &upserts, &[])
        {
            self.status = t!("Couldn't update the library database: {e}", e = e);
        }

        // Swap in the new library, keeping the cursor on the same track
        // even if its album or artist (or its name) changed.
        let mut selected = self
            .browser
            .tracks
            .get(self.browser.sel[2])
            .map(|&i| self.lib.items[i].track.path.clone());
        if let Some(p) = &mut selected {
            mv(p);
        }
        self.lib = Library::new(tracks);
        self.browser.reload(&self.lib);
        self.visual = None;
        if let Some(path) = selected
            && let Some(i) = self.lib.items.iter().position(|it| it.track.path == path)
            && self.browser.tracks.get(self.browser.sel[2]) != Some(&i)
        {
            self.browser.reveal(&self.lib, i);
        }

        // The lists keep their own copy of paths, titles and artists.
        let by_path: HashMap<&PathBuf, &library::Item> = self
            .lib
            .items
            .iter()
            .filter(|it| changed.contains(&it.track.path))
            .map(|it| (&it.track.path, it))
            .collect();
        let refresh = |e: &mut Entry| {
            mv(&mut e.path);
            if let Some(it) = by_path.get(&e.path) {
                *e = Entry::from_item(it);
            }
        };
        self.playlist.entries.iter_mut().for_each(refresh);
        self.play_queue.entries.iter_mut().for_each(refresh);
        self.cut.iter_mut().for_each(refresh);
        for from in [Some(&mut self.play_from), self.resume_from.as_mut()].into_iter().flatten() {
            if let PlayFrom::Library(q) = from {
                q.entries.iter_mut().for_each(refresh);
            }
        }
        if !moved.is_empty() {
            self.playlist_saved.iter_mut().for_each(mv);
            self.library_order.iter_mut().for_each(mv);
            self.shuffled.rename(&moved);
            for p in [&mut self.cover_for, &mut self.wave_failed].into_iter().flatten() {
                mv(p);
            }
            if let Some((p, _)) = &mut self.waveform {
                mv(p);
            }
            if let Some(p) = &mut self.loaded {
                mv(p);
            }
            // Saved playlists on disk, so they still find the tracks.
            if saved::rename_paths(&self.playlists_dir, &moved) > 0 {
                self.refresh_saved(None);
            }
        }
        // Resend the title to the desktop and the notification.
        self.notified = None;
        #[cfg(target_os = "linux")]
        {
            self.mpris_told = None;
        }

        // The file playing was rewritten under the decoder: reopen it
        // where it was. (Only renamed, it plays on from the open file.)
        if let Some(path) = self.loaded.clone()
            && rewritten.contains(&path)
            && let Some(audio) = &self.audio
            && audio.load(&path).is_ok()
        {
            let _ = audio.seek(self.position);
            if self.playing {
                audio.play();
            }
        }
        // A scan that started before the save may bring back old tags.
        if self.scan_rx.is_some() {
            self.rescan_queued = true;
        }
    }

    // ───────────────────────────── mouse / touch ─────────────────────────────
    //
    // Termux turns a tap into a left click and a swipe into wheel steps, so
    // this is the touch support too.

    fn on_mouse(&mut self, m: MouseEvent) {
        if self.confirm_quit
            || self.station_edit.is_some()
            || self.confirm_delete.is_some()
            || self.name_dialog.is_some()
            || self.ab_dialog.is_some()
            || self.confirm.is_some()
        {
            return;
        }
        if let Some(h) = &mut self.help {
            match m.kind {
                MouseEventKind::ScrollDown => h.top += WHEEL_ROWS as usize,
                MouseEventKind::ScrollUp => h.top = h.top.saturating_sub(WHEEL_ROWS as usize),
                MouseEventKind::Down(_) => self.help = None,
                _ => {}
            }
            return;
        }
        let pos = Position::new(m.column, m.row);
        if self.eq_dialog.is_some() {
            let found = self.hits.iter().rev().find(|(r, _)| r.contains(pos)).copied();
            let Some(d) = &mut self.eq_dialog else { return };
            let outcome = match (m.kind, found) {
                (MouseEventKind::ScrollDown, f) => d.on_wheel(&mut self.eq, f.map(|f| f.1), false),
                (MouseEventKind::ScrollUp, f) => d.on_wheel(&mut self.eq, f.map(|f| f.1), true),
                (MouseEventKind::Down(MouseButton::Left), Some((rect, hit))) => d.on_tap(&mut self.eq, hit, rect, pos.y),
                (MouseEventKind::Drag(MouseButton::Left), Some((rect, hit @ Hit::EqSlider(_)))) => {
                    d.on_tap(&mut self.eq, hit, rect, pos.y)
                }
                // A tap outside closes it (not while typing a name).
                (MouseEventKind::Down(_), None) if !d.typing() => eq_dialog::Outcome::Close,
                _ => eq_dialog::Outcome::Nothing,
            };
            return self.eq_outcome(outcome);
        }
        if self.settings_dialog.is_some() {
            let hit = self.hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|&(_, h)| h);
            match (m.kind, hit) {
                (MouseEventKind::ScrollDown, _) => self.on_settings_key(KeyCode::Down.into()),
                (MouseEventKind::ScrollUp, _) => self.on_settings_key(KeyCode::Up.into()),
                (MouseEventKind::Down(MouseButton::Left), Some(h @ (Hit::SettingsTab(_) | Hit::SettingsRow(_) | Hit::SettingsGlyphs(_)))) => {
                    self.on_settings_tap(h)
                }
                (MouseEventKind::Down(MouseButton::Left), Some(Hit::Dialog)) => {}
                // A tap outside closes it, like the cheatsheet (but not
                // while typing a path or answering a question).
                (MouseEventKind::Down(_), _)
                    if self
                        .settings_dialog
                        .as_ref()
                        .is_some_and(|d| d.adding.is_none() && d.confirm_remove.is_none()) =>
                {
                    self.settings_dialog = None
                }
                _ => {}
            }
            return;
        }
        if self.tag_edit.is_some() {
            let hit = self.hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|&(_, h)| h);
            match (m.kind, hit) {
                (MouseEventKind::ScrollDown, _) => self.on_tag_edit_key(KeyCode::Down.into()),
                (MouseEventKind::ScrollUp, _) => self.on_tag_edit_key(KeyCode::Up.into()),
                (MouseEventKind::Down(MouseButton::Left), Some(Hit::TagRow(i))) => {
                    if let Some(ed) = &mut self.tag_edit
                        && ed.ask.is_none()
                        && ed.saving.is_none()
                        && ed.failed.is_empty()
                    {
                        ed.tap(i);
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(&(rect, hit)) = self.hits.iter().rev().find(|(r, _)| r.contains(pos)) else {
            return;
        };
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                // A tap anywhere ends typing a search, keeping the filter.
                self.searching = false;
                self.yt_filtering = None;
                self.on_tap(hit, rect, pos);
            }
            // Dragging along the seek or volume bar.
            MouseEventKind::Drag(MouseButton::Left) if matches!(hit, Hit::Seek | Hit::Volume) => {
                self.on_tap(hit, rect, pos)
            }
            MouseEventKind::ScrollDown => self.on_wheel(hit, WHEEL_ROWS),
            MouseEventKind::ScrollUp => self.on_wheel(hit, -WHEEL_ROWS),
            _ => {}
        }
    }

    fn on_tap(&mut self, hit: Hit, rect: Rect, pos: Position) {
        // How far along `rect` the tap was, 0.0 to 1.0.
        let frac = (pos.x - rect.x) as f64 / rect.width.max(1) as f64;
        match hit {
            Hit::Panel(f) => self.focus = f,
            Hit::Tab(n) => self.go_to_tab(n),
            Hit::Search if self.main_tab == 2 => {
                self.yt_side = false;
                self.focus = Focus::Library(self.last_lib_pane);
                self.start_yt_filter()
            }
            Hit::Search => self.start_search(),
            Hit::Rows { list, first } => self.tap_row(list, first + (pos.y - rect.y) as usize),
            Hit::Button(b) => {
                self.focus = Focus::Playlist;
                self.press(b);
            }
            Hit::Visualizer => self.next_visualizer(),
            Hit::NowPlaying => self.go_now_playing(),
            Hit::SideRow { first } => self.tap_side(first + (pos.y - rect.y) as usize),
            Hit::Prev => self.step(false),
            Hit::PlayPause => self.toggle_play(),
            Hit::Stop => self.stop(),
            Hit::Next => self.step(true),
            Hit::Shuffle => self.toggle_shuffle(),
            Hit::Repeat => self.cycle_repeat(),
            Hit::Seek => {
                let len = self.queue().current_entry().map_or(0.0, Entry::secs);
                self.seek_by(frac * len - self.position);
            }
            Hit::Volume => {
                // Standing up, the top row is 100%; lying down (the compact
                // Player's), the last cell.
                let (cells, of) = if rect.height > 1 {
                    (rect.bottom().saturating_sub(pos.y), rect.height)
                } else {
                    (pos.x + 1 - rect.x, rect.width)
                };
                self.volume = (cells as u32 * 100 / of.max(1) as u32).min(100) as u16;
                self.muted = false;
                self.apply_volume();
            }
            Hit::Eq => self.open_eq(),
            Hit::About => {
                self.open_settings();
                if let Some(d) = &mut self.settings_dialog {
                    d.show(settings_dialog::ABOUT);
                }
            }
            Hit::Mute => {
                self.muted = !self.muted;
                self.apply_volume();
            }
            // Only while a dialog is open; see `on_settings_tap`.
            Hit::Dialog
            | Hit::SettingsTab(_)
            | Hit::SettingsRow(_)
            | Hit::SettingsGlyphs(_)
            | Hit::TagRow(_)
            | Hit::EqSlider(_)
            | Hit::EqOnOff
            | Hit::EqPresets
            | Hit::EqPresetRow(_) => {}
        }
    }

    /// Tap on row `i` of a list: the first tap selects it, a tap on the
    /// selected row acts on it, like Enter (artist → its albums, album →
    /// its tracks, track → play).
    fn tap_row(&mut self, list: RowList, i: usize) {
        match list {
            RowList::Playlist => {
                self.focus = Focus::Playlist;
                if i >= self.playlist.len() {
                    return;
                }
                if self.playlist_state.selected() == Some(i) {
                    self.play_selected();
                } else {
                    self.playlist_state.select(Some(i));
                }
            }
            RowList::Queue => {
                self.focus = Focus::Playlist;
                if i >= self.play_queue.len() {
                    return;
                }
                if self.queue_state.selected() == Some(i) {
                    self.play_queued(i);
                } else {
                    self.queue_state.select(Some(i));
                }
            }
            RowList::Saved => {
                self.focus = Focus::Playlist;
                if i >= self.saved.len() {
                    return;
                }
                if self.saved_state.selected() == Some(i) {
                    self.load_saved(false, false);
                } else {
                    self.saved_state.select(Some(i));
                }
            }
            RowList::Stations => {
                self.focus = Focus::Library(self.last_lib_pane);
                if i >= self.stations.list.len() {
                    return;
                }
                if self.station_state.selected() == Some(i) {
                    self.enter_in_radio();
                } else {
                    self.station_state.select(Some(i));
                }
            }
            RowList::YtLists => {
                self.focus = Focus::Library(self.last_lib_pane);
                self.yt_side = true;
                if i >= self.yt_lists.len() {
                    return;
                }
                if self.yt_lists_state.selected() == Some(i) {
                    self.open_yt_list();
                } else {
                    self.yt_lists_state.select(Some(i));
                }
            }
            RowList::Youtube => {
                self.focus = Focus::Library(self.last_lib_pane);
                self.yt_side = false;
                if i >= self.yt_results.len() {
                    return;
                }
                if self.yt_state.selected() == Some(i) {
                    self.play_song();
                } else {
                    self.yt_state.select(Some(i));
                }
            }
            RowList::Artists | RowList::Albums | RowList::Tracks => {
                let pane = match list {
                    RowList::Artists => 0,
                    RowList::Albums => 1,
                    _ => 2,
                };
                self.focus = Focus::Library(pane);
                if i >= self.browser.pane_len(pane) {
                    return;
                }
                let sel = self.browser.sel[pane];
                if sel != i {
                    let delta = i as isize - sel as isize;
                    self.browser.move_selection(&self.lib, pane, delta);
                } else if pane == 2 {
                    self.enter_in_tracks();
                } else if pane == 0 {
                    self.open_artist();
                } else {
                    self.focus = Focus::Library(pane + 1);
                }
            }
        }
    }

    /// Wheel or swipe: scroll the list under it (the selection rides
    /// along), nudge the volume, or seek.
    fn on_wheel(&mut self, hit: Hit, delta: isize) {
        let focus = match hit {
            Hit::Volume | Hit::Mute => {
                // Up is louder.
                let v = self.volume as isize - delta / WHEEL_ROWS * 5;
                self.volume = v.clamp(0, 100) as u16;
                self.apply_volume();
                return;
            }
            Hit::Seek => return self.seek_by(delta as f64 / WHEEL_ROWS as f64 * 5.0),
            Hit::Rows { list, .. } => match list {
                RowList::Playlist | RowList::Saved | RowList::Queue => Focus::Playlist,
                RowList::Artists => Focus::Library(0),
                RowList::Albums => Focus::Library(1),
                RowList::Tracks => Focus::Library(2),
                RowList::Stations => Focus::Library(self.last_lib_pane),
                RowList::Youtube | RowList::YtLists => {
                    self.yt_side = list == RowList::YtLists;
                    Focus::Library(self.last_lib_pane)
                }
            },
            Hit::Panel(f) => f,
            _ => return,
        };
        self.focus = focus;
        // Move the view, then the selection by as much, so the list scrolls
        // under a highlight that stays put (`draw` keeps both in range).
        let offset = match focus {
            Focus::Library(_) if self.main_tab == 1 => self.station_state.offset_mut(),
            Focus::Library(_) if self.main_tab == 2 && self.yt_side => self.yt_lists_state.offset_mut(),
            Focus::Library(_) if self.main_tab == 2 => self.yt_state.offset_mut(),
            Focus::Library(p @ (0 | 1)) => self.pane_states[p].offset_mut(),
            Focus::Library(_) => self.track_state.offset_mut(),
            Focus::Playlist if self.playlist_tab == 0 => self.playlist_state.offset_mut(),
            Focus::Playlist if self.playlist_tab == 1 => self.saved_state.offset_mut(),
            Focus::Playlist => self.queue_state.offset_mut(),
            _ => return,
        };
        *offset = offset.saturating_add_signed(delta);
        self.scroll(delta);
    }

    /// Show tab `n` (0-2 the playlist panel's, 3-5 the library panel's)
    /// and focus its panel.
    fn go_to_tab(&mut self, n: usize) {
        if n < 3 {
            self.playlist_tab = n;
            self.focus = Focus::Playlist;
        } else {
            self.main_tab = n - 3;
            self.side.playlists = false;
            if !matches!(self.focus, Focus::Library(_)) {
                self.focus = Focus::Library(self.last_lib_pane);
            }
        }
    }

    /// A dialog, or a line being typed in: keys and pastes go there.
    fn input_open(&self) -> bool {
        self.confirm_quit
            || self.help.is_some()
            || self.settings_dialog.is_some()
            || self.tag_edit.is_some()
            || self.name_dialog.is_some()
            || self.ab_dialog.is_some()
            || self.eq_dialog.is_some()
            || self.confirm.is_some()
            || self.station_edit.is_some()
            || self.confirm_delete.is_some()
            || self.searching
            || self.yt_typing
            || self.yt_filtering.is_some()
            || self.pl_searching.is_some()
    }

    fn on_key(&mut self, key: KeyEvent) {
        if self.confirm_quit {
            return self.on_confirm_quit_key(key.code);
        }
        if self.help.is_some() {
            return self.on_help_key(key.code);
        }
        if self.settings_dialog.is_some() {
            return self.on_settings_key(key);
        }
        if self.tag_edit.is_some() {
            return self.on_tag_edit_key(key);
        }
        if self.name_dialog.is_some() {
            return self.on_name_key(key);
        }
        if self.ab_dialog.is_some() {
            return self.on_ab_key(key);
        }
        if self.eq_dialog.is_some() {
            return self.on_eq_key(key);
        }
        if self.confirm.is_some() {
            return self.on_confirm_key(key.code);
        }
        if self.station_edit.is_some() {
            return self.on_station_edit_key(key);
        }
        if let Some(i) = self.confirm_delete {
            return self.on_confirm_delete_key(i, key.code);
        }
        if self.searching {
            return self.on_search_key(key.code);
        }
        if self.yt_typing {
            return self.on_yt_search_key(key.code);
        }
        if self.yt_filtering.is_some() {
            return self.on_yt_filter_key(key.code);
        }
        if self.pl_searching.is_some() {
            return self.on_pl_search_key(key.code);
        }
        if let Some(forward) = self.find_letter.take() {
            return self.find_letter_key(forward, key);
        }
        let k = keymap::Key::from(key);
        let seq = match self.pending.take() {
            Some(mut seq) => {
                seq.push(k);
                seq
            }
            None => {
                // VISUAL has keys of its own (Ctrl ones aside).
                if !k.ctrl && self.visual.is_some() && self.on_visual_key(key.code) {
                    return;
                }
                if !k.ctrl && self.pl_visual.is_some() && self.on_pl_visual_key(key.code) {
                    return;
                }
                if self.focus == Focus::Sidebar && self.on_side_key(key) {
                    return;
                }
                if self.visual.is_none() && self.on_library_key(key) {
                    return;
                }
                vec![k]
            }
        };
        match self.keys.resolve(&seq, &self.key_contexts()) {
            keymap::Found::Action(a) => self.do_action(a),
            keymap::Found::Prefix => self.pending = Some(seq),
            keymap::Found::Nothing => {}
        }
    }

    /// Where keys are typed, for the keymap: the most specific place
    /// first, Global last.
    fn key_contexts(&self) -> Vec<keymap::Ctx> {
        use keymap::Ctx;
        let in_lib = matches!(self.focus, Focus::Library(_));
        let mut ctxs = Vec::with_capacity(3);
        match self.focus {
            Focus::Playlist => ctxs.push([Ctx::Playlist, Ctx::Manage][self.playlist_tab.min(1)]),
            _ if in_lib && self.main_tab == 1 => ctxs.push(Ctx::Radio),
            _ if in_lib && self.main_tab == 2 && self.yt_side => ctxs.push(Ctx::MyYoutube),
            _ if in_lib && self.main_tab == 2 => ctxs.push(Ctx::Youtube),
            _ => {}
        }
        match self.focus {
            Focus::Player => ctxs.push(Ctx::Player),
            Focus::Library(2) => ctxs.push(Ctx::Tracks),
            _ => {}
        }
        ctxs.push(Ctx::Global);
        ctxs
    }

    /// Do what a key does (see `keymap`).
    fn do_action(&mut self, action: keymap::Action) {
        use keymap::Action as A;
        match action {
            A::Down => self.scroll(1),
            A::Up => self.scroll(-1),
            A::PageDown => self.scroll(20),
            A::PageUp => self.scroll(-20),
            // Half a page, like vim.
            A::HalfPageDown => self.scroll(self.half_page()),
            A::HalfPageUp => self.scroll(-self.half_page()),
            A::Top => self.scroll(isize::MIN / 2),
            A::Bottom => self.scroll(isize::MAX / 2),
            A::FocusLeft => self.move_focus('h'),
            A::FocusDown => self.move_focus('j'),
            A::FocusUp => self.move_focus('k'),
            A::FocusRight => self.move_focus('l'),
            // Tabs by number, like cmus views: 1-3 Library / Radio /
            // Youtube (the main panel, on the left), 7-9 Playlist / Manage
            // / Queue (the panel on the right). Focus goes there too.
            A::TabPlaylist => self.go_to_tab(0),
            A::TabManage => self.go_to_tab(1),
            A::TabLibrary => self.go_to_tab(3),
            A::TabRadio => self.go_to_tab(4),
            A::TabYoutube => self.go_to_tab(5),
            A::GoCurrent => self.go_to_current(),
            A::GoNowPlaying => self.go_now_playing(),
            A::GoPlaylist | A::GoManage => {
                self.focus = Focus::Playlist;
                self.playlist_tab = if action == A::GoPlaylist { 0 } else { 1 };
            }
            A::GoArtist | A::GoAlbum | A::GoTracks => {
                self.main_tab = 0;
                self.focus = Focus::Library(match action {
                    A::GoArtist => 0,
                    A::GoAlbum => 1,
                    _ => 2,
                });
            }

            A::Enter => match self.focus {
                Focus::Sidebar => self.side_enter(),
                Focus::Library(0) if self.main_tab == 0 => self.open_artist(),
                Focus::Library(1) => self.play_album(),
                Focus::Library(2) => self.enter_in_tracks(),
                Focus::Playlist if self.playlist_tab == 0 => self.play_selected(),
                _ => self.toggle_play(),
            },
            A::PlayPause => self.toggle_play(),
            A::Stop => self.stop(),
            A::Prev => self.step(false),
            A::Next => self.step(true),
            A::Slower => self.step_speed(-1),
            A::Faster => self.step_speed(1),
            A::NormalSpeed => self.set_speed(1.0),
            A::AbMark => self.mark_ab(),
            A::AbType => self.open_ab_dialog(),
            A::Equalizer => self.open_eq(),
            A::ToggleTime => self.show_remaining = !self.show_remaining,
            A::VolumeUp => {
                self.volume = (self.volume + 5).min(100);
                self.apply_volume();
            }
            A::VolumeDown => {
                self.volume = self.volume.saturating_sub(5);
                self.apply_volume();
            }
            A::Mute => {
                self.muted = !self.muted;
                self.apply_volume();
            }
            A::Shuffle => self.toggle_shuffle(),
            A::Repeat => self.cycle_repeat(),
            A::SeekBack => self.seek_by(-5.0),
            A::SeekForward => self.seek_by(5.0),

            A::AddToPlaylist => {
                if let Focus::Library(pane) = self.focus {
                    self.add_to_playlist(pane)
                }
            }
            A::PlayNext => self.enqueue(),
            A::EditTags => self.open_tags(),
            A::BulkTags => self.bulk_tags(),
            A::Visual => self.start_visual(false),
            A::VisualAll => self.start_visual(true),
            A::Search => self.start_search(),
            A::NextMatch => self.next_match(true),
            A::PrevMatch => self.next_match(false),
            A::ClearSearch => self.browser.clear_query(&self.lib),
            A::ArtistMode => self.browser.toggle_mode(&self.lib),
            A::SortTitle => self.browser.set_album_sort(&self.lib, AlbumSort::Title),
            A::SortYear => self.browser.set_album_sort(&self.lib, AlbumSort::Year),
            A::Rescan => self.rescan(),
            // Side-scroll the track table's columns. `draw` clamps the
            // offset to what's actually worth scrolling to.
            A::ColumnsLeft => self.track_col = self.track_col.saturating_sub(1),
            A::ColumnsRight => self.track_col += 1,
            A::SortTracks => self.browser.next_track_sort(&self.lib),
            A::Seek0 => self.seek_fraction(0),
            A::Seek1 => self.seek_fraction(1),
            A::Seek2 => self.seek_fraction(2),
            A::Seek3 => self.seek_fraction(3),
            A::Seek4 => self.seek_fraction(4),
            A::Seek5 => self.seek_fraction(5),
            A::Seek6 => self.seek_fraction(6),
            A::Seek7 => self.seek_fraction(7),
            A::Seek8 => self.seek_fraction(8),
            A::Seek9 => self.seek_fraction(9),
            A::ReverseTracks => self.browser.flip_track_sort(&self.lib),
            A::AlbumNext => self.jump_album(true),
            A::AlbumPrev => self.jump_album(false),
            A::FindLetter => self.start_find_letter(true),
            A::FindLetterBack => self.start_find_letter(false),

            A::SavePlaylist => self.save_playlist(),
            A::SaveAs => self.open_save_as(),
            A::ClearPlaylist => self.clear_playlist(),
            A::ClosePlaylist => self.close_playlist(false),
            A::PlaylistCut => self.cut_playlist(),
            A::PlaylistPasteAfter => self.paste_playlist(true),
            A::PlaylistPasteBefore => self.paste_playlist(false),
            A::PlaylistMoveDown => self.move_in_playlist(false),
            A::PlaylistMoveUp => self.move_in_playlist(true),
            A::PlaylistFind => self.start_pl_search(),
            // With no match colors to clear, the library's search.
            A::PlaylistClearFind if self.pl_query.is_empty() => self.browser.clear_query(&self.lib),
            A::PlaylistClearFind => self.pl_query.clear(),
            A::ManageLoad => self.load_saved(false, false),
            A::ManageAppend => self.load_saved(true, false),
            A::ManageRename => self.open_rename(),
            A::ManageDelete => self.ask_delete_saved(),

            A::RadioPlay => self.enter_in_radio(),
            A::RadioAdd => self.open_station_edit(None),
            A::RadioEdit => {
                if let Some(i) = self.selected_station() {
                    self.open_station_edit(Some(i))
                }
            }
            A::RadioDelete => self.confirm_delete = self.selected_station(),
            A::RadioMoveDown => self.move_station(1),
            A::RadioMoveUp => self.move_station(-1),
            A::RadioRecord => self.toggle_recording(false),
            A::RadioRecordBack => self.toggle_recording(true),

            A::CopyLink => self.copy_link(),
            A::PlayClipboard => self.play_clipboard(),
            A::YoutubeSearch => self.start_yt_search(),
            A::YoutubeProfile => self.quick_yt_profile(),
            A::YoutubeNextProfile | A::MyYoutubeNextProfile => self.next_yt_profile(),
            A::YoutubeReload => self.reload_yt_lists(),
            A::YoutubePlay => self.play_song(),
            A::YoutubeAdd => self.add_song(),
            A::YoutubeFilter | A::MyYoutubeFilter => self.start_yt_filter(),
            A::YoutubeClearFilter | A::MyYoutubeClearFilter => self.clear_yt_filter(),
            A::MyYoutubeOpen => self.open_yt_list(),
            A::MyYoutubeReload => self.load_yt_lists(),

            A::Settings => self.open_settings(),
            A::NextVisualizer => self.next_visualizer(),
            A::NextTheme => self.cycle_theme(),
            A::Help => self.help = Some(Help { typing: true, ..Help::default() }),
            // Don't cut the music off by accident: ask first if it's playing.
            A::Quit if self.playing => self.confirm_quit = true,
            A::Quit => self.quit = true,
            A::RadioNothing | A::YoutubeNothing | A::MyYoutubeNothing => {}
        }
    }

    // ───────────────────────────── drawing ─────────────────────────────

    /// Whether a dialog is open over the screen.
    fn dialog_open(&self) -> bool {
        self.confirm_quit
            || self.help.is_some()
            || self.settings_dialog.is_some()
            || self.tag_edit.is_some()
            || self.name_dialog.is_some()
            || self.ab_dialog.is_some()
            || self.eq_dialog.is_some()
            || self.confirm.is_some()
            || self.station_edit.is_some()
            || self.confirm_delete.is_some()
    }

    fn draw(&mut self, frame: &mut Frame) {
        let t = self.t();
        // Paint the theme's background and default text color everywhere
        // first; widgets drawn afterwards only override what they set.
        // Without borders that's the darker screen behind the panels.
        let area = frame.area();
        frame
            .buffer_mut()
            .set_style(area, Style::new().bg(t.base.unwrap_or(t.bg)).fg(t.fg));
        self.hits.clear();
        self.animating = false;

        // Remember where focus was, so narrow screens can show the right
        // panes even while the Player has focus.
        match self.focus {
            Focus::Library(p) => {
                self.last_lib_pane = p;
                self.last_was_playlist = false;
            }
            Focus::Playlist => self.last_was_playlist = true,
            Focus::Player | Focus::Sidebar => {}
        }
        // The Playlists view is the one where the playlist panel lives:
        // focus going there (7-9, g c) shows it, and going to the library
        // leaves it.
        // A saved playlist's tracks only on the Manage side, and while it
        // still exists.
        if self.playlist_tab != 1
            || self.side.preview.as_ref().is_some_and(|n| !self.saved.iter().any(|s| &s.name == n))
        {
            self.side.preview = None;
        }
        match self.focus {
            Focus::Playlist => {
                self.side.playlists = true;
                self.side.now_playing = false;
            }
            Focus::Library(_) => {
                self.side.playlists = false;
                self.side.now_playing = false;
            }
            _ => {}
        }
        // VISUAL only lives in the Tracks pane, with the list as it was.
        if self.focus != Focus::Library(2) || self.main_tab != 0 || self.searching {
            self.visual = None;
        }
        // And the playlist's in the playlist, while its rows still exist.
        let pl_cursor = self.playlist_state.selected().unwrap_or(0);
        if self.focus != Focus::Playlist
            || self.playlist_tab != 0
            || self.pl_visual.as_ref().is_some_and(|v| v.rows(pl_cursor).last().is_some_and(|&r| r >= self.playlist.len()))
        {
            self.pl_visual = None;
        }
        self.frame_width = area.width;
        self.screen = if area.width >= WIDE_MIN_WIDTH { Screen::Wide } else { Screen::Narrow };
        let tier = Tier::of(area.width, area.height, t.base.is_none());
        // Getting too short for the panels: focus goes to the Player, and
        // the panel that had it gets it back once there's room again.
        // Going to a panel meanwhile (g t, 7…) shows it instead of the
        // Player; Ctrl+k goes back.
        match (self.tier.has_panels(), tier.has_panels()) {
            (true, false) if self.focus != Focus::Player => {
                self.hidden_focus = Some(self.focus);
                self.focus = Focus::Player;
            }
            (false, true) => {
                if let Some(f) = self.hidden_focus.take()
                    && self.focus == Focus::Player
                {
                    self.focus = f;
                }
            }
            // A panel gone to meanwhile: that's where focus is now.
            (false, false) if self.focus != Focus::Player => self.hidden_focus = None,
            _ => {}
        }
        self.tier = tier;

        let [body, status] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
        self.body = body;
        match self.tier {
            Tier::TooSmall => {
                let msg = t!("Too small: {w}×{h}, needs {min_w}×{min_h}", w = area.width, h = area.height, min_w = MIN_WIDTH, min_h = min_height(t.base.is_none()));
                return centered_message(t, frame, area, &msg);
            }
            // A panel gone to while the Player is alone: it alone instead.
            Tier::Compact | Tier::PlayerOnly if self.focus == Focus::Playlist => self.draw_playlist(frame, body),
            Tier::Compact | Tier::PlayerOnly if self.focus != Focus::Player => self.draw_main(frame, body),
            Tier::Compact => self.draw_player_compact(frame, body),
            // The Player gets the height: a taller visualizer.
            Tier::PlayerOnly => self.draw_player(frame, body),
            // revamp-ui: the sidebar and a view, the transport bar under
            // them (Now Playing has the whole Player instead).
            // Tall enough: the whole Player on top, the width of the screen.
            Tier::Full | Tier::Single if body.height >= PLAYER_HEIGHT + TOP_CONTENT_MIN_ROWS => {
                self.player_top = true;
                let [player, rest] =
                    Layout::vertical([Constraint::Length(PLAYER_HEIGHT), Constraint::Fill(1)]).areas(body);
                self.draw_player(frame, player);
                self.draw_bottom(frame, rest);
            }
            Tier::Full | Tier::Single if self.side.now_playing => {
                self.player_top = false;
                self.draw_bottom(frame, body)
            }
            Tier::Full | Tier::Single => {
                self.player_top = false;
                let [main, bar] =
                    Layout::vertical([Constraint::Fill(1), Constraint::Length(self.bar_height())]).areas(body);
                self.draw_bottom(frame, main);
                self.draw_player_compact(frame, bar);
            }
        }
        self.draw_status(frame, status);
        if self.dialog_open() {
            dim_backdrop(t, frame);
        }
        if self.confirm_quit {
            draw_confirm_quit(t, frame, area);
        } else if let Some(h) = &mut self.help {
            draw_help(t, frame, area, h, &self.keys);
        } else if self.settings_dialog.is_some() {
            let view = settings_dialog::View {
                folders: self.folder_info(),
                from_cli: self.roots_from_cli,
                current_theme: self.theme,
                glyphs: self.glyphs,
                record_dir: self.record_dir.clone().unwrap_or_else(radio::record::default_dir),
                record_default: self.record_dir.is_none(),
                back_minutes: self.record_back_minutes,
                fade_out: self.fade_out,
                crossfade: self.crossfade,
                larry_animation: self.larry_animation,
                yt_clean_days: self.yt_clean_days,
                yt_profile: self.yt_profile.clone(),
                yt_profile_label: self.yt_profile_label.clone(),
                version: version(),
                config_file: self.settings_files.config.clone(),
                data_dir: self.settings_files.state.parent().map(std::path::Path::to_path_buf).unwrap_or_default(),
                terminal: t!(
                    "{w}×{h} · kitty graphics: {kitty} · icons: {icons}",
                    w = area.width,
                    h = area.height,
                    kitty = if self.kitty.is_some() { t!("yes") } else { t!("no") },
                    icons = self.glyphs.label()
                ),
            };
            if let Some(d) = &self.settings_dialog
                && d.page() == settings_dialog::YOUTUBE
                && d.yt_cache.is_none()
            {
                let cache = self.read_yt_cache();
                self.yt.name(cache.iter().filter(|s| s.title.is_empty()).map(|s| s.id.clone()));
                if let Some(d) = &mut self.settings_dialog {
                    d.yt_cache = Some(cache);
                    d.sort_yt();
                }
            }
            if let Some(d) = &mut self.settings_dialog {
                settings_dialog::draw(t, frame, area, d, &view, &mut self.hits);
            }
        } else if let Some(ed) = &mut self.tag_edit {
            tag_edit::draw(t, frame, area, ed, &mut self.hits);
        } else if let Some(d) = &self.name_dialog {
            draw_name_dialog(t, frame, area, d, self.playlist.len());
        } else if let Some(d) = &self.ab_dialog {
            draw_ab_dialog(t, frame, area, d);
        } else if let Some(d) = &self.eq_dialog {
            eq_dialog::draw(t, frame, area, d, &self.eq, &mut self.hits);
        } else if let Some(c) = &self.confirm {
            draw_confirm(t, frame, area, c, self.playlist_name.as_deref());
        } else if let Some(ed) = &self.station_edit {
            draw_station_edit(t, frame, area, ed);
        } else if let Some(st) = self.confirm_delete.and_then(|i| self.stations.list.get(i)) {
            draw_confirm_delete(t, frame, area, &st.name);
        }
    }

    /// Under the Player. Wide: the main panel with the Playlist on its
    /// right, 30% of the width on the Library tab (Artist 35%, Album 35%,
    /// Tracks under them) and 20% on the Youtube one (My YouTube 20%,
    /// results 60%). Narrow: the Playlist under the main panel, or with
    /// room for only one, whichever had focus last. Radio has no
    /// Playlist, unless it's the panel with focus.
    fn draw_bottom(&mut self, frame: &mut Frame, area: Rect) {
        // revamp-ui: the sidebar on the left, the view it picks on the
        // right. The current playlist and the queue are hidden for now.
        // Narrow: the view takes the width, and the sidebar is a drawer
        // over it while it has focus.
        self.side.narrow = area.width < sidebar::DRAWER_BELOW;
        if self.side.narrow {
            self.draw_view(frame, area);
            if self.side.now_playing {
                // Now Playing has no title row to put ☰ in: over the
                // Player's free top row.
                let menu = sidebar::menu_hit(area, self.t().base.is_none());
                frame.render_widget(Span::from("☰").fg(self.t().accent).bold(), menu);
            }
            self.hits.push((sidebar::menu_hit(area, self.t().base.is_none()), Hit::Panel(Focus::Sidebar)));
            if self.focus == Focus::Sidebar {
                let drawer = Rect { width: sidebar::SIDEBAR_WIDTH.min(area.width), ..area };
                frame.render_widget(Clear, drawer);
                self.draw_sidebar(frame, drawer);
            }
            return;
        }
        let [side, content] =
            Layout::horizontal([Constraint::Length(sidebar::SIDEBAR_WIDTH), Constraint::Fill(1)]).areas(area);
        self.draw_sidebar(frame, side);
        self.draw_view(frame, content);
    }

    /// The view the sidebar picks.
    fn draw_view(&mut self, frame: &mut Frame, content: Rect) {
        if self.side.now_playing {
            return self.draw_now_playing(frame, content);
        }
        if self.side.playlists {
            if self.side.preview.is_some() {
                return self.draw_saved_preview(frame, content);
            }
            return self.draw_playlist(frame, content);
        }
        self.draw_main(frame, content);
    }

    /// The layout before revamp-ui, kept to compare.
    #[allow(dead_code)]
    fn draw_bottom_tabs(&mut self, frame: &mut Frame, area: Rect) {
        if !self.wide_shows_playlist() {
            return self.draw_main(frame, area);
        }
        match (self.screen, self.tier) {
            (Screen::Wide, _) => {
                let share = match self.main_tab {
                    0 => 30,
                    2 if self.yt_even() => 30,
                    _ => 20,
                };
                let [main, playlist] =
                    Layout::horizontal([Constraint::Percentage(100 - share), Constraint::Percentage(share)])
                        .areas(area);
                self.draw_main(frame, main);
                self.draw_playlist(frame, playlist);
            }
            (Screen::Narrow, Tier::Full) => {
                // The tab bar and Artist / Album.
                let [main, playlist] =
                    Layout::vertical([Constraint::Length(1 + LIBRARY_TOP_ROWS), Constraint::Fill(1)]).areas(area);
                self.draw_main(frame, main);
                self.draw_playlist(frame, playlist);
            }
            _ if self.last_was_playlist => self.draw_playlist(frame, area),
            _ => self.draw_main(frame, area),
        }
    }

    fn draw_player(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = self.focus == Focus::Player;
        let inner = draw_panel(t, frame, area, self.body, focused, panel(t, "", focused));
        self.hits.push((area, Hit::Panel(Focus::Player)));
        // The name on top, centered, just the letters, a row from the
        // edge; and a row free at the bottom too.
        let [_, title_bar, inner, _] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(inner);
        frame.render_widget(Line::from(t!("TUInamp Jukebox").fg(t.accent).bold()).centered(), title_bar);
        self.hits.push((title_hit(title_bar), Hit::About));

        // revamp-ui: the head unit on top (art, visualizer, the track's
        // quality), then the track, the seek bar the whole width, and the
        // controls on one row, like the transport bar's.
        let (_, modes_width, _) = self.control_widths();
        let [head, track, _, seek, controls] = Layout::vertical([
            Constraint::Min(art::ROWS),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(SEEK_ROWS),
            Constraint::Length(1),
        ])
        .areas(inner);

        // Head unit: album art, square (cells are about twice as tall as
        // wide) and as tall as the visualizer, then the visualizer, then
        // the quality.
        let side = (head.height * 2).min(head.width.saturating_sub(11 + modes_width));
        let [cover, viz, quality] =
            Layout::horizontal([Constraint::Length(side), Constraint::Min(10), Constraint::Length(modes_width)])
                .spacing(1)
                .areas(head);
        let cover = Rect { height: cover.height.min(cover.width.div_ceil(2)), ..cover };

        // Before `entry` below borrows `self`, since this needs `&mut self`.
        let bars = self.spectrum_bars(self.vis.mode.bars_for(viz.width, viz.height));
        self.viz_bars = bars.iter().map(|&v| (v * 100.0) as u64).collect();
        // The visualizer fades its bars into `bg`, so give it the panel's.
        let lit;
        let vis_theme = if focused && t.base.is_some() {
            lit = Theme { bg: t.panel_focus, ..t.clone() };
            &lit
        } else {
            t
        };
        self.animating |= self.vis.draw(vis_theme, frame.buffer_mut(), viz, &bars, &self.samples);
        self.hits.push((viz, Hit::Visualizer));
        // On the radio, the player shows the station instead of a track.
        let radio = self.radio_resume.is_some();
        // Larry, when there's no art: asleep without music, else going
        // round his looks (so the screen keeps being drawn).
        let eyes = if !self.playing {
            larry::EYES_ASLEEP
        } else if !self.larry_animation {
            larry::EYES_OPEN
        } else {
            self.animating |= radio || self.cover.is_none();
            larry::eyes_at(self.started.elapsed().as_millis() as u64)
        };
        let entry = if radio { None } else { self.queue().current_entry() };

        match &self.cover {
            _ if radio => draw_placeholder(t, frame, cover, self.g().radio, eyes),
            // Half blocks under a dialog, so the backdrop dims them too.
            Some(c) => c.render(cover, frame.buffer_mut(), self.kitty.as_ref().filter(|_| !self.dialog_open())),
            None => {
                let icon = entry.map_or(self.g().music, |e| track_icon(self.g(), &e.path));
                draw_placeholder(t, frame, cover, icon, eyes)
            }
        }


        let (bitrate, rate) = if radio {
            let info = self.live.as_ref().map(|l| l.stream.info()).unwrap_or_default();
            (
                info.bitrate.map(|b| t!("{b} kbps", b = b)).unwrap_or_default(),
                t!("LIVE").to_string(),
            )
        } else {
            (
                entry
                    .and_then(|e| e.bitrate)
                    .map(|b| t!("{b} kbps", b = b))
                    .unwrap_or_default(),
                entry
                    .and_then(|e| e.sample_rate)
                    .map(|r| format!("{:.1} kHz", r as f64 / 1000.0))
                    .unwrap_or_default(),
            )
        };
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(format!(" {bitrate}").bold()),
                Line::from(format!(" {rate}").fg(t.dim)),
                Line::from(vec![
                    Span::raw(" "),
                    Span::from(format!("{}x", if radio { 1.0 } else { self.speed }))
                        .fg(if self.speed != 1.0 && !radio { t.accent } else { t.dim }),
                    Span::from(match self.ab {
                        _ if radio => "",
                        Some((_, Some(_))) => " A-B",
                        Some((_, None)) => " A-",
                        None => "",
                    })
                    .fg(t.search),
                ]),
            ]),
            quality,
        );

        self.draw_track_seek(frame, track, seek);
        self.draw_controls_row(frame, controls);
    }

    /// The Player on a short screen: the title if there's room, the
    /// track, the seek bar (up to SEEK_ROWS) and one row of controls.
    fn draw_player_compact(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = self.focus == Focus::Player;
        let inner = draw_panel(t, frame, area, self.body, focused, panel(t, "", focused));
        self.hits.push((area, Hit::Panel(Focus::Player)));
        let rows = inner.height;
        // Track and controls always; then the seek bar, the title, and
        // free rows between them, as the height allows.
        let title = u16::from(rows >= 5);
        let seek_rows = rows.saturating_sub(2 + title).clamp(1, SEEK_ROWS);
        let used = 2 + title + seek_rows;
        let spacing = u16::from(rows >= used + 2 + title);
        let mut constraints = vec![Constraint::Length(title)];
        constraints.extend([Constraint::Length(1), Constraint::Length(seek_rows), Constraint::Length(1)]);
        let areas = Layout::vertical(constraints).spacing(spacing).flex(Flex::Center).split(inner);
        if title > 0 {
            frame.render_widget(Line::from(t!("TUInamp Jukebox").fg(t.accent).bold()).centered(), areas[0]);
            self.hits.push((title_hit(areas[0]), Hit::About));
        }
        self.draw_track_seek(frame, areas[1], areas[2]);
        self.draw_controls_row(frame, areas[3]);
        // As the transport bar (under the panels), its track opens Now
        // Playing.
        if self.tier.has_panels() {
            self.hits.push((areas[1], Hit::NowPlaying));
        }
    }

    /// The compact Player's controls on one row: the transport buttons,
    /// shuffle / repeat / EQ, and the volume with a bar lying down.
    fn draw_controls_row(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let g = self.g();
        let play_pause = if self.playing { g.pause } else { g.play };
        let mut spans = Vec::new();
        let mut hits = Vec::new();
        for (icon, primary, hit) in [
            (g.prev, false, Hit::Prev),
            (play_pause, true, Hit::PlayPause),
            (g.stop, false, Hit::Stop),
            (g.next, false, Hit::Next),
        ] {
            spans.extend([button(t, icon, primary), Span::raw(" ")]);
            hits.extend([Some(hit), None]);
        }
        spans.push(Span::raw(" "));
        hits.push(None);
        for (text, on, hit) in [
            (g.shuffle.to_string(), self.shuffle, Hit::Shuffle),
            (self.repeat_label(), self.repeat != Repeat::Off, Hit::Repeat),
            (self.eq_label(), self.eq.on, Hit::Eq),
        ] {
            spans.push(toggle(t, text, on));
            hits.push(Some(hit));
        }
        let left = Line::from(spans);
        line_hits(&mut self.hits, area, &left, hits);
        let left_width = left.width() as u16;
        frame.render_widget(left, area);

        // The volume on the right: its label, then a bar of what's left,
        // up to 12 cells, in eighths of a cell.
        let label = format!("{} ", self.volume_label());
        let label_width = Span::raw(label.as_str()).width() as u16;
        let room = area.width.saturating_sub(left_width + 2);
        if room < label_width {
            return;
        }
        let bar_width = (room - label_width).min(12);
        let [_, label_area, bar] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(label_width), Constraint::Length(bar_width)])
                .areas(area);
        frame.render_widget(Line::from(label.fg(t.fg)), label_area);
        self.hits.push((label_area, Hit::Mute));
        if bar_width == 0 {
            return;
        }
        self.hits.push((bar, Hit::Volume));
        let vol = if self.muted { 0 } else { self.volume };
        let filled = vol as usize * bar_width as usize * 8 / 100;
        const EIGHTHS: [&str; 9] = [" ", "▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];
        let cells: Vec<Span> = (0..bar_width as usize)
            .map(|k| match filled.saturating_sub(k * 8).min(8) {
                0 => "░".fg(t.dim),
                n => EIGHTHS[n].fg(t.volume),
            })
            .collect();
        frame.render_widget(Line::from(cells), bar);
    }

    /// The track line (sliding when it's too long) and the seek bar under
    /// it; on the radio, the station and how long it's been on air.
    fn draw_track_seek(&mut self, frame: &mut Frame, track: Rect, seek: Rect) {
        let t = self.t();
        let radio = self.radio_resume.is_some();
        let entry = if radio { None } else { self.queue().current_entry() };
        let len = entry.map_or(0.0, Entry::secs);
        // Bars grow up from the bottom row; one-line things sit there too.
        let seek_bottom = Rect { y: seek.bottom().saturating_sub(1), height: 1, ..seek };
        // Track name
        let track_line = match entry {
            _ if radio => self.radio_track_line(),
            Some(e) => Line::from(vec![
                Span::from(e.title.as_str()).bold(),
                // Leave out what's empty (YouTube songs have no album).
                Span::from(
                    [e.artist.as_str(), e.album.as_str()]
                        .iter()
                        .filter(|s| !s.is_empty())
                        .map(|s| format!(" - {s}"))
                        .collect::<String>(),
                )
                .fg(t.muted),
            ]),
            None => Line::from(t!("Nothing loaded: add tracks from the library with p").fg(t.dim)),
        };
        // Too long to fit: slide back and forth, resting at each end.
        let overflow = track_line.width().saturating_sub(track.width as usize);
        let offset = marquee_offset(overflow, self.marquee_start.elapsed());
        frame.render_widget(Paragraph::new(track_line).scroll((0, offset)), track);

        let wave = entry.and_then(|e| {
            let (path, w) = self.waveform.as_ref()?;
            (*path == e.path).then_some(w)
        });
        if radio {
            frame.render_widget(self.radio_live_line(seek_bottom.width as usize), seek_bottom);
        } else {
            let w = wave.cloned();
            self.draw_seek(frame, seek, len, w.as_ref());
        }
        self.animating |= overflow > 0;
    }

    /// The seek bar, SEEK_ROWS rows tall: the track's waveform once it's
    /// known, else a plain bar on the bottom row. The time so far on the left, the
    /// length on the right, both in columns as wide as the longest time can
    /// be, so the bar doesn't change size as the numbers do.
    fn draw_seek(&mut self, frame: &mut Frame, area: Rect, len: f64, wave: Option<&waveform::Waveform>) {
        let t = self.t();
        let top = Rect { height: 1, ..area };
        let bottom = Rect { y: area.bottom().saturating_sub(1), height: 1, ..area };
        let time_text = if self.show_remaining {
            format!("-{}", mmss(len - self.position))
        } else {
            mmss(self.position)
        };
        let total = mmss(len);
        // Room for "-04:52" plus a space next to the bar.
        let label = total.chars().count() + 2;
        let width = (area.width as usize).saturating_sub(2 * label);
        let bar_x = area.x + label as u16;
        self.hits.push((
            Rect {
                x: bar_x,
                width: width as u16,
                ..area
            },
            Hit::Seek,
        ));
        frame.render_widget(
            Line::from(vec![
                Span::from(format!("{time_text:<label$}")).fg(t.accent).bold(),
                Span::raw(" ".repeat(width)),
                Span::from(format!("{total:>label$}")).fg(t.dim),
            ]),
            bottom,
        );
        let bar_row = |row: Rect| Rect {
            x: bar_x,
            width: width as u16,
            ..row
        };
        match wave {
            Some(w) => {
                let played = if len > 0.0 {
                    ((self.position / len).clamp(0.0, 1.0) * width as f64).round() as usize
                } else {
                    0
                };
                // Two bars per cell, see `wave_rows`.
                let rows = wave_rows(t, &w.columns(width * 2), played, area.height as usize);
                for (y, row) in (area.y..).zip(rows) {
                    frame.render_widget(Line::from(row), bar_row(Rect { y, ..top }));
                }
            }
            None => {
                // A local file is all there from the start, so it counts as
                // fully buffered. Youtube streams will report how far
                // they've downloaded here instead.
                let bar = seek_bar(t, width, self.position, len, len);
                frame.render_widget(Line::from(bar.to_vec()), bar_row(bottom));
            }
        }
        // After `g`: where g 0…g 9 would land, over the bar.
        if self.pending.as_deref().is_some_and(|p| self.keys.seeks_after(p))
            && len > 0.0
            && width > 0
        {
            let row = bar_row(top);
            let buf = frame.buffer_mut();
            for n in 0..10u8 {
                let x = row.x + (n as f64 / 10.0 * (width - 1) as f64).round() as u16;
                buf[(x, row.y)].set_char((b'0' + n) as char).set_fg(t.search).modifier.insert(Modifier::BOLD);
            }
        }
        // A-B repeat: A and B over the bar, where they are.
        if let Some((a, b)) = self.ab
            && len > 0.0
            && width > 0
        {
            let row = bar_row(top);
            let buf = frame.buffer_mut();
            for (secs, mark) in std::iter::once((a, 'A')).chain(b.map(|b| (b, 'B'))) {
                let x = row.x + ((secs / len).clamp(0.0, 1.0) * (width - 1) as f64).round() as u16;
                buf[(x, row.y)].set_char(mark).set_fg(t.search).modifier.insert(Modifier::BOLD);
            }
        }
    }

    /// The repeat toggle's label.
    fn repeat_label(&self) -> String {
        let g = self.g();
        match self.repeat {
            Repeat::Playlist => format!("{} ALL", g.repeat),
            Repeat::Single => format!("{} 1", g.repeat),
            Repeat::Off => format!("{} OFF", g.repeat),
        }
    }

    /// The EQ toggle's label: the icon and EQ, or just EQ without icons.
    fn eq_label(&self) -> String {
        let g = self.g();
        if g.eq == "EQ" { g.eq.to_string() } else { format!("{} EQ", g.eq) }
    }

    /// The volume's label: the speaker (or muted one) and the percentage.
    fn volume_label(&self) -> String {
        let g = self.g();
        let vol = if self.muted { 0 } else { self.volume };
        format!("{} {vol:>3}%", if self.muted { g.mute } else { g.vol })
    }

    /// How wide the Player's columns of controls are: the widest button
    /// (pause and play may differ), the widest of the toggles (repeat OFF)
    /// and the quality lines, and the volume label at 100%, so nothing
    /// moves as they change.
    fn control_widths(&self) -> (u16, u16, u16) {
        let g = self.g();
        let w = |s: &str| Span::raw(s).width() as u16;
        let transport = [g.prev, g.play, g.pause, g.stop, g.next].into_iter().map(w).max().unwrap_or(1) + 4;
        let modes = [w(g.shuffle), w(&format!("{} OFF", g.repeat)), w(&self.eq_label()), w("9999 kbps")]
            .into_iter()
            .max()
            .unwrap_or(1)
            + 2;
        let volume = w(g.vol).max(w(g.mute)) + 6;
        (transport, modes, volume)
    }

    /// Previous, play / pause, stop and next, one under the other, a row
    /// apart while there's room.
    #[allow(dead_code)] // revamp-ui: the controls are one row
    fn draw_transport(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let g = self.g();
        let play_pause = if self.playing { g.pause } else { g.play };
        let buttons = [
            (g.prev, false, Hit::Prev),
            (play_pause, true, Hit::PlayPause),
            (g.stop, false, Hit::Stop),
            (g.next, false, Hit::Next),
        ];
        let spacing = u16::from(area.height >= 7);
        let rows: [Rect; 4] = Layout::vertical([Constraint::Length(1); 4]).spacing(spacing).areas(area);
        for ((icon, primary, hit), row) in buttons.into_iter().zip(rows) {
            // As wide as the column, the icon in the middle.
            let pad = (row.width as usize).saturating_sub(Span::raw(icon).width());
            let label = format!("{}{icon}{}", " ".repeat(pad / 2), " ".repeat(pad - pad / 2));
            frame.render_widget(Span::styled(label, button(t, icon, primary).style), row);
            self.hits.push((row, hit));
        }
    }

    /// Shuffle, repeat and EQ, one under the other.
    #[allow(dead_code)] // revamp-ui: the controls are one row
    fn draw_modes(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let [shuffle, repeat, eq] = Layout::vertical([Constraint::Length(1); 3]).areas(area);
        let toggles = [
            (shuffle, self.g().shuffle.to_string(), self.shuffle, Hit::Shuffle),
            (repeat, self.repeat_label(), self.repeat != Repeat::Off, Hit::Repeat),
            (eq, self.eq_label(), self.eq.on, Hit::Eq),
        ];
        for (row, text, on, hit) in toggles {
            frame.render_widget(Line::from(toggle(t, text, on)), row);
            self.hits.push((row, hit));
        }
    }

    /// The volume: its label, and under it a bar that fills up from the
    /// bottom.
    #[allow(dead_code)] // revamp-ui: the controls are one row
    fn draw_volume(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let [label, _, bar] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Fill(1)]).areas(area);
        frame.render_widget(Line::from(format!(" {}", self.volume_label()).fg(t.fg)), label);
        self.hits.push((label, Hit::Mute));
        // Three cells wide, in the middle of the column. Eighths of a
        // cell, so each row is 8 steps.
        let [bar] = Layout::horizontal([Constraint::Length(3)]).flex(Flex::Center).areas(bar);
        self.hits.push((bar, Hit::Volume));
        let vol = if self.muted { 0 } else { self.volume };
        let filled = vol as usize * bar.height as usize * 8 / 100;
        const EIGHTHS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
        for (k, y) in (bar.y..bar.bottom()).rev().enumerate() {
            let n = filled.saturating_sub(k * 8).min(8);
            let cell = match n {
                0 => "░".fg(t.dim),
                n => EIGHTHS[n].fg(t.volume),
            };
            let row = Line::from(vec![cell; bar.width as usize]);
            frame.render_widget(row, Rect { y, height: 1, ..bar });
        }
    }

    /// What the radio is doing, in a few words.
    fn radio_state(&self) -> &'static str {
        match &self.live {
            Some(l) if l.attached && l.stream.buffering() => t!("Buffering…"),
            Some(l) if l.attached => "",
            Some(l) if l.stream.connected() => t!("Buffering…"),
            Some(_) => t!("Connecting…"),
            None => t!("Stopped · c to play"),
        }
    }

    /// The player's track line on the radio: station, then the song.
    fn radio_track_line(&self) -> Line<'static> {
        let t = self.t();
        let Some(st) = &self.radio_resume else {
            return Line::default();
        };
        let song = self.live.as_ref().and_then(|l| l.stream.title());
        let after = match (self.radio_state(), song) {
            ("", Some(song)) => song,
            ("", None) => t!("no song title").into(),
            (state, _) => state.into(),
        };
        Line::from(vec![
            Span::from(st.name.clone()).bold(),
            Span::from(format!(" - {after}")).fg(t.muted),
        ])
    }

    /// Where the seek bar goes on the radio: how long it's been on air,
    /// and the recording if there is one.
    fn radio_live_line(&self, width: usize) -> Line<'static> {
        let t = self.t();
        let on_air = self.live.as_ref().and_then(|l| l.on_air);
        let (label, style) = match on_air {
            Some(at) => (
                format!("● LIVE {} ", clock(at.elapsed().as_secs())),
                Style::new().fg(t.accent).bold(),
            ),
            None if self.live.is_some() => (t!("◌ TUNING IN ").into(), Style::new().fg(t.dim)),
            None => (t!("■ STOPPED ").into(), Style::new().fg(t.dim)),
        };
        let rec = self
            .live
            .as_ref()
            .and_then(|l| l.stream.recording())
            .map(|r| format!(" ● REC {}", clock(r.secs)))
            .unwrap_or_default();
        let used = Span::from(label.as_str()).width() + Span::from(rec.as_str()).width();
        let rule = if on_air.is_some() { "━" } else { "─" };
        Line::from(vec![
            Span::styled(label, style),
            Span::from(rule.repeat(width.saturating_sub(used))).fg(if on_air.is_some() {
                t.volume
            } else {
                t.dim
            }),
            Span::from(rec).fg(radio::art::REC_RED).bold(),
        ])
    }

    /// The Youtube tab: the search line on top, the results under it.
    /// The Youtube tab: My YouTube (your likes and playlists) on the
    /// left, a quarter of the width, and the results beside it. On a
    /// narrow screen, just the one with focus.
    #[allow(dead_code)] // revamp-ui: the sidebar has My YouTube
    fn draw_youtube(&mut self, frame: &mut Frame, area: Rect) {
        use Constraint::Percentage as P;
        let (lists, results) = if self.screen == Screen::Wide {
            // Of the 70% left by the Playlist: 30 and 40 of the whole.
            let split = if self.yt_even() {
                [Constraint::Ratio(3, 7), Constraint::Ratio(4, 7)]
            } else {
                [P(25), P(75)]
            };
            let [l, r] = Layout::horizontal(split).areas(area);
            (Some(l), Some(r))
        } else if self.frame_width >= TWO_PANES_MIN_WIDTH {
            let [l, r] = Layout::horizontal([P(35), P(65)]).areas(area);
            (Some(l), Some(r))
        } else if self.yt_side {
            (Some(area), None)
        } else {
            (None, Some(area))
        };
        if let Some(area) = lists {
            self.draw_yt_lists(frame, area);
        }
        if let Some(area) = results {
            self.draw_yt_results(frame, area);
        }
    }

    /// My YouTube: Liked videos, Liked music, Watch later, then your
    /// playlists. Without a profile, how to get one.
    #[allow(dead_code)] // revamp-ui: the sidebar has My YouTube
    fn draw_yt_lists(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = matches!(self.focus, Focus::Library(_)) && self.yt_side;
        let n = self.yt_lists.len();
        let sel = self.yt_lists_state.selected().filter(|_| n > 0);
        let right = if n == 0 { String::new() } else { position(sel.map_or(0, |i| i + 1), n) };
        let body = titled_pane(t, frame, area, self.body, focused, panel(t, "", focused), &Glyphs::title(self.g().t_my_youtube, t!("My YouTube")), &right);
        // Whose lists these are, in the row under the title.
        if !self.yt_profile.is_empty() && body.y > area.y {
            let row = Rect { y: body.y - 1, height: 1, ..body };
            let hint = if self.yt_recent.is_empty() { "" } else { t!("P switch ") };
            let room = (row.width as usize).saturating_sub(hint.len() + 2);
            let label = settings_dialog::shorten(&self.yt_profile_label, room);
            frame.render_widget(Line::from(format!(" {label}").fg(t.muted)), row);
            frame.render_widget(Line::from(hint.fg(t.dim)).right_aligned(), row);
        }
        // Anywhere in it focuses it (a tap on a row picks the row too).
        // (Past the end: no row.)
        self.hits.push((body, Hit::Rows { list: RowList::YtLists, first: usize::MAX / 2 }));
        if self.yt_profile.is_empty() {
            let step = |n: &'static str, text: &'static str| {
                Line::from(vec![Span::from(n).fg(t.accent).bold(), Span::from(text).fg(t.fg)])
            };
            let text = vec![
                Line::from(t!(" No YouTube profile yet").fg(t.muted).bold()),
                Line::from(t!(" To see your likes and playlists:").fg(t.dim)),
                Line::default(),
                step(" 1 ", t!("Sign in to youtube.com in Firefox (or Chrome, Brave…)")),
                step(" 2 ", t!("Press Space, then y, then p")),
                step(" 3 ", t!("Pick your browser's profile, Enter")),
                step(" 4 ", t!("Your lists show up here")),
                Line::default(),
                Line::from(t!(" No browser on this device (Termux)? Type the path").fg(t.dim)),
                Line::from(t!(" of a cookies.txt instead. ? tells how to get one.").fg(t.dim)),
            ];
            let height = wrapped_height(&text, body.width).min(body.height);
            let para = Paragraph::new(text).wrap(Wrap { trim: false });
            let [mid] = Layout::vertical([Constraint::Length(height)]).flex(Flex::Center).areas(body);
            frame.render_widget(para, mid);
            return;
        }
        // Under the lists: loading, or why your playlists aren't there.
        let note = if self.yt_lists_loading {
            Some(Line::from(t!(" Loading your playlists…").fg(t.dim)))
        } else {
            self.yt_lists_error.as_ref().map(|e| Line::from(format!(" {e}").fg(radio::art::REC_RED)))
        };
        let note_height =
            note.as_ref().map_or(0, |l| (wrapped_height(std::slice::from_ref(l), body.width) + 1).min(body.height / 2));
        let note = note.map(|l| Paragraph::new(l).wrap(Wrap { trim: true }));
        let typing = self.yt_filtering == Some(YtFilter::Lists);
        let filter_height = u16::from(typing || !self.yt_lists_filter.is_empty());
        let [filter_area, list_area, note_area] = Layout::vertical([
            Constraint::Length(filter_height),
            Constraint::Fill(1),
            Constraint::Length(note_height),
        ])
        .areas(body);
        frame.render_widget(Line::from(filter_line(t, &self.yt_lists_filter, typing)), filter_area);
        if n == 0 && filter_height > 0 {
            centered_message(t, frame, list_area, t!("No list matches."));
        }
        if let Some(note) = note {
            let [_, line] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(note_area);
            frame.render_widget(note, line);
        }
        let open = self.yt_open.clone();
        let shown = visible_rows(self.yt_lists_state.offset_mut(), sel, n, list_area.height as usize);
        let rows = self.yt_lists[shown.clone()].iter().zip(shown.clone()).map(|(list, i)| {
            let icon = match list.kind {
                youtube::ListKind::Liked => self.g().liked,
                youtube::ListKind::MusicLiked => self.g().liked_music,
                youtube::ListKind::WatchLater => self.g().watch_later,
                youtube::ListKind::Playlist => self.g().yt_playlist,
            };
            let row = Row::new(vec![Cell::from(icon), Cell::from(list.title.clone())]).style(stripe(t, i));
            if open.as_ref() == Some(&list.id) { row.fg(t.playing).bold() } else { row }
        });
        let table = Table::new(rows, [Constraint::Length(1), Constraint::Fill(1)])
            .column_spacing(1)
            .row_highlight_style(selection(t, focused));
        let mut state = TableState::default().with_selected(slice_state(sel, &shown));
        frame.render_stateful_widget(table, list_area, &mut state);
        self.hits.push((list_area, Hit::Rows { list: RowList::YtLists, first: shown.start }));
    }

    /// The search's results, or the songs of the list opened in My YouTube.
    fn draw_yt_results(&mut self, frame: &mut Frame, area: Rect) {
        // A search, typed or its results (where Enter plays one song), is
        // drawn in the search color: the accent and the titles take it,
        // so the border, title, selection and icons all do. One of your
        // lists (Enter plays on to its end) keeps the usual accent.
        let searching = self.yt_typing || (self.yt_open.is_none() && !self.yt_query.is_empty());
        let search_theme;
        let t: &Theme = if searching {
            let base = self.t();
            search_theme = Theme { accent: base.search, title: base.search, ..base.clone() };
            &search_theme
        } else {
            self.t()
        };
        let focused = matches!(self.focus, Focus::Library(_)) && !self.yt_side;
        let n = self.yt_results.len();
        let sel = self.yt_state.selected();
        // The border too, focused or not (thick while typing, as in the
        // library).
        let mut block = panel(t, "", focused);
        if self.yt_typing {
            block = block.border_type(BorderType::Thick).border_style(Style::new().fg(t.search));
        } else if searching {
            block = block.border_style(Style::new().fg(t.search));
        }
        let body = titled_pane(
            t,
            frame,
            area,
            self.body,
            focused,
            block,
            &Glyphs::title(self.g().t_youtube, t!("Youtube")),
            &position(sel.map_or(0, |i| i + 1), n),
        );
        let [query, _, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Fill(1)]).areas(body);
        let line = if self.yt_typing {
            Line::from(vec![
                Span::from(t!(" SEARCH ")).bg(t.search).fg(t.on_accent).bold(),
                Span::from(" ").fg(t.search),
                Span::from(self.yt_input.clone()).fg(t.fg).bold(),
                Span::from("█").fg(t.search),
            ])
        } else if let Some(list) = self.open_list_title() {
            let mut spans = vec![
                Span::from(format!(" {} ", self.g().yt_playlist)).fg(t.accent),
                Span::from(list).fg(t.search).bold(),
            ];
            let typing = self.yt_filtering == Some(YtFilter::Songs);
            if self.yt_searching {
                spans.push(Span::from(t!("  loading…")).fg(t.dim));
            } else if typing || !self.yt_filter.is_empty() {
                spans.push(Span::raw(" "));
                spans.extend(filter_line(t, &self.yt_filter, typing));
            } else {
                spans.push(Span::from(t!("  / filter · ␣ y s search")).fg(t.dim));
            }
            Line::from(spans)
        } else if self.yt_query.is_empty() {
            Line::from(t!(" Press / to search YouTube").fg(t.dim))
        } else {
            Line::from(vec![
                Span::from(format!(" {} ", self.g().youtube)).fg(t.accent),
                Span::from(self.yt_query.clone()).fg(t.search).bold(),
                Span::from(if self.yt_searching { t!("  searching…") } else { t!("  / new search") }).fg(t.dim),
            ])
        };
        frame.render_widget(line, query);
        self.hits.push((query, Hit::Search));
        if n == 0 {
            // A tap in the empty pane still focuses it.
            self.hits.push((body, Hit::Rows { list: RowList::Youtube, first: 0 }));
            let failed = self.yt_failed.as_ref().map(|e| t!("Couldn't get it: {e}", e = e));
            let msg = if let Some(e) = failed.as_deref().filter(|_| !self.yt_searching) {
                e
            } else if self.yt_searching && self.yt_open.is_some() {
                t!("Loading the list…")
            } else if self.yt_searching {
                t!("Searching…")
            } else if self.yt_open.is_some() && !self.yt_all.is_empty() {
                t!("No song in this list matches.")
            } else if self.yt_open.is_some() {
                t!("Nothing playable in this list.")
            } else if self.yt_query.is_empty() {
                t!("Search YouTube's songs with /. Enter plays one, p adds it to the playlist.")
            } else {
                t!("Nothing found.")
            };
            return centered_message(t, frame, body, msg);
        }
        let playing = self.loaded.clone().or_else(|| self.yt_stream.as_ref().map(|y| y.path.clone()));
        let shown = visible_rows(self.yt_state.offset_mut(), sel, n, body.height as usize);
        let rows = self.yt_results[shown.clone()].iter().zip(shown.clone()).map(|(song, i)| {
            let path = youtube::path_for(&song.id);
            let here = playing.as_ref() == Some(&path);
            // Downloaded already, or on its way.
            let state = if path.exists() {
                "●"
            } else if self.yt.is_fetching(&song.id) {
                "…"
            } else {
                " "
            };
            let row = Row::new(vec![
                Cell::from(if here { self.g().play } else { self.g().youtube }),
                Cell::from(song.title.clone()),
                Cell::from(song.channel.clone()).fg(t.muted),
                Cell::from(state).fg(t.dim),
                Cell::from(mmss(song.secs as f64)).fg(t.dim),
            ])
            .style(stripe(t, i));
            if here { row.fg(t.playing).bold() } else { row }
        });
        let table = Table::new(
            rows,
            [
                Constraint::Length(1),
                Constraint::Fill(2),
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Length(5),
            ],
        )
        .row_highlight_style(selection(t, focused));
        let mut state = TableState::default().with_selected(slice_state(sel, &shown));
        frame.render_stateful_widget(table, body, &mut state);
        self.hits.push((
            body,
            Hit::Rows {
                list: RowList::Youtube,
                first: shown.start,
            },
        ));
    }

    /// The Radio tab: the stations on top, the radio itself below.
    fn draw_radio(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        // Wide: stations on the left at full height, the radio beside them.
        // Otherwise the radio on top and a short stations list under it:
        // borders (if any), title and gap, then STATION_ROWS rows.
        let wide = self.screen == Screen::Wide;
        let chrome = if t.base.is_some() { 2 } else { 4 };
        let [radio_area, list_area] = if wide {
            let [list, radio] = Layout::horizontal([Constraint::Percentage(50); 2]).areas(area);
            [radio, list]
        } else {
            Layout::vertical([Constraint::Fill(1), Constraint::Length(chrome + STATION_ROWS)]).areas(area)
        };
        let focused = matches!(self.focus, Focus::Library(_));
        let n = self.stations.list.len();
        let sel = self.selected_station();
        let body = titled_pane(
            t,
            frame,
            list_area,
            self.body,
            focused,
            panel(t, "", focused),
            &Glyphs::title(self.g().t_stations, t!("Stations")),
            &position(sel.map_or(0, |i| i + 1), n),
        );
        // The count footer only when there's room; the title has "x/n" anyway.
        let body = if wide {
            let [body, footer] =
                Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(body);
            bar(
                frame,
                footer,
                Line::default(),
                None,
                Line::from(t!("{n} stations ", n = n).fg(t.dim)),
            );
            body
        } else {
            body
        };
        if n == 0 {
            centered_message(t, frame, body, t!("No stations yet. Press a to add one."));
        } else {
            let on_air = self.radio_row();
            let live = self.live.is_some();
            let shown = visible_rows(self.station_state.offset_mut(), sel, n, body.height as usize);
            let rows = self.stations.list[shown.clone()].iter().zip(shown.clone()).map(|(st, i)| {
                let here = Some(i) == on_air;
                let marker = match (here, live) {
                    (true, true) => self.g().play,
                    (true, false) => self.g().stop,
                    _ => " ",
                };
                let row = Row::new(vec![
                    Cell::from(marker),
                    Cell::from(st.name.clone()),
                    Cell::from(st.url.clone()).fg(t.dim),
                ])
                .style(stripe(t, i));
                if here { row.fg(t.playing).bold() } else { row }
            });
            let table = Table::new(
                rows,
                [Constraint::Length(1), Constraint::Fill(1), Constraint::Fill(2)],
            )
            .row_highlight_style(selection(t, focused));
            let mut state = TableState::default().with_selected(slice_state(sel, &shown));
            frame.render_stateful_widget(table, body, &mut state);
            self.hits.push((
                body,
                Hit::Rows {
                    list: RowList::Stations,
                    first: shown.start,
                },
            ));
        }

        let inner = draw_panel(t, frame, radio_area, self.body, false, panel(t, "", false));
        let [head, _, inner] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(inner);
        let title_color = if t.base.is_some() { t.muted } else { t.title };
        frame.render_widget(Line::from(format!(" {}", Glyphs::title(self.g().t_on_air, t!("On air"))).fg(title_color).bold()), head);
        self.draw_radio_art(frame, inner);
    }

    /// The tabletop radio, animated while it plays, and what's on under it.
    fn draw_radio_art(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let live = self.live.as_ref();
        let sounding = live.is_some_and(|l| l.attached && !l.stream.buffering());
        let ms = self.marquee_start.elapsed().as_millis();

        // The needle slides to the station's spot on the dial (or the
        // selected one's, with the radio off), and trembles a bit on air.
        let n = self.stations.list.len();
        let row = self.radio_row().or(self.selected_station());
        let target = match row {
            Some(i) if n > 1 => i as f32 / (n - 1) as f32,
            _ => 0.5,
        };
        self.needle += (target - self.needle) * 0.25;
        // Still sliding to the station picked.
        self.animating |= (target - self.needle).abs() > 0.001;
        let wobble = if sounding { (ms as f32 / 400.0).sin() * 0.015 } else { 0.0 };

        let levels: Vec<f32> = if sounding && !self.viz_bars.is_empty() {
            // The loudest of the visualizer's bars in each slice of it.
            let bars = &self.viz_bars;
            let cells = radio::art::GRILLE;
            (0..cells)
                .map(|c| {
                    let start = c * bars.len() / cells;
                    let end = ((c + 1) * bars.len() / cells).max(start + 1);
                    bars[start..end].iter().copied().max().unwrap_or(0) as f32 / 100.0
                })
                .collect()
        } else {
            Vec::new()
        };
        let waves = match live {
            _ if sounding => (ms / 300 % 4) as usize,
            // Tuning in: one wave, blinking.
            Some(_) => (ms / 500 % 2) as usize,
            None => 0,
        };
        let recording = live.and_then(|l| l.stream.recording());
        let name = self
            .radio_resume
            .as_ref()
            .or(row.and_then(|i| self.stations.list.get(i)))
            .map(|s| s.name.clone());
        let overflow = name.as_ref().map_or(0, |n| {
            n.chars()
                .count()
                .saturating_sub(radio::art::name_width(recording.is_some()))
        });
        self.animating |= overflow > 0;
        let scene = radio::art::Scene {
            station: name.as_deref(),
            scroll: marquee_offset(overflow, self.marquee_start.elapsed()) as usize,
            needle: self.needle + wobble,
            levels: &levels,
            waves,
            on: live.is_some(),
            recording: recording.is_some(),
        };

        // Under the radio: the song, details, and recording.
        let mut info = Vec::new();
        let song = live.and_then(|l| l.stream.title());
        info.push(match (self.radio_state(), song) {
            ("", Some(s)) => Line::from(format!("♪ {s}").fg(t.fg).bold()),
            ("", None) => Line::from(t!("♪ (the station sends no song titles)").fg(t.dim)),
            (_, _) if self.radio_resume.is_none() => {
                Line::from(t!("Pick a station and press Enter").fg(t.dim))
            }
            (state, _) => Line::from(state.fg(t.dim)),
        });
        if let Some(l) = live {
            let info_ = l.stream.info();
            let mut parts = Vec::new();
            if let Some(at) = l.on_air {
                parts.push(format!("on air {}", clock(at.elapsed().as_secs())));
            }
            if let Some(b) = info_.bitrate {
                parts.push(t!("{b} kbps", b = b));
            }
            if let Some(codec) = info_.codec {
                parts.push(codec);
            } else if !info_.mime.is_empty() {
                parts.push(info_.mime.clone());
            }
            info.push(Line::from(parts.join(" · ").fg(t.muted)));
        }
        info.push(match &recording {
            Some(r) => Line::from(vec![
                Span::from(format!("● REC {} ", clock(r.secs))).fg(radio::art::REC_RED).bold(),
                Span::from(file_name(&r.path)).fg(t.muted),
            ]),
            None if live.is_some_and(|l| l.attached) => Line::from(
                t!("r record · R record from {minutes} min back", minutes = self.record_back_minutes).fg(t.dim),
            ),
            None => Line::default(),
        });

        let info_rows = info.len() as u16;
        let art_rows = area.height.saturating_sub(info_rows + 1).min(radio::art::HEIGHT);
        let show_art = area.width >= radio::art::WIDTH && art_rows + 3 >= radio::art::HEIGHT;
        let mut lines = Vec::new();
        if show_art {
            let art = radio::art::fit(radio::art::lines(t, &scene), art_rows);
            // Pad each row to the full width so they line up when centered.
            lines.extend(art.into_iter().map(|l| {
                let pad = (radio::art::WIDTH as usize).saturating_sub(l.width());
                let mut spans = l.spans;
                spans.push(Span::raw(" ".repeat(pad)));
                Line::from(spans)
            }));
            lines.push(Line::default());
        }
        lines.extend(info);
        let height = (lines.len() as u16).min(area.height);
        let [mid] = Layout::vertical([Constraint::Length(height)])
            .flex(Flex::Center)
            .areas(area);
        frame.render_widget(Paragraph::new(lines).centered(), mid);
    }

    /// Right side of the playlist's bottom row: what the current tab holds.
    fn playlist_count(&self) -> String {
        match self.playlist_tab {
            0 => {
                let total = (self.playlist.total_ms() / 1000) as u32;
                t!("{n} trk · {time} ", n = self.playlist.len(), time = hmmss(total))
            }
            1 => t!("{n} playlists ", n = self.saved.len()),
            _ => {
                let total = (self.play_queue.total_ms() / 1000) as u32;
                t!("{n} queued · {time} ", n = self.play_queue.len(), time = hmmss(total))
            }
        }
    }

    fn draw_playlist(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = self.focus == Focus::Playlist;
        let inner = draw_panel(t, frame, area, self.body, focused, panel(t, "", focused));
        self.hits.push((area, Hit::Panel(Focus::Playlist)));
        let [tab_bar, body] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(inner);
        // revamp-ui: the view's name where the tabs were; the sidebar
        // goes between them.
        let tab_line = Line::from(Span::from(format!(" {} ", self.content_title())).fg(t.accent).bold());
        bar(frame, tab_bar, tab_line, None, Line::default());

        // Bottom row: the tab's buttons, the playlist's name, a count.
        let dirty = self.playlist_dirty();
        let has_saved = self.selected_saved().is_some();
        let chip = |label: &str, on: bool| {
            let s = Span::from(format!(" {label} "));
            if on { s.bg(t.surface).fg(t.fg) } else { s.fg(t.dim) }
        };
        let buttons: Vec<(PlButton, Span)> = match self.playlist_tab {
            0 => vec![
                (PlButton::Save, chip(t!("Save"), dirty)),
                (PlButton::SaveAs, chip(t!("Save as"), !self.playlist.is_empty())),
            ],
            1 => vec![
                (PlButton::Load, chip(t!("Load"), has_saved)),
                (PlButton::Append, chip(t!("Append"), has_saved)),
                (PlButton::Rename, chip(t!("Rename"), has_saved)),
                (PlButton::Delete, chip(t!("Delete"), has_saved)),
            ],
            _ => vec![(PlButton::ClearQueue, chip(t!("Clear"), self.play_queue.len() > self.queue_playing() as usize))],
        };
        let mut spans = vec![Span::raw(" ")];
        let mut button_hits = vec![None];
        for (b, chip) in buttons {
            spans.push(chip);
            spans.push(Span::raw(" "));
            button_hits.extend([Some(Hit::Button(b)), None]);
        }
        let left = Line::from(spans);
        let name = self.playlist_name.as_deref().unwrap_or(t!("Untitled"));
        let center = match (self.playlist_tab, dirty) {
            (1 | 2, _) => None,
            _ if self.pl_searching.is_some() => Some(Line::from(vec![
                Span::from("/").fg(t.search).bold(),
                Span::from(self.pl_query.clone()).fg(t.fg),
                Span::from("▏").fg(t.search),
            ])),
            _ if self.pl_visual.is_some() => {
                let n = self.pl_rows().len();
                Some(Line::from(t!("{n} selected", n = n).fg(t.search).bold()))
            }
            (_, true) => Some(Line::from(format!("{name}*").fg(t.accent).bold())),
            (_, false) => Some(Line::from(name.to_string().fg(t.muted))),
        };
        let right = Line::from(self.playlist_count().fg(t.dim));
        // Too narrow for one row (the panel is a fifth of a wide screen):
        // the name and the count on one row, the buttons under them.
        let needed = left.width() + center.as_ref().map_or(0, |c| c.width() + 2) + right.width() + 1;
        let two_rows = needed > body.width as usize;
        let [inner, status_bar] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(1 + two_rows as u16)]).areas(body);
        if two_rows {
            let [info, buttons] = Layout::vertical([Constraint::Length(1); 2]).areas(status_bar);
            let info_left = Line::from(
                [vec![Span::raw(" ")], center.map(|c| c.spans).unwrap_or_default()].concat(),
            );
            // The name stops short of the count.
            let gap = (right.width() as u16 + 1).min(info.width);
            frame.render_widget(info_left, Rect { width: info.width - gap, ..info });
            frame.render_widget(right.right_aligned(), info);
            line_hits(&mut self.hits, buttons, &left, button_hits);
            bar(frame, buttons, left, None, Line::default());
        } else {
            line_hits(&mut self.hits, status_bar, &left, button_hits);
            bar(frame, status_bar, left, center, right);
        }
        // Narrow: no Artist column, so the titles have room.
        let narrow = inner.width < 45;
        let artist_width = if narrow { Constraint::Length(0) } else { Constraint::Fill(1) };

        match self.playlist_tab {
            0 if self.playlist.is_empty() => centered_message(
                t,
                frame,
                inner,
                t!("Empty. Press p on a track, album or artist in the library to add it."),
            ),
            0 => {
                // Wide enough for the biggest row number.
                let num_width = self.playlist.len().to_string().len();
                let sel = self.playlist_state.selected();
                let shown = visible_rows(
                    self.playlist_state.offset_mut(),
                    sel,
                    self.playlist.len(),
                    inner.height as usize,
                );
                let picked = self.pl_visual.as_ref().map(|v| v.rows(sel.unwrap_or(0))).unwrap_or_default();
                // Search matches get the search color, like vim's hlsearch.
                let needle = library::normalize(&self.pl_query);
                let matched: Vec<bool> =
                    shown.clone().map(|i| !needle.is_empty() && self.pl_matches(i, &needle)).collect();
                let entries = &self.playlist.entries[shown.clone()];
                let rows = entries.iter().zip(shown.clone()).map(|(e, i)| {
                    let is_current = Some(i) == self.playlist.current
                        && matches!(self.play_from, PlayFrom::Playlist);
                    let marker = if is_current { self.g().play } else { " " };
                    let title = Cell::from(e.title.as_str());
                    let row = Row::new(vec![
                        Cell::from(marker),
                        Cell::from(format!("{:>num_width$}", i + 1)).fg(t.dim),
                        Cell::from(track_icon(self.g(), &e.path)).fg(t.dim),
                        if matched[i - shown.start] { title.fg(t.search).bold() } else { title },
                        Cell::from(e.artist.as_str()).fg(t.muted),
                        Cell::from(mmss(e.secs())).fg(t.dim),
                    ])
                    .style(stripe(t, i));
                    if picked.contains(&i) {
                        row.style(Style::new().bg(t.surface).fg(t.search).bold())
                    } else if is_current {
                        row.fg(t.playing).bold()
                    } else {
                        row
                    }
                });
                let table = Table::new(
                    rows,
                    [
                        Constraint::Length(1),
                        Constraint::Length(num_width as u16),
                        Constraint::Length(1),
                        Constraint::Fill(2),
                        artist_width,
                        Constraint::Length(5),
                    ],
                )
                .row_highlight_style(selection(t, focused));
                let mut state = TableState::default().with_selected(slice_state(sel, &shown));
                frame.render_stateful_widget(table, inner, &mut state);
                self.hits.push((
                    inner,
                    Hit::Rows {
                        list: RowList::Playlist,
                        first: shown.start,
                    },
                ));
            }
            1 if self.saved.is_empty() => centered_message(
                t,
                frame,
                inner,
                t!("No saved playlists yet. Ctrl+s on the playlist saves it."),
            ),
            1 => {
                let current = self.playlist_name.as_deref();
                let rows = self.saved.iter().enumerate().map(|(i, s)| {
                    // The one the playlist came from.
                    let here = Some(s.name.as_str()) == current;
                    let row = Row::new(vec![
                        Cell::from(if here { self.g().play } else { " " }),
                        Cell::from(s.name.clone()),
                        Cell::from(t!("{n} trk", n = s.tracks)).fg(t.muted),
                        Cell::from(hmmss(s.secs as u32)).fg(t.dim),
                    ])
                    .style(stripe(t, i));
                    if here { row.fg(t.playing).bold() } else { row }
                });
                let table = Table::new(
                    rows,
                    [
                        Constraint::Length(1),
                        Constraint::Fill(1),
                        Constraint::Length(9),
                        Constraint::Length(8),
                    ],
                )
                .header(Row::new(["", t!("Name"), t!("Tracks"), t!("Time")]).fg(t.dim))
                .row_highlight_style(selection(t, focused));
                frame.render_stateful_widget(table, inner, &mut self.saved_state);
                // Under the header row.
                self.hits.push((
                    Rect {
                        y: inner.y + 1,
                        height: inner.height.saturating_sub(1),
                        ..inner
                    },
                    Hit::Rows {
                        list: RowList::Saved,
                        first: self.saved_state.offset(),
                    },
                ));
            }
            _ if self.play_queue.is_empty() => centered_message(
                t,
                frame,
                inner,
                t!("Empty. Press e on a track, album or playlist to queue it."),
            ),
            _ => {
                // The first row is the track playing, while the queue plays.
                let playing = self.queue_playing();
                let n = self.play_queue.len();
                let num_width = n.to_string().len();
                let sel = self.queue_state.selected().map(|i| i.min(n - 1)).or(Some(0));
                self.queue_state.select(sel);
                let shown = visible_rows(self.queue_state.offset_mut(), sel, n, inner.height as usize);
                let rows = self.play_queue.entries[shown.clone()].iter().zip(shown.clone()).map(|(e, i)| {
                    let here = playing && i == 0;
                    let row = Row::new(vec![
                        Cell::from(if here { self.g().play } else { " " }),
                        Cell::from(format!("{:>num_width$}", i + 1)).fg(t.dim),
                        Cell::from(track_icon(self.g(), &e.path)).fg(t.dim),
                        Cell::from(e.title.as_str()),
                        Cell::from(e.artist.as_str()).fg(t.muted),
                        Cell::from(mmss(e.secs())).fg(t.dim),
                    ])
                    .style(stripe(t, i));
                    if here { row.fg(t.playing).bold() } else { row }
                });
                let table = Table::new(
                    rows,
                    [
                        Constraint::Length(1),
                        Constraint::Length(num_width as u16),
                        Constraint::Length(1),
                        Constraint::Fill(2),
                        artist_width,
                        Constraint::Length(5),
                    ],
                )
                .row_highlight_style(selection(t, focused));
                let mut state = TableState::default().with_selected(slice_state(sel, &shown));
                frame.render_stateful_widget(table, inner, &mut state);
                self.hits.push((
                    inner,
                    Hit::Rows {
                        list: RowList::Queue,
                        first: shown.start,
                    },
                ));
            }
        }
    }

    fn draw_main(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        // While typing a search, the whole library panel switches to the
        // search color with a thick border, so it's obvious where keys go.
        let (search, border) = if self.main_tab == 2 {
            // The Youtube tab's own search, typed in its pane.
            (Line::from(t!(" / search YouTube… ").fg(t.dim)), Style::new().fg(t.border))
        } else if self.searching {
            (
                Line::from(vec![
                    Span::from(t!(" SEARCH ")).bg(t.search).fg(t.on_accent).bold(),
                    Span::from(" /").fg(t.search).bold(),
                    Span::from(self.browser.query.clone()).fg(t.fg).bold(),
                    Span::from("█ ").fg(t.search),
                ]),
                Style::new().fg(t.search),
            )
        } else if !self.browser.query.is_empty() {
            (
                Line::from(vec![
                    Span::from(format!(" /{} ", self.browser.query))
                        .fg(t.search)
                        .bold(),
                    Span::from(t!("Esc clears ")).fg(t.dim),
                ]),
                Style::new().fg(t.border),
            )
        } else {
            (
                Line::from(t!(" / search… ").fg(t.dim)),
                Style::new().fg(t.border),
            )
        };
        let block = Block::bordered()
            .border_type(if self.searching {
                BorderType::Thick
            } else {
                BorderType::Rounded
            })
            .border_style(border);
        // Without borders there's no box around the tabs and the panes:
        // the tab bar sits on the screen's background, lined up with the
        // panes' text, and each pane is a panel of its own.
        let inner = if t.base.is_some() {
            area
        } else {
            let inner = block.inner(area);
            frame.render_widget(block, area);
            inner
        };
        self.hits
            .push((area, Hit::Panel(Focus::Library(self.last_lib_pane))));
        let [tab_bar, inner] =
            Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(inner);
        let tab_bar = if t.base.is_some() { tab_bar.inner(Margin::new(1, 0)) } else { tab_bar };
        // The view's name, where the tabs were.
        let tab_line = Line::from(Span::from(format!(" {} ", self.content_title())).fg(t.accent).bold());
        // The search box hugs the right edge.
        let search_width = (search.width() as u16).min(tab_bar.width);
        self.hits.push((
            Rect {
                x: tab_bar.right() - search_width,
                width: search_width,
                ..tab_bar
            },
            Hit::Search,
        ));
        bar(frame, tab_bar, tab_line, None, search);

        match self.main_tab {
            1 => return self.draw_radio(frame, inner),
            // The sidebar has My YouTube's lists: just the results.
            2 => return self.draw_yt_results(frame, inner),
            _ => {}
        }
        // Like Windows Media Player: the artists, then an artist's albums
        // (Enter); Album straight to every album.
        use library::browse::LibView;
        if self.browser.view == LibView::Browse && !self.browser.artist_open {
            return self.draw_artists(frame, inner);
        }
        // The selected track's details under the tracks, if there's room.
        let detail_h = if t.base.is_none() { 5 } else { 3 };
        let inner = if inner.height >= 18 && !self.browser.tracks.is_empty() {
            let [list, detail] =
                Layout::vertical([Constraint::Fill(1), Constraint::Length(detail_h)]).areas(inner);
            self.draw_track_detail(frame, detail);
            list
        } else {
            inner
        };
        match self.browser.view {
            LibView::Browse | LibView::Album => self.draw_album_view(frame, inner),
            _ => self.draw_tracks(frame, inner),
        }
    }

    /// Whether Tracks shows under Artist and Album, rather than in their
    /// place.
    #[allow(dead_code)] // revamp-ui: no album pane
    fn tracks_under(&self) -> bool {
        self.tier == Tier::Full
    }

    /// Wide screens show the Playlist right of the main panel, except on
    /// the Radio tab, where it only shows while it has focus.
    /// A wide screen too narrow for 20/60/20 on the Youtube tab.
    fn yt_even(&self) -> bool {
        self.screen == Screen::Wide && self.frame_width < YT_EVEN_MAX_WIDTH
    }

    fn wide_shows_playlist(&self) -> bool {
        self.main_tab != 1 || self.focus == Focus::Playlist
    }

    fn draw_artists(&mut self, frame: &mut Frame, artist_area: Rect) {
        let t = self.t();
        let b = &self.browser;
        let focused = |pane: usize| self.focus == Focus::Library(pane);
        // Artist pane
        let artist_title = match b.mode {
            ArtistMode::AlbumArtist => &Glyphs::title(self.g().t_album_artist, t!("Album Artist")),
            ArtistMode::Artist => &Glyphs::title(self.g().t_artist, t!("Artist")),
        };
        let artist_body = titled_pane(
            t,
            frame,
            artist_area,
            self.body,
            focused(0),
            panel(t, "", focused(0)),
            artist_title,
            &position(b.sel[0], b.artists.len()),
        );
        self.hits.push((artist_area, Hit::Panel(Focus::Library(0))));
        // Row 0 of both panes is "All", so the real entries start at 1.
        let sel = Some(b.sel[0]);
        let shown = visible_rows(
            self.pane_states[0].offset_mut(),
            sel,
            b.artists.len() + 1,
            artist_body.height as usize,
        );
        let items = shown.clone().map(|i| {
            let item = match i {
                0 => ListItem::new(t!("All ({n})", n = b.artists.len())),
                _ => ListItem::new(b.artists[i - 1].as_str()),
            };
            item.style(stripe(t, i))
        });
        let list = List::new(items)
            .highlight_symbol("▸ ")
            .highlight_style(selection(t, focused(0)));
        let mut state = ListState::default().with_selected(slice_state(sel, &shown));
        frame.render_stateful_widget(list, artist_body, &mut state);
        self.hits.push((
            artist_body,
            Hit::Rows {
                list: RowList::Artists,
                first: shown.start,
            },
        ));
    }

    #[allow(dead_code)] // revamp-ui: no album pane
    fn draw_albums(&mut self, frame: &mut Frame, album_area: Rect) {
        let t = self.t();
        let b = &self.browser;
        let focused = |pane: usize| self.focus == Focus::Library(pane);
        // Album pane: "Discovery  2001", plus the artist when showing All.
        let show_album_artist = b.sel[0] == 0;
        let album_body = titled_pane(
            t,
            frame,
            album_area,
            self.body,
            focused(1),
            panel(t, "", focused(1)),
            &Glyphs::title(self.g().t_album, t!("Album")),
            &position(b.sel[1], b.albums.len()),
        );
        self.hits.push((album_area, Hit::Panel(Focus::Library(1))));
        let sel = Some(b.sel[1]);
        let shown = visible_rows(
            self.pane_states[1].offset_mut(),
            sel,
            b.albums.len() + 1,
            album_body.height as usize,
        );
        let items = shown.clone().map(|i| {
            let item = if i == 0 {
                ListItem::new(t!("All ({n})", n = b.albums.len()))
            } else {
                let al = &b.albums[i - 1];
                let mut spans = vec![Span::raw(al.name.as_str())];
                if let Some(y) = al.year {
                    spans.push(format!("  {y}").fg(t.dim));
                }
                if show_album_artist {
                    spans.push(format!("  · {}", al.album_artist).fg(t.dim));
                }
                ListItem::new(Line::from(spans))
            };
            item.style(stripe(t, i))
        });
        let list = List::new(items)
            .highlight_symbol("▸ ")
            .highlight_style(selection(t, focused(1)));
        let mut state = ListState::default().with_selected(slice_state(sel, &shown));
        frame.render_stateful_widget(list, album_body, &mut state);
        self.hits.push((
            album_body,
            Hit::Rows {
                list: RowList::Albums,
                first: shown.start,
            },
        ));
    }

    fn draw_tracks(&mut self, frame: &mut Frame, track_area: Rect) {
        let t = self.t();
        let b = &self.browser;
        let focused = |pane: usize| self.focus == Focus::Library(pane);
        // Track pane
        let total_ms: u64 = b
            .tracks
            .iter()
            .map(|&i| self.lib.items[i].track.duration_ms as u64)
            .sum();
        let track_body = titled_pane(
            t,
            frame,
            track_area,
            self.body,
            focused(2),
            panel(t, "", focused(2)),
            &Glyphs::title(self.g().t_tracks, t!("Tracks")),
            // Tracks has no "All" row, so row 0 is track 1.
            &position((b.sel[2] + 1).min(b.tracks.len()), b.tracks.len()),
        );
        self.hits.push((track_area, Hit::Panel(Focus::Library(2))));
        // Track count and total time on the last row inside the box; in
        // VISUAL, how many are selected on the left.
        let picked = self.visual.as_ref().map(|v| v.rows(b.sel[2])).unwrap_or_default();
        let [track_body, footer] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(track_body);
        bar(
            frame,
            footer,
            match &self.visual {
                Some(_) => Line::from(t!(" {n} selected", n = picked.len()).fg(t.search).bold()),
                None => Line::default(),
            },
            None,
            Line::from(
                t!("{n} tracks · {time} ", n = b.tracks.len(), time = hmmss((total_ms / 1000) as u32)).fg(t.dim),
            ),
        );
        if b.tracks.is_empty() {
            let msg = if self.scan_rx.is_some() && self.lib.len() == 0 {
                t!("Scanning your music for the first time…")
            } else if !b.query.is_empty() {
                t!("No matches")
            } else {
                t!("No tracks found")
            };
            centered_message(t, frame, track_body, msg);
            return;
        }
        let view = columns::view(track_body.width, &mut self.track_col);
        let last = view.cols.len() - 1;
        let header = view.cols.iter().enumerate().map(|(n, c)| {
            // Arrows on the edges of the scrolling part hint at hidden
            // columns; ▲ ▼ by the column the tracks are sorted by.
            let name = match c.sort() == b.track_sort {
                true => format!("{}{}", c.header(), if b.track_desc { "▼" } else { "▲" }),
                false => c.header().to_string(),
            };
            if n == columns::PINNED_LEFT.len() && view.more_left {
                format!("◂ {name}")
            } else if n == last - columns::PINNED_RIGHT.len() && view.more_right {
                format!("{name} ▸")
            } else {
                name.to_string()
            }
        });
        let loaded = self.loaded.as_ref();
        let sel = Some(b.sel[2]);
        // Body height minus the column header row.
        let shown = visible_rows(
            self.track_state.offset_mut(),
            sel,
            b.tracks.len(),
            track_body.height.saturating_sub(1) as usize,
        );
        let rows = b.tracks[shown.clone()]
            .iter()
            .zip(shown.clone())
            .map(|(&i, n)| {
                let it = &self.lib.items[i];
                // Selected in VISUAL: a highlight, and the title in the
                // VISUAL color (cells with a color of their own keep it).
                let style = if picked.contains(&n) {
                    Style::new().bg(t.surface).fg(t.search).bold()
                } else {
                    stripe(t, n)
                };
                let row = Row::new(view.cols.iter().map(|c| c.cell(it, t))).style(style);
                // Mark the loaded track. Cells with their own color (artist,
                // album...) keep it, so mostly the title changes.
                if Some(&it.track.path) == loaded {
                    row.fg(t.playing).bold()
                } else {
                    row
                }
            });
        let table = Table::new(rows, view.cols.iter().map(|c| c.constraint()))
            .header(Row::new(header).fg(t.dim).bold())
            .row_highlight_style(selection(t, focused(2)));
        let mut state = TableState::default().with_selected(slice_state(sel, &shown));
        frame.render_stateful_widget(table, track_body, &mut state);
        // Under the column header.
        self.hits.push((
            Rect {
                y: track_body.y + 1,
                height: track_body.height.saturating_sub(1),
                ..track_body
            },
            Hit::Rows {
                list: RowList::Tracks,
                first: shown.start,
            },
        ));
    }

    fn draw_status(&self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        // Keys waiting for the rest of a sequence (Space, g, d d): what can
        // follow, from the keymap, so changed keys show up here too.
        let pending_badge = self.pending.as_ref().map_or("", |p| self.keys.badge(p));
        let pending_keys: Vec<(String, String)> = match &self.pending {
            Some(p) => {
                let next = self.keys.next_keys(p, &self.key_contexts());
                // The ten seeks in one entry: "0–9 go to 0–90%".
                let seek = |a: &keymap::Action| keymap::SEEKS.contains(a);
                let seeks: Vec<keymap::Key> = next
                    .iter()
                    .filter(|(_, n)| matches!(n, keymap::Next::Action(a) if seek(a)))
                    .map(|(k, _)| *k)
                    .collect();
                let mut v: Vec<(String, String)> = next
                    .into_iter()
                    .filter(|(_, n)| !matches!(n, keymap::Next::Action(a) if seek(a)))
                    .map(|(k, next)| {
                        let what = match next {
                            keymap::Next::Action(a) => i18n::tr(a.def().desc),
                            keymap::Next::Group(g) => i18n::tr(g),
                        };
                        (k.label(true), what.to_string())
                    })
                    .collect();
                if let (Some(first), Some(last)) = (seeks.first(), seeks.last()) {
                    v.push((format!("{}–{}", first.label(true), last.label(true)), t!("go to 0–90%").into()));
                }
                v.push(("Esc".into(), t!("cancel").into()));
                v
            }
            None => Vec::new(),
        };
        let settings_keys: &[(&str, &str)] = match &self.settings_dialog {
            Some(d) if d.adding.is_some() && d.page() != settings_dialog::LIBRARY => {
                &[("Tab", n!("complete")), ("⏎", n!("save")), ("^u", n!("clear")), ("Esc", n!("cancel"))]
            }
            Some(d) if d.adding.is_some() => &[("Tab", n!("complete")), ("⏎", n!("add")), ("^u", n!("clear")), ("Esc", n!("cancel"))],
            Some(d) if d.confirm_remove.is_some() => &[("y", n!("remove")), ("n", n!("keep"))],
            Some(d) if d.confirm_clear => &[("y", n!("delete all")), ("n", n!("keep"))],
            Some(d) if d.picker.is_some() && d.quick => &[("jk", n!("move")), ("⏎", n!("choose")), ("Esc", n!("close"))],
            Some(d) if d.picker.is_some() => &[("jk", n!("move")), ("⏎", n!("choose")), ("Esc", n!("back"))],
            Some(d) if d.page() == settings_dialog::YOUTUBE && d.yt_row == settings_dialog::PROFILE => &[
                ("jk", n!("move")),
                ("⏎", n!("choose")),
                ("d", n!("no profile")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == settings_dialog::YOUTUBE && d.yt_row == settings_dialog::CLEAN => &[
                ("jk", n!("move")),
                ("-+", n!("days")),
                ("D", n!("delete all")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == settings_dialog::YOUTUBE => &[
                ("jk", n!("move")),
                ("hl", n!("scroll name")),
                ("s", n!("sort by")),
                ("S", n!("reverse")),
                ("d", n!("delete")),
                ("D", n!("delete all")),
                ("u", n!("refresh")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == settings_dialog::RADIO => &[
                ("jk", n!("move")),
                ("⏎", n!("edit")),
                ("d", n!("default folder")),
                ("-+", n!("minutes")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == settings_dialog::PLAYBACK && d.playback_row == settings_dialog::LARRY_ANIMATION => &[
                ("jk", n!("move")),
                ("⏎", n!("on / off")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == settings_dialog::PLAYBACK => &[
                ("jk", n!("move")),
                ("-+", n!("0.1 s")),
                ("d", n!("off")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == settings_dialog::LANGUAGE => {
                &[("jk", n!("move")), ("⏎", n!("apply")), ("Tab", n!("next tab")), ("Esc", n!("close"))]
            }
            Some(d) if d.page() == settings_dialog::THEME && d.theme_edit.as_ref().is_some_and(|e| e.row == theme_edit::FILE) => &[
                ("hl", n!("move")),
                ("v", n!("select")),
                ("y", n!("copy")),
                ("↑↓", n!("fields")),
                ("⏎", n!("save")),
                ("Esc", n!("cancel")),
            ],
            Some(d) if d.page() == settings_dialog::THEME && d.theme_edit.is_some() => {
                &[("↑↓ Tab", n!("fields")), ("⏎", n!("save")), ("Esc", n!("cancel"))]
            }
            Some(d) if d.page() == settings_dialog::THEME => &[
                ("jk", n!("move")),
                ("⏎", n!("apply")),
                ("n", n!("new")),
                ("c", n!("copy")),
                ("e", n!("edit")),
                ("d", n!("delete")),
                ("i", n!("icons")),
                ("Esc", n!("close")),
            ],
            _ => &[("jk", n!("move")), ("a", n!("add")), ("d", n!("remove")), ("Tab", n!("next tab")), ("Esc", n!("close"))],
        };
        let (mode, mode_color, keys): (&str, _, &[(&str, &str)]) = if self.settings_dialog.is_some() {
            (n!(" SETTINGS "), t.search, settings_keys)
        } else if self.tag_edit.is_some() {
            (
                t!(" TAGS "),
                t.search,
                &[
                    ("Tab", n!("next field")),
                    ("⏎", n!("next · save")),
                    ("␣", n!("toggle")),
                    ("^s", n!("save")),
                    ("^u", n!("clear")),
                    ("^r", n!("undo field")),
                    ("Esc", n!("close")),
                ],
            )
        } else if let Some(d) = &self.name_dialog {
            if d.replace.is_some() {
                (n!(" PLAYLIST "), t.search, &[("y", n!("replace")), ("n", n!("back"))])
            } else {
                (n!(" PLAYLIST "), t.search, &[("⏎", n!("ok")), ("^u", n!("clear")), ("Esc", n!("cancel"))])
            }
        } else if self.confirm.is_some() {
            (n!(" PLAYLIST "), t.search, &[("y", n!("yes")), ("n", n!("no"))])
        } else if self.station_edit.is_some() {
            (
                t!(" STATION "),
                t.search,
                &[
                    ("Tab", n!("name / URL")),
                    ("⏎", n!("next · save")),
                    ("^u", n!("clear field")),
                    ("Esc", n!("cancel")),
                ],
            )
        } else if self.confirm_delete.is_some() {
            (n!(" DELETE "), t.search, &[("y", n!("delete")), ("n", n!("keep"))])
        } else if self.pending.is_some() {
            (pending_badge, t.search, &[])
        } else if self.pl_searching.is_some() {
            (
                t!(" FIND "),
                t.search,
                &[(n!("type"), n!("jump to a match")), ("⏎", n!("keep · n N next / previous")), ("Esc", n!("go back"))],
            )
        } else if self.pl_visual.is_some() {
            (
                t!(" VISUAL "),
                t.search,
                &[
                    ("jk", n!("move")),
                    ("␣", n!("pick")),
                    ("v", n!("range")),
                    ("V", n!("all")),
                    ("d", n!("cut")),
                    ("JK", n!("move tracks")),
                    ("e", n!("queue")),
                    ("i", n!("tags")),
                    ("Esc", n!("cancel")),
                ],
            )
        } else if self.visual.is_some() {
            (
                t!(" VISUAL "),
                t.search,
                &[
                    ("jk", n!("move")),
                    ("␣", n!("pick")),
                    ("v", n!("range")),
                    ("V", n!("all")),
                    ("i", n!("edit tags")),
                    ("p", n!("add to playlist")),
                    ("e", n!("queue")),
                    ("Esc", n!("cancel")),
                ],
            )
        } else if self.yt_filtering.is_some() {
            (
                t!(" FILTER "),
                t.search,
                &[(n!("type"), n!("words to match")), ("⏎", n!("keep filter")), ("Esc", n!("clear"))],
            )
        } else if self.searching {
            (
                t!(" SEARCH "),
                t.search,
                &[
                    (n!("type"), n!("filter library")),
                    ("a:", n!("artist")),
                    ("aa:", n!("album artist")),
                    ("al:", n!("album")),
                    ("t:", n!("title")),
                    ("\"…\"", n!("phrase")),
                    ("⏎", n!("keep filter")),
                    ("Esc", n!("clear")),
                ],
            )
        } else {
            // The rest is in the cheatsheet, and on the bar while a key
            // like `g` or Space waits for the next one.
            (t!(" NORMAL "), t.accent, &[("@help", n!("help"))])
        };
        let mut spans = vec![
            Span::from(i18n::tr(mode)).bg(mode_color).fg(t.on_accent).bold(),
            Span::raw(" "),
        ];
        let keys: Vec<(String, String)> = if self.pending.is_some() {
            pending_keys
        } else {
            keys.iter()
                .map(|(k, d)| {
                    let k = if k.contains('@') { self.keys.expand(k, true) } else { i18n::tr(k).to_string() };
                    (k, i18n::tr(d).to_string())
                })
                .collect()
        };
        for (k, d) in keys {
            spans.push(Span::from(k).fg(mode_color).bold());
            spans.push(Span::from(format!(" {d}  ")).fg(t.dim));
        }

        let right = match self.scan_progress {
            Some((_, 0)) => t!("Scanning folders…").to_string(),
            Some((done, total)) => t!("Reading tags {done}/{total}…", done = done, total = total),
            None => self.status.clone(),
        };
        // In the mode's color, like the keys on the left.
        let right = Line::from(format!("{right} ").fg(mode_color));
        let [left_area, right_area] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(right.width() as u16),
        ])
        .areas(area);
        frame.render_widget(Line::from(spans), left_area);
        frame.render_widget(right, right_area);
    }

    /// Real spectrum: `n` bars from 0 to 1. Leaves the newest samples in
    /// `samples` (none when nothing plays), for the scope and meter.
    fn spectrum_bars(&mut self, n: usize) -> Vec<f32> {
        // Paused or stopped: no samples, so the analyzer lets the bars fall.
        let rate = match &self.audio {
            Some(a) if self.playing => a.recent_samples(&mut self.samples),
            _ => {
                self.samples.clear();
                0
            }
        };
        let bars = self.analyzer.update(&self.samples, rate, n);
        // Still falling after a pause.
        self.animating |= bars.iter().any(|&v| v > 0.0);
        bars.to_vec()
    }

    /// `␣ v` or a click on the visualizer: its next look.
    fn next_visualizer(&mut self) {
        self.vis.mode = self.vis.mode.next();
        self.status = t!("Visualizer: {look} (␣ v for the next)", look = self.vis.mode.label());
    }
}

// ───────────────────────────── helpers ─────────────────────────────

/// Move a table's selection by `delta`, clamped to `0..len`.
fn move_table(state: &mut TableState, len: usize, delta: isize) {
    if len == 0 {
        return;
    }
    let cur = state.selected().unwrap_or(0) as isize;
    state.select(Some((cur + delta).clamp(0, len as isize - 1) as usize));
}

/// Darken everything drawn so far, so an open dialog stands out (like the
/// dark overlay behind a modal on a web page). Colors the theme gives as
/// RGB are mixed toward black, with text also faded into its background;
/// the Terminal theme's named colors can't be mixed, so they get the
/// terminal's DIM attribute instead.
fn dim_backdrop(t: &Theme, frame: &mut Frame) {
    // How much darker, and how far text fades into its background, in %.
    const DARKEN: u16 = 45;
    const FADE: u16 = 40;
    let mix = |a: (u8, u8, u8), b: (u8, u8, u8), pct: u16| {
        let m = |x: u8, y: u8| ((x as u16 * (100 - pct) + y as u16 * pct) / 100) as u8;
        (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
    };
    let rgb = |c: Color| match c {
        Color::Rgb(r, g, b) => Some((r, g, b)),
        _ => None,
    };
    let black = (0, 0, 0);
    let area = frame.area();
    let buf = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buf[(x, y)];
            // Reset means "the theme's default", which `draw` painted.
            let fg = if cell.fg == Color::Reset { t.fg } else { cell.fg };
            let bg = if cell.bg == Color::Reset { t.bg } else { cell.bg };
            match (rgb(fg), rgb(bg)) {
                (Some(f), Some(b)) => {
                    let (r, g, bl) = mix(mix(f, b, FADE), black, DARKEN);
                    cell.fg = Color::Rgb(r, g, bl);
                    let (r, g, bl) = mix(b, black, DARKEN);
                    cell.bg = Color::Rgb(r, g, bl);
                }
                (None, Some(b)) => {
                    let (r, g, bl) = mix(b, black, DARKEN);
                    cell.bg = Color::Rgb(r, g, bl);
                    cell.modifier.insert(Modifier::DIM);
                }
                _ => {
                    cell.modifier.insert(Modifier::DIM);
                }
            }
        }
    }
}

/// A small box in the middle of the screen asking to confirm quitting.
fn draw_confirm_quit(t: &Theme, frame: &mut Frame, area: Rect) {
    let [row] = Layout::vertical([Constraint::Length(5)])
        .flex(Flex::Center)
        .areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(34)])
        .flex(Flex::Center)
        .areas(row);
    // Wipe what's underneath first, or the panels would show through.
    frame.render_widget(Clear, dialog);
    let block = dialog_box(t, t!(" Quit "));
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(t!("Music is playing. Quit anyway?")),
            Line::from(""),
            Line::from(vec![
                Span::from("y").fg(t.accent).bold(),
                Span::from(t!(" quit    ")).fg(t.dim),
                Span::from("n").fg(t.accent).bold(),
                Span::from(t!(" keep listening")).fg(t.dim),
            ]),
        ])
        .centered()
        .block(block),
        dialog,
    );
}

/// The F1 cheatsheet, centered over everything. Two columns when there's
/// room (Normal on the left, the rest on the right), else one that scrolls.
/// Only rows matching the `/` filter show. The scroll position is clamped
/// here to what there is to scroll.
///
/// Its size and place come from the *whole* cheatsheet, not the filtered
/// rows, so the box stays put while you type a filter. Matches fill it
/// from the top left.
fn draw_help(t: &Theme, frame: &mut Frame, area: Rect, h: &mut Help, keymap: &keymap::Keymap) {
    let section = |(name, keys): &(&str, Vec<(String, &'static str)>)| {
        let mut lines = vec![Line::from(format!(" {name}").fg(t.accent).bold())];
        lines.extend(keys.iter().map(|(k, d)| {
            Line::from(vec![
                Span::from(format!("  {k:<HELP_KEY_WIDTH$}")).fg(t.search).bold(),
                Span::from(*d).fg(t.fg),
            ])
        }));
        lines.push(Line::default());
        lines
    };
    let col_width = HELP
        .iter()
        .flat_map(|(_, keys)| keys.iter())
        .map(|(_, d)| 2 + HELP_KEY_WIDTH + Span::from(i18n::tr(d)).width())
        .max()
        .unwrap_or(0) as u16
        + 2;
    // Lines a section takes: its title, its rows, a blank line.
    let lines_of = |rows: usize| rows + 2;
    let two_columns = area.width >= col_width * 2 + 4;
    let n_columns: u16 = if two_columns { 2 } else { 1 };
    // The unfiltered layout decides the size: Normal on the left, the
    // rest on the right (or everything in one column).
    let full_height = if two_columns {
        let left = lines_of(HELP[0].1.len());
        let right: usize = HELP[1..].iter().map(|(_, k)| lines_of(k.len())).sum();
        left.max(right)
    } else {
        HELP.iter().map(|(_, k)| lines_of(k.len())).sum()
    };
    // Borders take 2 rows; keep a row free above and below if possible.
    let height = (full_height as u16 + 2).min(area.height.saturating_sub(2).max(3));
    let width = (col_width * n_columns + 2).min(area.width);
    let visible = height.saturating_sub(2) as usize;

    let shown = filter_help(keymap, &h.filter);
    let mut columns: Vec<Vec<Line>> = vec![Vec::new(); n_columns as usize];
    if h.filter.is_empty() && two_columns {
        columns[0] = section(&shown[0]);
        columns[1] = shown[1..].iter().flat_map(section).collect();
    } else {
        // Filtered: one section after another, down the left column first,
        // moving to the next column when the next section won't fit.
        let mut col = 0;
        for sec in &shown {
            let lines = section(sec);
            if col + 1 < columns.len() && !columns[col].is_empty() && columns[col].len() + lines.len() > visible {
                col += 1;
            }
            columns[col].extend(lines);
        }
    }
    if shown.is_empty() {
        columns[0] = vec![Line::from(t!("  No keys match").fg(t.dim))];
    }
    let tallest = columns.iter().map(Vec::len).max().unwrap_or(0);
    let [row] = Layout::vertical([Constraint::Length(height)])
        .flex(Flex::Center)
        .areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(row);
    frame.render_widget(Clear, dialog);
    h.top = h.top.min(tallest.saturating_sub(visible));
    let hint = if h.typing && h.filter.is_empty() {
        t!(" type to filter · ↑↓ scroll · Esc close ")
    } else if h.typing {
        t!(" Enter keep · Esc clear ")
    } else if tallest > visible {
        t!(" / filter · j/k scroll · Esc close ")
    } else {
        t!(" / filter · Esc close ")
    };
    let title = if h.typing || !h.filter.is_empty() {
        let cursor = if h.typing { "▏" } else { "" };
        Line::from(vec![
            Span::from(t!(" Keys  ")),
            Span::from(format!("/{}{cursor} ", h.filter)).fg(t.search),
        ])
    } else {
        Line::from(t!(" Keys "))
    };
    let block = dialog_box(t, title)
        .title_bottom(Line::from(format!(" TUInamp Jukebox {} ", env!("CARGO_PKG_VERSION")).fg(t.dim)).left_aligned())
        .title_bottom(Line::from(hint.fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let areas = Layout::horizontal(vec![Constraint::Length(col_width); columns.len()]).split(inner);
    for (lines, &col) in columns.into_iter().zip(areas.iter()) {
        frame.render_widget(Paragraph::new(lines).scroll((h.top as u16, 0)), col);
    }
}

/// Where the Player's centered title is, in its row, for taps.
fn title_hit(row: Rect) -> Rect {
    let width = (Span::raw(t!("TUInamp Jukebox")).width() as u16).min(row.width);
    Rect { x: row.x + (row.width - width) / 2, width, ..row }
}

fn panel<'a>(t: &Theme, title: &'a str, focused: bool) -> Block<'a> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if focused { t.accent } else { t.border }))
        .title(title)
}

/// Draws a panel and returns the area for its content.
///
/// Most themes draw it without a border: a block of `bg` (`panel_focus`
/// with focus) over the darker `base`. If another panel follows to the
/// right or below, inside `bounds`, its last column or row stays free so
/// `base` shows between the two. The content keeps a column of margin on
/// each side, where the border used to be.
///
/// The Terminal theme can't mix colors, so it keeps the borders: `block`
/// is drawn as it is (a `panel`, maybe recolored or thick for a search).
fn draw_panel(t: &Theme, frame: &mut Frame, area: Rect, bounds: Rect, focused: bool, block: Block) -> Rect {
    let Some(_) = t.base else {
        let inner = block.inner(area);
        frame.render_widget(block, area);
        return inner;
    };
    let mut r = area;
    if r.right() < bounds.right() && r.width > 1 {
        r.width -= 1;
    }
    if r.bottom() < bounds.bottom() && r.height > 1 {
        r.height -= 1;
    }
    frame
        .buffer_mut()
        .set_style(r, Style::new().bg(if focused { t.panel_focus } else { t.bg }));
    r.inner(Margin::new(1, 0))
}

/// A dialog's box: rounded borders, or, without them, blank borders on the
/// `overlay` color, so the title and hints keep their rows and every
/// dialog its layout.
fn dialog_box<'a>(t: &Theme, title: impl Into<Line<'a>>) -> Block<'a> {
    let block = Block::bordered().title(title);
    match t.base {
        None => block
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(t.accent))
            .style(Style::new().bg(t.bg).fg(t.fg)),
        Some(_) => block
            .border_set(ratatui::symbols::border::EMPTY)
            .title_style(Style::new().fg(t.accent).bold())
            .style(Style::new().bg(t.overlay).fg(t.fg)),
    }
}

/// "X/Y" for a pane title: selected entry X of Y. In the artist and album
/// panes row 0 is "All", so the real entries are 1..=Y and All shows as 0.
fn position(x: usize, y: usize) -> String {
    format!("{x}/{y}")
}

/// Draws a panel (see `draw_panel`) with `title` in bold on its first
/// row (and `right` dimmed on the same row's right edge) and a blank row
/// under it, and returns the area left for the pane's content. Without
/// borders the title is what shows focus, so it fades without it.
#[allow(clippy::too_many_arguments)]
fn titled_pane(
    t: &Theme,
    frame: &mut Frame,
    area: Rect,
    bounds: Rect,
    focused: bool,
    block: Block,
    title: &str,
    right: &str,
) -> Rect {
    let inner = draw_panel(t, frame, area, bounds, focused, block);
    let title_color = if focused || t.base.is_none() { t.title } else { t.muted };
    let [head, _, body] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    // Style the spans, not the lines: a Line's own style covers its whole
    // row, so the second one would recolor the first.
    frame.render_widget(Line::from(format!(" {title}").fg(title_color).bold()), head);
    frame.render_widget(Line::from(format!("{right} ").fg(t.dim)).right_aligned(), head);
    body
}

/// Which rows of a `len`-row list fit in `height`, scrolled so `selected`
/// stays in view. `offset` (the first visible row) is kept between frames,
/// so the list only scrolls when the selection reaches an edge.
///
/// ratatui's `Table` and `List` would do this scrolling themselves, but
/// they need every row built first: with 7,000+ tracks that's tens of MB of
/// `Row`s and `Cell`s thrown away 20 times a second. So we build just the
/// visible slice and render it with a throwaway state (see `slice_state`).
fn visible_rows(
    offset: &mut usize,
    selected: Option<usize>,
    len: usize,
    height: usize,
) -> std::ops::Range<usize> {
    let height = height.max(1);
    if let Some(sel) = selected {
        if sel < *offset {
            *offset = sel;
        } else if sel >= *offset + height {
            *offset = sel + 1 - height;
        }
    }
    // After the list shrinks (a search, a rescan), don't leave the bottom empty.
    *offset = (*offset).min(len.saturating_sub(height));
    *offset..(*offset + height).min(len)
}

/// The selection as an index into the visible slice `rows`.
fn slice_state(selected: Option<usize>, rows: &std::ops::Range<usize>) -> Option<usize> {
    selected.map(|s| s - rows.start)
}

/// Zebra striping: odd rows get the theme's `stripe` background.
/// The selection style is drawn on top, so it still wins.
fn stripe(t: &Theme, i: usize) -> Style {
    if i % 2 == 1 {
        Style::new().bg(t.stripe)
    } else {
        Style::new()
    }
}

/// Selected row style: solid accent when the panel has focus, a subtle
/// background otherwise (so you still see where each panel's cursor is).
fn selection(t: &Theme, focused: bool) -> Style {
    if focused {
        Style::new()
            .bg(t.accent)
            .fg(t.on_accent)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().bg(t.surface).fg(t.accent)
    }
}

/// Tabs rendered inside a border title: " Playlist │ Manage │ Queue "
/// Tabs drawn like nvim buffers: the selected one is a filled accent chip,
/// the rest plain muted text on the bar.
fn tabs(t: &Theme, names: &[&str], selected: usize, focused: bool) -> Line<'static> {
    // Without borders the selected tab is what shows focus (as a pane's
    // title does), so it loses the accent without it.
    let lit = focused || t.base.is_none();
    let spans = names.iter().enumerate().map(|(i, name)| {
        let s = Span::from(format!(" {name} "));
        if i == selected && lit {
            s.bg(t.accent).fg(t.on_accent).bold()
        } else if i == selected {
            s.bg(t.surface).fg(t.fg).bold()
        } else {
            s.fg(t.muted)
        }
    });
    Line::from(spans.collect::<Vec<_>>())
}

/// Record a hit area for each span of `line` (drawn left-aligned in
/// `area`) that has one in `hits`, matched up in order.
fn line_hits(
    out: &mut Vec<(Rect, Hit)>,
    area: Rect,
    line: &Line,
    hits: impl IntoIterator<Item = Option<Hit>>,
) {
    let mut x = area.x;
    for (span, hit) in line.spans.iter().zip(hits) {
        let width = (span.width() as u16).min(area.right().saturating_sub(x));
        if let Some(hit) = hit {
            out.push((Rect { x, width, ..area }, hit));
        }
        x += width;
    }
}

/// A one-row bar like nvim's tabline or statusline, on the normal
/// background: `left` and `right` hug the edges, `center` sits in the middle.
fn bar(frame: &mut Frame, area: Rect, left: Line, center: Option<Line>, right: Line) {
    frame.render_widget(left, area);
    if let Some(center) = center {
        frame.render_widget(center.centered(), area);
    }
    frame.render_widget(right.right_aligned(), area);
}

/// A borderless "button": glyph with a background highlight.
/// The seek bar as three runs of block characters, `width` cells in total:
///
/// - `█` played: from the start up to `position`
/// - `▒` buffered: downloaded but not played yet (up to `buffered`)
/// - `░` not buffered yet: only shows up for streams
///
/// All three are in seconds; `len` is the whole track. With no length
/// (nothing loaded) the whole bar is empty.
/// The waveform's two rows (top, bottom), one span per cell, drawn in
/// braille like btop's graphs. A braille character is a 2×4 grid of dots,
/// so each cell holds two bars (`cols` has two entries per cell) and the
/// two rows stack to bars 8 dots tall, growing up. Both channels in one:
/// each bar takes the louder side. `played` counts cells.
fn wave_rows(t: &Theme, cols: &[(u8, u8)], played: usize, rows: usize) -> Vec<Vec<Span<'static>>> {
    let cells = cols.len().div_ceil(2);
    let mut out = vec![Vec::with_capacity(cells); rows];
    // 0..=255 to 0..=4 dots a row, at least one so quiet parts still show.
    let dots = rows * 4;
    let height = |c: Option<&(u8, u8)>| c.map_or(0, |&(l, r)| ((l.max(r) as usize * dots + 127) / 255).max(1));
    for (i, pair) in cols.chunks(2).enumerate() {
        let (left, right) = (height(pair.first()), height(pair.get(1)));
        let style = Style::new().fg(if i < played { t.seek } else { t.muted });
        // The bottom row shows a bar's first 4 dots, the one above the
        // next 4, and so on.
        for (k, row) in out.iter_mut().rev().enumerate() {
            let part = |h: usize| h.saturating_sub(k * 4).min(4);
            row.push(Span::styled(braille(part(left), part(right)), style));
        }
    }
    out
}

/// One braille character with two bars, `left` and `right` dots tall
/// (0..=4), growing up from the bottom of the cell.
///
/// Braille lives at U+2800, and each of the 8 dots is one bit of the code
/// point. The bits don't go in reading order (dots 7 and 8, the bottom
/// row, were added last), hence the tables: from the bottom row up.
fn braille(left: usize, right: usize) -> String {
    const LEFT: [u32; 4] = [0x40, 0x04, 0x02, 0x01];
    const RIGHT: [u32; 4] = [0x80, 0x20, 0x10, 0x08];
    let bits: u32 = LEFT[..left].iter().chain(&RIGHT[..right]).sum();
    // Blank braille (U+2800) can draw as a visible square in some fonts,
    // so empty cells are plain spaces.
    if bits == 0 {
        return " ".into();
    }
    char::from_u32(0x2800 + bits).unwrap_or(' ').to_string()
}

fn seek_bar(t: &Theme, width: usize, position: f64, buffered: f64, len: f64) -> [Span<'static>; 3] {
    // Seconds → number of cells, never past the end of the bar.
    let cells = |secs: f64| {
        if len > 0.0 {
            ((secs / len).clamp(0.0, 1.0) * width as f64).round() as usize
        } else {
            0
        }
    };
    let played = cells(position);
    // Playing past what's buffered can't really happen, but `max` keeps the
    // three runs from overlapping if the numbers ever disagree.
    let loaded = cells(buffered).max(played);
    [
        Span::from("█".repeat(played)).fg(t.seek),
        Span::from("▒".repeat(loaded - played)).fg(t.muted),
        Span::from("░".repeat(width - loaded)).fg(t.dim),
    ]
}

fn button(t: &Theme, icon: &str, primary: bool) -> Span<'static> {
    let s = Span::from(format!("  {icon}  "));
    if primary {
        s.bg(t.accent).fg(t.on_accent)
    } else {
        s.bg(t.surface).fg(t.fg)
    }
}

fn toggle(t: &Theme, label: String, on: bool) -> Span<'static> {
    let s = Span::from(format!(" {label} "));
    if on {
        s.fg(t.accent).bold()
    } else {
        s.fg(t.dim)
    }
}

/// Where a track comes from, for the Playlist and Queue: a note for a
/// file of your own, the YouTube logo for a YouTube song.
fn track_icon(g: &Glyphs, path: &std::path::Path) -> &'static str {
    if youtube::is_youtube(path) { g.youtube } else { g.music }
}

/// About how many rows `lines` take wrapped to `width` (word wrapping
/// can take a row more than this now and then).
#[allow(dead_code)]
fn wrapped_height(lines: &[Line], width: u16) -> u16 {
    let width = width.max(1) as usize;
    lines.iter().map(|l| l.width().div_ceil(width).max(1) as u16).sum()
}

fn centered_message(t: &Theme, frame: &mut Frame, area: Rect, msg: &str) {
    // Wrapped when the pane is narrow; a row to spare for word breaks.
    let width = area.width.max(1) as usize;
    let len = Span::raw(msg).width();
    let rows = if len <= width { 1 } else { len.div_ceil(width) + 1 };
    let [_, mid, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(rows as u16),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(msg.fg(t.dim)).centered().wrap(Wrap { trim: true }), mid);
}

/// Where the album art goes when there's none: Larry with `eyes`, in a
/// frame the size of the art, or without it where it doesn't fit. Too
/// small for Larry: a dotted box with `icon`.
fn draw_placeholder(t: &Theme, frame: &mut Frame, area: Rect, icon: &str, eyes: &str) {
    let (w, h) = (larry::WIDTH, larry::HEIGHT);
    if area.width >= w && area.height >= h {
        let inside = if area.width >= w + 2 && area.height >= h + 2 {
            let block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(t.dim));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            inner
        } else {
            area
        };
        let [row] = Layout::vertical([Constraint::Length(h)]).flex(Flex::Center).areas(inside);
        let [logo] = Layout::horizontal([Constraint::Length(w)]).flex(Flex::Center).areas(row);
        let lines: Vec<Line> = larry::rows(eyes).into_iter().map(|l| Line::from(l.fg(t.muted))).collect();
        frame.render_widget(Paragraph::new(lines), logo);
        return;
    }
    let rows: Vec<Line> = (0..area.height)
        .map(|r| {
            if r == area.height / 2 {
                let side = "░".repeat((area.width as usize).saturating_sub(2) / 2);
                Line::from(format!("{side}{icon} {side}").fg(t.dim))
            } else {
                Line::from("░".repeat(area.width as usize).fg(t.dim))
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(rows), area);
}

/// How far to side-scroll text that's `overflow` columns too wide, `since`
/// it came up: rest at the start, slide to the end, rest, slide back.
fn marquee_offset(overflow: usize, since: Duration) -> u16 {
    const STEP_MS: u128 = 250;
    const REST: usize = 8; // steps, i.e. 2 s
    if overflow == 0 {
        return 0;
    }
    let cycle = 2 * (overflow + REST);
    let t = (since.as_millis() / STEP_MS) as usize % cycle;
    let offset = if t < REST {
        0
    } else if t < REST + overflow {
        t - REST
    } else if t < 2 * REST + overflow {
        overflow
    } else {
        cycle - t
    };
    offset as u16
}

fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// "1:23", "01:23.5", "1:02:03" or plain seconds ("83") → seconds.
fn parse_time(text: &str) -> Option<f64> {
    let mut secs = 0.0;
    for part in text.trim().split(':') {
        let n: f64 = part.trim().parse().ok().filter(|n: &f64| *n >= 0.0)?;
        secs = secs * 60.0 + n;
    }
    Some(secs)
}

fn hmmss(s: u32) -> String {
    format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

/// "4:05", or "1:04:05" past an hour.
fn clock(s: u64) -> String {
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// A file's modification time (seconds) and size, to tell when a cached
/// waveform is out of date.
fn fingerprint(p: &std::path::Path) -> Option<(i64, i64)> {
    let m = std::fs::metadata(p).ok()?;
    let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((mtime, m.len() as i64))
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// A text field on one row: `label`, then the text on a `surface`
/// background `width` cells wide, with a block cursor when `focused`.
/// Long text scrolls sideways to keep the cursor in view.
fn field_line(
    t: &Theme,
    label: &str,
    label_width: usize,
    f: &Field,
    focused: bool,
    width: usize,
) -> Line<'static> {
    let start = f.cursor.saturating_sub(width.saturating_sub(1));
    let shown: Vec<char> = f.text.chars().skip(start).take(width).collect();
    let at = f.cursor - start;
    let base = Style::new().bg(t.surface).fg(t.fg);
    let label_color = if focused { t.accent } else { t.muted };
    let mut spans = vec![Span::from(format!("  {label:<label_width$}")).fg(label_color).bold()];
    let text = |cs: &[char]| cs.iter().collect::<String>();
    if focused {
        spans.push(Span::styled(text(&shown[..at.min(shown.len())]), base));
        let cursor: String = shown.get(at).map_or(" ".into(), |c| c.to_string());
        spans.push(Span::styled(cursor, base.bg(t.accent).fg(t.on_accent)));
        let after = shown.get(at + 1..).unwrap_or_default();
        spans.push(Span::styled(text(after), base));
        let used = shown.len().max(at + 1);
        spans.push(Span::styled(" ".repeat(width.saturating_sub(used)), base));
    } else {
        spans.push(Span::styled(text(&shown), base));
        spans.push(Span::styled(" ".repeat(width.saturating_sub(shown.len())), base));
    }
    Line::from(spans)
}

/// The Add / Edit station dialog.
fn draw_station_edit(t: &Theme, frame: &mut Frame, area: Rect, ed: &StationEdit) {
    let width = area.width.min(72);
    let [row] = Layout::vertical([Constraint::Length(8)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let title = if ed.index.is_some() { t!(" Edit station ") } else { t!(" Add station ") };
    let block = dialog_box(t, title)
        .title_bottom(Line::from(t!(" Tab switch · Enter save · Esc cancel ").fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let [_, name, url, _, err] = Layout::vertical([Constraint::Length(1); 5]).areas(inner);
    let field_width = inner.width.saturating_sub(10) as usize;
    frame.render_widget(field_line(t, t!("Name"), 6, &ed.name, !ed.on_url, field_width), name);
    frame.render_widget(field_line(t, t!("URL"), 6, &ed.url, ed.on_url, field_width), url);
    let hint = match &ed.error {
        Some(e) => Line::from(format!("  {e}").fg(radio::art::REC_RED)),
        None if !ed.on_url && ed.name.text.is_empty() => {
            Line::from(t!("  An empty name uses the URL's host").fg(t.dim))
        }
        None => Line::from(t!("  Paste works too").fg(t.dim)),
    };
    frame.render_widget(hint, err);
}

/// `B`: A-B repeat's start and end.
fn draw_ab_dialog(t: &Theme, frame: &mut Frame, area: Rect, d: &AbDialog) {
    let width = area.width.min(52);
    let [row] = Layout::vertical([Constraint::Length(8)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let block = dialog_box(t, t!(" A-B repeat "))
        .title_bottom(Line::from(t!(" Tab next · Enter loop · Esc cancel ").fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let [_, a, b, _, msg, msg2] = Layout::vertical([Constraint::Length(1); 6]).areas(inner);
    let w = inner.width.saturating_sub(12) as usize;
    frame.render_widget(field_line(t, t!("From (A)"), 9, &d.a, !d.on_b, w), a);
    frame.render_widget(field_line(t, t!("To (B)"), 9, &d.b, d.on_b, w), b);
    let (line, line2) = match &d.error {
        Some(e) => (Line::from(format!("  {e}").fg(radio::art::REC_RED)), Line::default()),
        None => (
            Line::from(t!("  Times like 1:23, 1:23.5 or 83 (seconds).").fg(t.dim)),
            Line::from(t!("  Both empty: A-B repeat off.").fg(t.dim)),
        ),
    };
    frame.render_widget(line, msg);
    frame.render_widget(line2, msg2);
}

/// Save as / Rename: the playlist's name.
fn draw_name_dialog(t: &Theme, frame: &mut Frame, area: Rect, d: &NameDialog, tracks: usize) {
    let width = area.width.min(64);
    let [row] = Layout::vertical([Constraint::Length(7)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let (title, hint) = match (&d.rename, &d.replace) {
        (_, Some(_)) => (t!(" Save playlist as "), t!(" y replace · n back ")),
        (Some(_), _) => (t!(" Rename playlist "), t!(" Enter rename · Esc cancel ")),
        (None, _) => (t!(" Save playlist as "), t!(" Enter save · Esc cancel ")),
    };
    let block = dialog_box(t, title)
        .title_bottom(Line::from(hint.fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let [_, field, _, msg, msg2] = Layout::vertical([Constraint::Length(1); 5]).areas(inner);
    let w = inner.width.saturating_sub(10) as usize;
    frame.render_widget(field_line(t, t!("Name"), 6, &d.field, d.replace.is_none(), w), field);
    let (line, line2) = match (&d.replace, &d.error, &d.rename) {
        (Some(other), _, _) => (
            Line::from(t!("  “{other}” already exists. Replace it?", other = other).fg(t.fg).bold()),
            Line::from(vec![
                Span::from("  y").fg(t.accent).bold(),
                Span::from(t!(" replace    ")).fg(t.dim),
                Span::from("n").fg(t.accent).bold(),
                Span::from(t!(" pick another name")).fg(t.dim),
            ]),
        ),
        (None, Some(e), _) => (Line::from(format!("  {e}").fg(radio::art::REC_RED)), Line::default()),
        (None, None, Some(_)) => (Line::from(t!("  Renames the file; the tracks stay the same").fg(t.dim)), Line::default()),
        (None, None, None) => (
            Line::from(
                if tracks == 1 {
                    t!("  1 track as a .m3u8 file").to_string()
                } else {
                    t!("  {tracks} tracks as a .m3u8 file", tracks = tracks)
                }
                .fg(t.dim),
            ),
            Line::default(),
        ),
    };
    frame.render_widget(line, msg);
    frame.render_widget(line2, msg2);
}

/// "Delete this playlist?" / "Load over unsaved changes?"
fn draw_confirm(t: &Theme, frame: &mut Frame, area: Rect, c: &Confirm, current: Option<&str>) {
    let (title, question, detail, yes) = match c {
        Confirm::Delete(name) => (
            t!(" Delete playlist "),
            t!("Delete “{name}”?", name = name),
            t!("Its file goes; the tracks themselves stay.").to_string(),
            t!(" delete    "),
        ),
        Confirm::Load(name) => (
            t!(" Load playlist "),
            t!("Load “{name}” over the playlist?", name = name),
            t!("Unsaved changes to “{name}” are lost.", name = current.unwrap_or(t!("Untitled"))),
            t!(" load    "),
        ),
        Confirm::Close => (
            t!(" Close playlist "),
            t!("Close “{name}” without saving?", name = current.unwrap_or(t!("Untitled"))),
            t!("Its unsaved changes are lost.").to_string(),
            t!(" close    "),
        ),
    };
    let text_w = Span::from(question.as_str()).width().max(Span::from(detail.as_str()).width());
    let width = (text_w as u16 + 6).clamp(34, area.width);
    let [row] = Layout::vertical([Constraint::Length(6)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let block = dialog_box(t, title);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(question.fg(t.fg).bold()),
            Line::from(detail.fg(t.muted)),
            Line::from(""),
            Line::from(vec![
                Span::from("y").fg(t.accent).bold(),
                Span::from(yes).fg(t.dim),
                Span::from("n").fg(t.accent).bold(),
                Span::from(t!(" keep it")).fg(t.dim),
            ]),
        ])
        .centered()
        .block(block),
        dialog,
    );
}

/// "Delete this station?"
fn draw_confirm_delete(t: &Theme, frame: &mut Frame, area: Rect, name: &str) {
    let text = t!("Delete “{name}”?", name = name);
    let width = (Span::from(text.as_str()).width() as u16 + 6).clamp(30, area.width);
    let [row] = Layout::vertical([Constraint::Length(5)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let block = dialog_box(t, t!(" Delete station "));
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(text),
            Line::from(""),
            Line::from(vec![
                Span::from("y").fg(t.accent).bold(),
                Span::from(t!(" delete    ")).fg(t.dim),
                Span::from("n").fg(t.accent).bold(),
                Span::from(t!(" keep it")).fg(t.dim),
            ]),
        ])
        .centered()
        .block(block),
        dialog,
    );
}

/// "Library: 8,091 tracks · 12 read · 8,079 unchanged · 352 WMA skipped · 1.2 s"
fn report_line(r: &ScanReport, total: usize) -> String {
    let mut s = t!(
        "Library: {total} tracks · {read} read · {unchanged} unchanged",
        total = total,
        read = r.read,
        unchanged = r.unchanged
    );
    if r.removed > 0 {
        s += &t!(" · {n} removed", n = r.removed);
    }
    if r.unreadable > 0 {
        s += &t!(" · {n} unreadable", n = r.unreadable);
    }
    if r.unsupported > 0 {
        s += &t!(" · {n} WMA skipped", n = r.unsupported);
    }
    s + &format!(" · {:.1} s", r.elapsed.as_secs_f64())
}

const USAGE: &str = n!("\
Usage: tuinamp [OPTIONS] [FOLDER...]        open the TUI, scanning FOLDERs (default: the
                                            folders in Settings; at first ~/Music)
       tuinamp scan [FOLDER...]             scan only, print a report, no TUI
       tuinamp ctl play-pause|play|pause|stop|next|prev
                                            control the running app (bind media keys to this)
       tuinamp --version                    print the version and platform
       tuinamp --keys                       list every key, as config.toml's [keys] takes them

Options (remembered for the next start):
       --theme NAME                         color theme
       --glyphs nerd|unicode|ascii          icons: Nerd Font glyphs, plain symbols or ASCII

Press T in the app to cycle themes, Space , for settings.");

/// "0.1.0 (linux-x86_64)": the version from Cargo.toml, which cargo hands
/// to the compiler, and the platform as `build.sh` names the binaries.
fn version() -> String {
    use std::env::consts::{ARCH, OS};
    format!("{} ({OS}-{ARCH})", env!("CARGO_PKG_VERSION"))
}

/// `tuinamp scan`: run the scanner in the terminal, without the UI.
/// Handy for testing and for timing the scan.
fn scan_only(db_path: PathBuf, roots: Vec<PathBuf>) -> Result<()> {
    eprintln!("Scanning {roots:?}\nDatabase: {}", db_path.display());
    // Nothing loaded here, so it always reads the library back (for the count).
    let rx = scan::spawn(db_path, roots, 0);
    for event in rx {
        match event {
            ScanEvent::Progress { done, total } => eprint!("\rReading tags: {done}/{total}"),
            ScanEvent::Done { report, tracks } => {
                eprintln!();
                println!("{}", report_line(&report, tracks.map_or(0, |t| t.len())));
                return Ok(());
            }
            ScanEvent::Failed(e) => return Err(color_eyre::eyre::eyre!(e)),
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    // Before any thread starts (color_eyre's doesn't spawn any).
    memory::limit_arenas();
    color_eyre::install()?;

    let mut args = std::env::args().skip(1).peekable();
    // `tuinamp ctl next`: remote control for media keys (see `remote`).
    if args.next_if(|a| a == "ctl").is_some() {
        let arg = args.next().unwrap_or_default();
        let Some(cmd) = remote::Cmd::parse(&arg) else {
            eprintln!("Usage: tuinamp ctl <{}>", remote::Cmd::NAMES.replace(", ", "|"));
            std::process::exit(2);
        };
        if let Err(e) = remote::send(cmd) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let scan_mode = args.next_if(|a| a == "scan").is_some();
    let settings_files = settings::Files::new();
    // Your themes first, so config.toml's theme can be one of them.
    let theme_problems = theme::load_user(&theme::user_dir(&settings_files.config_dir()));
    let (mut settings, settings_note) = settings::load(&settings_files);
    i18n::set(settings.language);
    let (keys, key_problems) =
        keymap::Keymap::from_config(&std::fs::read_to_string(&settings_files.config).unwrap_or_default());
    let mut roots = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-V" | "--version" => {
                // Larry says hello in a terminal; a script reading the
                // version gets just the line.
                if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                    for row in larry::rows(larry::EYES_HAPPY) {
                        println!("  {row}");
                    }
                    println!();
                }
                println!("tuinamp {}", version());
                return Ok(());
            }
            "--keys" => {
                // With config.toml's changes, so it shows the keys in use.
                print!("{}", keys.listing());
                for p in &key_problems {
                    eprintln!("{p}");
                }
                return Ok(());
            }
            "-h" | "--help" => {
                println!("{}\n{}{}", i18n::tr(USAGE), t!("Themes: "), theme::names());
                return Ok(());
            }
            "--glyphs" => {
                let name = args.next().unwrap_or_default();
                let Some(found) = glyphs::Mode::parse(&name) else {
                    eprintln!("Unknown icon set {name:?}: nerd, unicode or ascii.");
                    std::process::exit(2);
                };
                // Remembered, like --theme.
                settings.glyphs = found;
                let _ = settings.save(&settings_files);
            }
            "--theme" => {
                let name = args.next().unwrap_or_default();
                let Some(found) = theme::find(&name) else {
                    eprintln!("Unknown theme {name:?}.\nAvailable: {}", theme::names());
                    std::process::exit(2);
                };
                // Remembered, as if picked with T.
                settings.theme = found;
                let _ = settings.save(&settings_files);
            }
            _ => roots.push(PathBuf::from(arg)),
        }
    }
    // Folders on the command line are for this session only; without
    // any, the saved ones (Settings → General).
    let roots_from_cli = !roots.is_empty();
    if !roots_from_cli {
        roots = settings.music_dirs.clone();
    }
    let db_path = library::default_db_path();

    if scan_mode {
        return scan_only(db_path, roots);
    }
    let mut terminal = ratatui::init();
    // Clicks, taps (Termux sends touches as clicks) and the wheel.
    // Shift+drag still selects text in most terminals.
    // Bracketed paste: a pasted URL arrives as one piece, not as keys.
    let _ = execute!(std::io::stdout(), EnableMouseCapture, EnableBracketedPaste);
    let mut app = App::new(db_path, roots, roots_from_cli, settings, settings_files, keys);
    // Before the first key is read: the answer comes in on stdin.
    app.kitty = art::kitty_picker();
    app.restore_session();
    let key_note = match key_problems.len() {
        0 => None,
        1 => key_problems.into_iter().next(),
        n => Some(t!("{first} (and {more} more: tuinamp --keys lists them)", first = key_problems[0], more = n - 1)),
    };
    if let Some(note) = settings_note.or_else(|| theme_problems.into_iter().next()).or(key_note) {
        app.status = note.clone();
        app.startup_note = Some(note);
    }
    let result = app.run(&mut terminal);
    let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_parse() {
        assert_eq!(parse_time("83"), Some(83.0));
        assert_eq!(parse_time("1:23"), Some(83.0));
        assert_eq!(parse_time(" 01:23.5 "), Some(83.5));
        assert_eq!(parse_time("1:02:03"), Some(3723.0));
        assert_eq!(parse_time("1:x"), None);
        assert_eq!(parse_time(""), None);
        assert_eq!(parse_time("-3"), None);
    }


    #[test]
    fn youtube_filter_words() {
        let words = filter_words("  Café  JAZZ ");
        assert_eq!(words, ["cafe", "jazz"]);
        assert!(matches_words(&words, "Late night jazz at the Café"));
        assert!(!matches_words(&words, "Jazz classics"));
        assert!(matches_words(&filter_words(""), "anything"));
    }

    #[test]
    fn height_tiers() {
        // Status line 1 + Player 17, then the tab bar 1 + Artist / Album 12
        // + 10 for everything, 15 for one area.
        // revamp-ui: status line + transport bar (6 rows bordered, 4 not)
        // + CONTENT_MIN_ROWS.
        assert_eq!(Tier::of(120, 15, true), Tier::Full);
        assert_eq!(Tier::of(120, 14, true), Tier::Compact);
        assert_eq!(Tier::of(120, 13, false), Tier::Full);
        assert_eq!(Tier::of(120, 12, false), Tier::Compact);
        assert_eq!(Tier::of(120, 12, true), Tier::TooSmall);
        assert_eq!(Tier::of(120, 8, false), Tier::TooSmall);
        assert_eq!(Tier::of(59, 50, true), Tier::TooSmall);
    }

    #[test]
    fn braille_bars_grow_up() {
        assert_eq!(braille(0, 0), " ");
        assert_eq!(braille(1, 0), "⡀"); // bottom-left dot
        assert_eq!(braille(0, 1), "⢀"); // bottom-right dot
        assert_eq!(braille(2, 1), "⣄");
        assert_eq!(braille(4, 4), "⣿");
    }
}
