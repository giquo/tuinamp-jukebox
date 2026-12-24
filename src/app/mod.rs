//! The app: its state (`App`, with the types it keeps) and its methods,
//! one file per area (playback, playlist, YouTube, radio, input…).

mod draw;
pub mod views;
mod eq_ab;
mod input;
mod library;
mod playback;
mod playlist;
mod radio;
mod run;
mod saved;
mod session;
mod settings;
mod tags;
mod online;
mod update;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

use crate::app::views::help::Help;
use crate::app::views::sidebar::Sidebar;
use crate::audio::player::Audio;
use crate::audio::spectrum::Analyzer;
use crate::config::settings::Settings;
use crate::library::{
    Library,
    browse::Browser,
    scan::{self, ScanEvent},
};
use crate::playlist::{Entry, Playlist};
use crate::ui::art::Cover;
use crate::ui::glyphs::Glyphs;
use crate::ui::settings_dialog::SettingsDialog;
use crate::ui::tag_edit::TagEditor;
use crate::ui::theme::Theme;
use crate::ui::widgets::Field;
use color_eyre::Result;
use ratatui::{
    layout::Rect,
    widgets::{ListState, TableState},
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Repeat {
    Playlist,
    Single,
    Off,
}

/// Where the loaded track came from, which decides what plays next.
pub(crate) enum PlayFrom {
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
pub(crate) enum Screen {
    /// The Playlist right of the main panel.
    Wide,
    /// The Playlist under the main panel (or in its place).
    Narrow,
}

/// What the screen's height leaves room for, under the Player.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Tier {
    /// Everything: Artist and Album over Tracks (wide), or over the
    /// Playlist (narrow).
    Full,
    /// The Player alone, small: no art, no visualizer.
    Compact,
    /// Not even that fits: a note saying so.
    TooSmall,
}

impl Tier {
    /// `bordered`: whether the panels have borders (the Terminal theme),
    /// which takes rows; see `min_height`.
    pub(crate) fn of(width: u16, height: u16, bordered: bool) -> Self {
        if width < MIN_WIDTH || height < min_height(bordered) {
            return Tier::TooSmall;
        }
        // revamp-ui: under the status line and the transport bar, room
        // for the sidebar and a view; else the Player alone, compact.
        let bar = bar_height(width, bordered);
        match height.checked_sub(1 + bar) {
            Some(below) if below >= CONTENT_MIN_ROWS => Tier::Full,
            _ => Tier::Compact,
        }
    }

    /// Whether anything shows under the Player.
    pub(crate) fn has_panels(self) -> bool {
        self == Tier::Full
    }
}

/// Rows the sidebar and the view need over the transport bar; with fewer,
/// only the Player shows (compact).
pub(crate) const CONTENT_MIN_ROWS: u16 = 8;

/// Rows the library's panes need, under the tab bar, to show the selected
/// track's (or album's) details under them.
pub(crate) const DETAIL_MIN_ROWS: u16 = 18;

/// Rows the sidebar and the view need under the whole Player for it to
/// go on top; with fewer, it's the transport bar at the bottom. Enough for
/// the details (the tab bar, and the borders if the theme has them, come
/// on top of theirs): the Player shrinks before they go.
pub(crate) const fn top_content_min_rows(bordered: bool) -> u16 {
    DETAIL_MIN_ROWS + 1 + if bordered { 2 } else { 0 }
}

/// From this width the track sits left of the Player's controls, on
/// their row; narrower, it has a row of its own.
pub(crate) const TRACK_BESIDE_MIN_WIDTH: u16 = 100;

/// Whether a Player `width` columns wide has the track on the controls' row.
pub(crate) const fn track_beside(width: u16) -> bool {
    width >= TRACK_BESIDE_MIN_WIDTH
}

/// Player panel height: borders, a free row, the title, the content (the
/// head unit 7 rows, so Larry's box fits, a free row, the seek bar, the
/// controls, and the track if it has its own row) and a free row. Without
/// borders the bottom one is the gap under the panel, and the top one
/// another row of content.
pub(crate) const fn player_height(width: u16) -> u16 {
    if track_beside(width) { 16 } else { 17 }
}

/// The transport bar's height: the seek bar, the controls, the track if
/// it has its own row, and the borders if the theme has them.
pub(crate) const fn bar_height(width: u16, bordered: bool) -> u16 {
    SEEK_ROWS + 1 + !track_beside(width) as u16 + if bordered { 2 } else { 0 }
}

/// Rows of the seek bar: a waveform SEEK_ROWS × 4 braille dots tall.
pub(crate) const SEEK_ROWS: u16 = 2;

/// What the session files hold: the playlist's and the queue's paths, and
/// the rest. See `App::session_now`.
pub(crate) type SessionState = (Vec<PathBuf>, Vec<PathBuf>, crate::config::session::Session);

/// Playlist tracks the BPM column looks up in the database per tick.
pub(crate) const BPM_LOOKUPS: usize = 50;

/// How often the session (playlist, track and position) is written, if
/// it changed. See `session`.
pub(crate) const SESSION_EVERY: Duration = Duration::from_secs(5);

/// How long after a track change to give freed memory back (see
/// `memory`): its cover, waveform and decoder are loaded by then, and a
/// crossfade is over.
pub(crate) const TRIM_AFTER: Duration = Duration::from_secs(8);

/// How often the loop looks at keys and background work, and the frame
/// rate while something on screen moves.
pub(crate) const TICK: Duration = Duration::from_millis(50);

/// With nothing moving, the screen is still redrawn this often, in case
/// something changed that nothing told the loop about.
pub(crate) const IDLE_REDRAW: Duration = Duration::from_secs(1);

/// From this width the Playlist sits right of the main panel (at 30%,
/// its 30 columns); below it, under it.
pub(crate) const WIDE_MIN_WIDTH: u16 = 100;

/// Where the source lives (Settings → About).
pub(crate) const REPO_URL: &str = "github.com/giquo/tuinamp-jukebox";

/// The narrowest the Player fits in; below it, or below `min_height`, only
/// a note that the terminal is too small.
pub(crate) const MIN_WIDTH: u16 = 40;

/// Tracks shown in place of the compact Player (`g t`) must show at least
/// this many tracks; see `min_height`.
pub(crate) const MIN_TRACK_ROWS: u16 = 3;

/// The shortest screen where Tracks, in the Player's place, still shows
/// MIN_TRACK_ROWS tracks: the status line, the tab bar, Tracks' title, the
/// free row under it, its header and its footer; with borders, the main
/// panel's and Tracks' too.
pub(crate) const fn min_height(bordered: bool) -> u16 {
    let chrome = if bordered { 10 } else { 6 };
    chrome + MIN_TRACK_ROWS
}

/// Station rows shown under the radio when the Radio tab isn't side by side.
pub(crate) const STATION_ROWS: u16 = 4;

/// Which panel receives j/k. Laid out like a wide screen:
///
/// ```text
///   Player
///   Artist | Album | Playlist
///   Tracks         |
/// ```
/// Ctrl+h/j/k/l moves between them; see `move_focus`.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Focus {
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
pub(crate) enum Hit {
    /// Anywhere in a panel not covered by something more specific.
    Panel(Focus),
    Search,
    /// A list's rows; `first` is the item in the area's top row.
    Rows { list: RowList, first: usize },
    /// Larry, where the album art goes when there's none: a hop.
    Larry,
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
    SettingsGlyphs(crate::ui::glyphs::Mode),
    /// Tag editor: a field's row.
    TagRow(usize),
    /// The buttons on the Playlist and Manage tabs' bottom row.
    Button(PlButton),
    /// The visualizer: its next look.
    Visualizer,
    /// The transport bar's track: Now Playing.
    NowPlaying,
    /// Now Playing's "Lyrics" toggle, and the lyrics themselves.
    LyricsToggle,
    Lyrics,
    /// Correcting the lyrics: one of the results.
    LyricsFound(usize),
    /// The sidebar's rows; `first` is the row at the top.
    SideRow { first: usize },
    /// An album in the grid of covers.
    Album(usize),
    /// A key in the panel of what can follow `g`, Space…
    NextKey(crate::config::keymap::Key),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PlButton {
    Save,
    SaveAs,
    Load,
    Append,
    Rename,
    Delete,
    ClearQueue,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum RowList {
    Playlist,
    Saved,
    Artists,
    Tracks,
    Stations,
    Queue,
    Youtube,
}

/// A YouTube song playing while it downloads (see `online`).
pub(crate) struct YtStream {
    pub(crate) path: PathBuf,
    pub(crate) stream: crate::radio::stream::Stream,
    /// Start playing once it's handed to the player (else: paused).
    pub(crate) start: bool,
    /// Handed to the player already.
    pub(crate) attached: bool,
}

/// Lines a mouse wheel notch (or a swipe step in Termux) scrolls.
pub(crate) const WHEEL_ROWS: isize = 3;

/// The station playing, or tuning in.
pub(crate) struct Live {
    pub(crate) station: crate::radio::Station,
    pub(crate) stream: crate::radio::stream::Stream,
    /// Handed to the player yet (it waits for some audio to pile up).
    pub(crate) attached: bool,
    /// When we started tuning in.
    pub(crate) since: Instant,
    /// When the sound started.
    pub(crate) on_air: Option<Instant>,
}

/// Give up on a station that hasn't played a sound by then.
pub(crate) const TUNE_IN_TIMEOUT: Duration = Duration::from_secs(20);

/// The Add / Edit station dialog.
pub(crate) struct StationEdit {
    /// The row being edited; None when adding.
    pub(crate) index: Option<usize>,
    pub(crate) name: Field,
    pub(crate) url: Field,
    /// Typing into the URL (else the name).
    pub(crate) on_url: bool,
    /// Why the last Enter didn't save.
    pub(crate) error: Option<String>,
}

/// Playback speeds `[` and `]` step through.
pub(crate) const SPEEDS: [f32; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

/// `B`: the A-B repeat's start and end, typed.
pub(crate) struct AbDialog {
    pub(crate) a: Field,
    pub(crate) b: Field,
    /// Typing in B (else A).
    pub(crate) on_b: bool,
    pub(crate) error: Option<String>,
}

/// Typing a playlist's name: Save as, or Rename on the Manage tab.
pub(crate) struct NameDialog {
    pub(crate) field: Field,
    /// Renaming this saved playlist; `None` for Save as.
    pub(crate) rename: Option<String>,
    /// Save as a name that's taken: asking whether to replace it.
    pub(crate) replace: Option<String>,
    pub(crate) error: Option<String>,
}

/// A yes / no question about a saved playlist.
pub(crate) enum Confirm {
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
pub(crate) struct Visual {
    /// Where a range started (`v`); it runs to the cursor while the
    /// cursor moves. `None`: moving doesn't select.
    pub(crate) anchor: Option<usize>,
    /// Rows picked one by one (Space), or ranges already closed.
    pub(crate) picked: BTreeSet<usize>,
}

impl Visual {
    /// Every selected row, in list order.
    pub(crate) fn rows(&self, cursor: usize) -> BTreeSet<usize> {
        let mut rows = self.picked.clone();
        if let Some(a) = self.anchor {
            rows.extend(a.min(cursor)..=a.max(cursor));
        }
        rows
    }

    /// Close the open range: its rows join the picked ones.
    pub(crate) fn commit(&mut self, cursor: usize) {
        self.picked = self.rows(cursor);
        self.anchor = None;
    }
}

/// What the desktop's media controls and Termux's notification show.
pub(crate) struct NowPlaying {
    /// Changes when the track (or radio song) does.
    pub(crate) key: String,
    pub(crate) title: String,
    pub(crate) artist: String,
    // Only MPRIS (desktop Linux) shows these; Termux's notification has
    // just the title and artist. Windows and macOS get media controls in
    // 1.0.0.
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    pub(crate) album: String,
    #[cfg_attr(not(any(target_os = "linux", windows)), allow(dead_code))]
    pub(crate) secs: f64,
}

pub(crate) struct App {
    pub(crate) quit: bool,
    /// Asking "Quit while playing?" before `q` really quits.
    pub(crate) confirm_quit: bool,
    /// The F1 cheatsheet, when open.
    pub(crate) help: Option<Help>,
    /// The Settings dialog (`␣ ,`), when open.
    pub(crate) settings_dialog: Option<SettingsDialog>,
    /// The tag editor (`i`), when open.
    pub(crate) tag_edit: Option<TagEditor>,
    /// VISUAL mode in the Tracks pane (`v`).
    pub(crate) visual: Option<Visual>,
    /// VISUAL in the playlist: rows of `playlist.entries`. Its own, so
    /// the Tracks pane's keeps working as it did.
    pub(crate) pl_visual: Option<Visual>,
    /// Tracks cut with `dd` (or `d` in VISUAL), waiting for `p` / `P`.
    pub(crate) cut: Vec<Entry>,
    /// The playlist search (`/` in the playlist): what to look for, kept
    /// after Enter for `n` / `N`.
    pub(crate) pl_query: String,
    /// While typing it: the row the cursor was on, to go back to on Esc.
    pub(crate) pl_searching: Option<Option<usize>>,

    /// The left sidebar.
    pub(crate) side: Sidebar,
    /// How far the album view is scrolled, in rows.
    pub(crate) album_offset: usize,
    /// The album view's blocks, kept between frames.
    pub(crate) album_groups: std::cell::RefCell<Option<std::rc::Rc<views::album_view::Groups>>>,
    /// The grid of covers, as last drawn.
    pub(crate) album_grid: crate::app::views::album_grid::AlbumGrid,
    /// The album view is narrow: each album's details over its tracks
    /// instead of beside them (see `album_view`).
    pub(crate) album_stacked: bool,
    /// The year, genre and format of the track with that path, for the
    /// wide Now Playing.
    pub(crate) np_tags: Option<(PathBuf, Vec<String>)>,
    /// Now Playing's lyrics.
    pub(crate) lyrics: crate::app::views::lyrics::LyricsView,
    /// How far Now Playing's Up next is scrolled.
    pub(crate) np_offset: usize,
    /// The last frame had the whole Player on top (a tall screen), not
    /// the transport bar at the bottom.
    pub(crate) player_top: bool,
    /// A saved playlist's tracks, read for the sidebar's preview, and the
    /// cursor on them.
    pub(crate) saved_preview: Option<(String, Vec<Entry>)>,
    pub(crate) preview_state: TableState,
    /// `{` / `}` jumped to an album: the next frame puts it at the top.
    pub(crate) album_snap: bool,
    /// `f` / `F` was typed (forward / backward): the next key is the
    /// letter to jump to.
    pub(crate) find_letter: Option<bool>,
    /// The album view's covers.
    pub(crate) album_art: crate::ui::art::AlbumArt,
    /// The pictures of the online songs selected.
    pub(crate) thumbs: crate::ui::art::Thumbs,

    // ── saved playlists ──
    pub(crate) playlists_dir: PathBuf,
    /// What the Manage tab lists.
    pub(crate) saved: Vec<crate::playlist::saved::SavedList>,
    /// The saved playlist the playlist was loaded from or last saved as;
    /// `None` while it's Untitled.
    pub(crate) playlist_name: Option<String>,
    /// Its tracks as saved, to tell whether it has changed since.
    pub(crate) playlist_saved: Vec<PathBuf>,
    /// What the session files (see `session`) hold now: the playlist's
    /// paths and the rest, so they're only written when something changed.
    pub(crate) session_saved: SessionState,
    /// When the session was last checked for changes to write.
    pub(crate) session_at: Instant,
    pub(crate) name_dialog: Option<NameDialog>,
    pub(crate) confirm: Option<Confirm>,

    // ── play queue ──
    /// Tracks queued with `e`; they play before the playlist goes on.
    pub(crate) play_queue: Playlist,
    pub(crate) queue_state: TableState,
    /// While the queue plays: where playback was before it, to go back to.
    pub(crate) resume_from: Option<PlayFrom>,
    pub(crate) playing: bool,
    /// When the app started: Larry's loop counts from it.
    pub(crate) started: Instant,
    /// Larry blinks and smiles while music plays (Settings → General).
    pub(crate) larry_animation: bool,
    /// Ask GitHub once a day for a newer version (Settings → General),
    /// and what the last check found (see `system::update`).
    pub(crate) check_updates: bool,
    pub(crate) update_checked: Option<u64>,
    pub(crate) update_latest: Option<String>,
    pub(crate) update_told: Option<String>,
    /// The check's answer, while it's underway.
    pub(crate) update_rx: Option<Receiver<Result<String, String>>>,
    /// When Larry last hopped (a click on him, or the Konami code).
    pub(crate) larry_hop: Option<Instant>,
    /// How much of the Konami code is typed so far.
    pub(crate) konami_at: usize,
    /// Which "baah" the last hop played (see `larry::next_baah`).
    pub(crate) baah_last: Option<usize>,
    /// See `Settings::radio_examples`.
    pub(crate) radio_examples: Option<Vec<String>>,
    pub(crate) show_remaining: bool,
    pub(crate) position: f64, // seconds into current track
    pub(crate) playlist: Playlist,
    pub(crate) volume: u16,
    pub(crate) muted: bool,
    pub(crate) shuffle: bool,
    /// What shuffle has played, for Previous (see `shuffle`).
    pub(crate) shuffled: crate::playlist::shuffle::Shuffle,
    /// The order tracks played from the library came in, so turning
    /// shuffle off can put the upcoming ones back in it.
    pub(crate) library_order: Vec<PathBuf>,
    pub(crate) repeat: Repeat,
    pub(crate) playlist_tab: usize, // 0 Playlist, 1 Manage, 2 Queue
    pub(crate) main_tab: usize,     // 0 Library, 1 Radio, 2 Youtube
    pub(crate) focus: Focus,
    pub(crate) playlist_state: TableState,
    pub(crate) saved_state: TableState,
    /// Index for `crate::ui::theme::get`.
    pub(crate) theme: usize,
    /// Which icons to draw (Settings → Theme, `i`).
    pub(crate) glyphs: crate::ui::glyphs::Mode,
    pub(crate) settings_files: crate::config::settings::Files,
    /// Settings as last written to disk, to tell when they need saving.
    pub(crate) saved_settings: Settings,

    // ── library ──
    pub(crate) lib: Library,
    pub(crate) browser: Browser,
    /// Scroll position of each library pane. The selected row itself lives
    /// in `browser.sel`; these only remember how far each list is scrolled.
    pub(crate) pane_states: [ListState; 2],
    pub(crate) track_state: TableState,
    /// First scrolling column shown in the track table (see `columns`).
    pub(crate) track_col: usize,
    /// True while typing a search after `/`.
    pub(crate) searching: bool,
    /// Album art of the current track, once loaded (None if it has none).
    pub(crate) cover: Option<Cover>,
    /// Track the cover (or the load in progress) belongs to.
    pub(crate) cover_for: Option<PathBuf>,
    /// Cover being read on a background thread.
    pub(crate) cover_rx: Option<Receiver<(PathBuf, Option<Cover>)>>,
    /// When the current track came up, to time the title's side scroll.
    pub(crate) marquee_start: Instant,
    /// Each list's selected row and since when, so a name too long for
    /// its column slides from the start when the cursor lands on it (see
    /// `fit` and `App::scroll_for`).
    pub(crate) sel_since: std::cell::RefCell<HashMap<&'static str, (usize, Instant)>>,
    /// Playback speed (one of `SPEEDS`), kept for every track; live radio
    /// plays at 1× anyway. Shown under the sample rate.
    pub(crate) speed: f32,
    /// A-B repeat: A set, and B once set; between them it loops. Cleared
    /// when another track loads.
    pub(crate) ab: Option<(f64, Option<f64>)>,
    /// `B`: typing A and B.
    pub(crate) ab_dialog: Option<AbDialog>,
    /// Correcting the lyrics (`Space L`).
    pub(crate) lyrics_dialog: Option<crate::ui::lyrics_dialog::LyricsDialog>,
    /// The equalizer's curve and presets, and its dialog (`E`).
    pub(crate) eq: crate::ui::eq_dialog::Eq,
    pub(crate) eq_dialog: Option<crate::ui::eq_dialog::EqDialog>,
    /// Arrangement used for the last frame (see `Screen`).
    pub(crate) screen: Screen,
    /// Terminal width at the last frame.
    pub(crate) frame_width: u16,
    /// What the height leaves room for; see `Tier`.
    pub(crate) tier: Tier,
    /// The terminal's image protocol (kitty or sixel), for real album art;
    /// see `crate::ui::art::detect_graphics`.
    pub(crate) graphics: Option<crate::ui::art::Graphics>,
    /// The panel that had focus when the screen got too short for it.
    pub(crate) hidden_focus: Option<Focus>,
    /// Where the panels went in the last frame (all but the status bar):
    /// a borderless panel leaves a free cell only toward a neighbour
    /// inside it, not at the screen's edge. See `draw_panel`.
    pub(crate) body: Rect,
    /// "X/Y" for the breadcrumb row, set while drawing the view under it.
    pub(crate) crumb_count: Option<String>,
    /// Library pane focused last (0 artist, 1 album, 2 tracks). On narrow
    /// screens it decides which panes are shown.
    pub(crate) last_lib_pane: usize,
    /// On short screens, whether Playlist (rather than Library) was the
    /// last of the two focused, so it's the one shown under the Player.
    pub(crate) last_was_playlist: bool,
    /// Keys typed so far of a multi-key command (`g…` go to, Space leader
    /// commands), waiting for the rest.
    pub(crate) pending: Option<crate::config::keymap::Seq>,
    /// A message from startup, kept over the first scan's report.
    pub(crate) startup_note: Option<String>,
    /// What NORMAL mode's keys do (config.toml's [keys]).
    pub(crate) keys: crate::config::keymap::Keymap,
    pub(crate) db_path: PathBuf,
    /// Folders this session scans: the saved `music_dirs`, or the ones
    /// given on the command line.
    pub(crate) roots: Vec<PathBuf>,
    /// Library folders as saved in the settings (Settings → General).
    pub(crate) music_dirs: Vec<PathBuf>,
    /// `roots` came from the command line rather than the settings.
    pub(crate) roots_from_cli: bool,
    /// The folders changed while a scan was running: scan again after it.
    pub(crate) rescan_queued: bool,
    /// When to hand freed memory back to the OS (see `memory`): set a
    /// little after a track change, once its loading is over.
    pub(crate) trim_at: Option<Instant>,
    /// Messages from the background scanner, while a scan is running.
    pub(crate) scan_rx: Option<Receiver<ScanEvent>>,
    pub(crate) scan_progress: Option<(usize, usize)>,
    /// One-line message shown on the right of the status bar.
    pub(crate) status: String,
    /// Clickable areas of the last frame, from back to front: when they
    /// overlap, the last one wins.
    pub(crate) hits: Vec<(Rect, Hit)>,
    /// Listens for `tuinamp ctl …` (media keys). None if it couldn't start.
    pub(crate) remote: Option<crate::system::remote::Server>,
    /// Running in Termux: keep a media notification up to date.
    pub(crate) termux: bool,
    /// Track and play state the notification shows, to update it only
    /// when they change.
    pub(crate) notified: Option<(Option<String>, bool)>,
    /// Registered with the desktop as an MPRIS player (media keys, GNOME's
    /// media controls). None without a desktop session.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) mpris: Option<crate::system::mpris::Mpris>,
    /// What MPRIS was last told: track, loaded, playing, and the position
    /// at that moment, to notice seeks.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) mpris_told: Option<(Option<String>, bool, bool, f64, Instant)>,

    // ── playback ──
    /// `None` if no sound output could be opened; the app still works,
    /// it just can't play.
    pub(crate) audio: Option<Audio>,
    /// Path of the file loaded in `audio`. Usually the playlist's current
    /// track, but not always: after adding to an empty playlist, a track is
    /// selected as current but nothing has been opened yet.
    pub(crate) loaded: Option<PathBuf>,
    /// Whether a play has been counted for the loaded track already.
    pub(crate) counted: bool,
    /// Our own connection to the library database, for saving play counts.
    pub(crate) db: Option<rusqlite::Connection>,
    pub(crate) play_from: PlayFrom,
    pub(crate) analyzer: Analyzer,
    /// Reused every frame for the samples read from the tap.
    pub(crate) samples: Vec<f32>,
    /// The visualizer's bars of the last frame, 0-100. The radio's grille
    /// lights up with them.
    pub(crate) viz_bars: Vec<u64>,
    /// The visualizer's look, and what it remembers between frames.
    pub(crate) vis: crate::ui::visualizer::Visualizer,

    // ── radio ──
    pub(crate) stations: crate::radio::Stations,
    pub(crate) station_state: TableState,
    /// The Add / Edit station dialog, when open.
    pub(crate) station_edit: Option<StationEdit>,
    /// Asking "Delete this station?" about this row.
    pub(crate) confirm_delete: Option<usize>,
    /// The station on air, or tuning in.
    pub(crate) live: Option<Live>,

    // ── youtube ──
    pub(crate) yt: crate::online::Online,
    /// The last search's results (or the open list's songs), and what
    /// was searched for. `yt_results` are the ones shown: those of
    /// `yt_all` that match `yt_filter`.
    pub(crate) yt_all: Vec<crate::online::Song>,
    pub(crate) yt_results: Vec<crate::online::Song>,
    /// `/` on an open list: only its songs with these words show.
    pub(crate) yt_filter: String,
    /// Typing a filter for the open list's songs.
    pub(crate) yt_filtering: bool,
    pub(crate) yt_state: TableState,
    pub(crate) yt_query: String,
    /// Typing a search in the Youtube tab, and what's typed so far.
    pub(crate) yt_typing: bool,
    pub(crate) yt_input: String,
    /// A search is on its way.
    pub(crate) yt_searching: bool,
    /// Where the search typed looks, and whether for playlists rather
    /// than songs (only YouTube's): `Tab` while typing goes through
    /// YouTube, YouTube's playlists and SoundCloud (see `next_search`).
    pub(crate) yt_search_source: crate::online::Source,
    pub(crate) yt_search_lists: bool,
    /// Where `yt_query` looked, and whether it was a playlist search.
    pub(crate) yt_query_source: crate::online::Source,
    pub(crate) yt_query_lists: bool,
    /// The playlists the last such search found, shown while no list is
    /// open; and which was picked, to come back to it from its songs.
    pub(crate) yt_found: Vec<crate::online::youtube::List>,
    pub(crate) yt_found_sel: Option<usize>,
    /// The search those playlists came from, while one of them is open.
    pub(crate) yt_found_query: String,
    /// The ids of the videos you've liked, for the Player's heart: from
    /// the last run until Liked videos has loaded again.
    pub(crate) yt_liked: Option<HashSet<String>>,
    pub(crate) yt_liked_asked: bool,
    /// A link being looked up (its `yt_query`): play it once it's found.
    pub(crate) yt_play_found: Option<String>,
    /// The YouTube song loaded while it downloads: `load_current` found it
    /// wasn't on disk yet. Once it's downloaded it keeps streaming to the
    /// end; a seek reopens it as a file.
    pub(crate) yt_stream: Option<YtStream>,
    /// The stream played before it, kept until the next one starts, so a
    /// fade out (crossfade, stop) can finish: dropping a stream silences it.
    pub(crate) yt_prev: Option<crate::radio::stream::Stream>,
    /// While the radio is what the player shows: its station, kept after
    /// stopping so `c` can tune in again. Cleared when a track plays.
    pub(crate) radio_resume: Option<crate::radio::Station>,
    /// Where the dial's needle is drawn; slides to the station's spot.
    pub(crate) needle: f32,
    /// Set while drawing: something on screen moves by itself (a title
    /// sliding sideways, spectrum bars falling, the radio's needle), so
    /// the next frame is needed even if nothing else happens.
    pub(crate) animating: bool,
    pub(crate) record_back_minutes: u32,
    pub(crate) record_dir: Option<PathBuf>,
    /// Fade out on pause / stop, and crossfade between tracks, in tenths
    /// of a second (Settings → General).
    pub(crate) fade_out: u16,
    pub(crate) crossfade: u16,
    /// Days unplayed before a cached online song goes (0: never).
    pub(crate) yt_clean_days: u32,
    /// How yt-dlp signs in for My YouTube (empty: no profile), and how
    /// it's shown ("Firefox · default-release").
    pub(crate) yt_profile: String,
    pub(crate) yt_profile_label: String,
    /// Profiles used before, most recent first, for `P`.
    pub(crate) yt_recent: Vec<String>,
    /// My YouTube: the fixed lists, then your playlists once they're in.
    pub(crate) yt_lists_all: Vec<crate::online::youtube::List>,
    /// Your playlists were asked for (with this profile), are on their
    /// way, or couldn't be had.
    pub(crate) yt_lists_asked: bool,
    pub(crate) yt_lists_loading: bool,
    pub(crate) yt_lists_error: Option<String>,
    /// The results are one of your lists (its id), not a search.
    pub(crate) yt_open: Option<String>,
    /// Why the last search or list didn't come, shown in place of results.
    pub(crate) yt_failed: Option<String>,
    /// The list open is still coming in, song by song (SoundCloud's): how
    /// many are looked up, of how many.
    pub(crate) yt_loading: Option<(usize, usize)>,
    /// The SoundCloud user whose likes and playlists show (empty: none).
    pub(crate) sc_user: String,
    /// Their likes, then their playlists once they're in.
    pub(crate) sc_lists: Vec<crate::online::List>,
    /// Their playlists were asked for, are on their way, or couldn't be had.
    pub(crate) sc_lists_asked: bool,
    pub(crate) sc_lists_loading: bool,
    pub(crate) sc_lists_error: Option<String>,
    /// The crossfade into the next track has started for the loaded one.
    pub(crate) crossfading: bool,

    // ── seek-bar waveform ──
    /// The waveform shown, and the track it belongs to.
    pub(crate) waveform: Option<(PathBuf, crate::audio::waveform::Waveform)>,
    /// One being computed in the background, for that track.
    pub(crate) wave_job: Option<(PathBuf, Receiver<Result<crate::audio::waveform::Analysis, String>>)>,
    /// The tempo of the track shown, in BPM (None: no clear beat), and
    /// the track. Worked out along with the waveform.
    pub(crate) tempo: Option<(PathBuf, Option<f32>)>,
    /// The playlist's BPM column (`␣ b`), and the tempos it shows (None:
    /// no clear beat). While it shows, the playlist's tracks without one
    /// are worked out in the background, one at a time (`sync_bpm_column`).
    pub(crate) bpm_column: bool,
    pub(crate) bpms: HashMap<PathBuf, Option<f32>>,
    pub(crate) bpm_job: Option<(PathBuf, Receiver<Result<crate::audio::waveform::Analysis, String>>)>,
    /// Tracks whose tempo couldn't be worked out (an online song not
    /// downloaded yet, say), so they aren't tried again and again.
    pub(crate) bpm_failed: HashSet<PathBuf>,
    /// Track whose waveform couldn't be made; it keeps the plain bar.
    pub(crate) wave_failed: Option<PathBuf>,
}

impl App {
    pub(crate) fn new(
        db_path: PathBuf,
        roots: Vec<PathBuf>,
        roots_from_cli: bool,
        mut settings: Settings,
        settings_files: crate::config::settings::Files,
        keys: crate::config::keymap::Keymap,
    ) -> Self {
        // Load the cached library from SQLite: instant, no files are opened.
        // Then rescan in the background to pick up changes since last time.
        let (db, tracks, mut status) = match crate::library::db::open(&db_path) {
            Ok(c) => match crate::library::db::load_all(&c) {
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
        let (stations, offered) = crate::radio::Stations::load(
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
        // `crate::online::youtube::pin_profile`). Saved with the next settings change.
        let browser_profiles = crate::online::youtube::browser_profiles();
        let yt_profile = crate::online::youtube::pin_profile(&settings.yt_profile, &browser_profiles);
        let eq = crate::ui::eq_dialog::Eq {
            on: settings.eq_on,
            curve: settings.eq_curve,
            preset: settings.eq_preset.clone(),
            presets: settings.eq_presets.clone(),
        };
        let larry_animation = settings.larry_animation;
        let side = Sidebar::new(settings.yt_playlists_open, settings.sc_playlists_open);
        Self {
            larry_animation,
            check_updates: settings.check_updates,
            update_checked: settings.update_checked,
            update_latest: settings.update_latest.clone(),
            update_told: settings.update_told.clone(),
            update_rx: None,
            larry_hop: None,
            konami_at: 0,
            baah_last: None,
            radio_examples,
            eq,
            record_back_minutes: settings.record_back_minutes,
            record_dir: settings.record_dir.clone(),
            fade_out: settings.fade_out,
            crossfade: settings.crossfade,
            yt_clean_days: settings.yt_clean_days,
            yt_profile_label: crate::online::youtube::profile_label(&yt_profile, &browser_profiles),
            yt_lists_all: if yt_profile.is_empty() { Vec::new() } else { crate::online::youtube::fixed_lists() },
            yt_profile,
            yt_recent: settings.yt_recent.clone(),
            yt_lists_asked: false,
            yt_lists_loading: false,
            yt_lists_error: None,
            yt_open: None,
            yt_failed: None,
            yt_loading: None,
            sc_lists: if settings.sc_user.is_empty() { Vec::new() } else { vec![crate::online::soundcloud::likes(&settings.sc_user)] },
            sc_user: settings.sc_user.clone(),
            sc_lists_asked: false,
            sc_lists_loading: false,
            sc_lists_error: None,
            crossfading: false,
            stations,
            station_state,
            station_edit: None,
            confirm_delete: None,
            live: None,
            yt: crate::online::Online::new(),
            yt_all: Vec::new(),
            yt_results: Vec::new(),
            yt_filter: String::new(),
            yt_filtering: false,
            yt_state: TableState::default(),
            yt_query: String::new(),
            yt_typing: false,
            yt_input: String::new(),
            yt_searching: false,
            yt_search_source: crate::online::Source::Youtube,
            yt_search_lists: false,
            yt_query_source: crate::online::Source::Youtube,
            yt_query_lists: false,
            yt_found: Vec::new(),
            yt_found_sel: None,
            yt_found_query: String::new(),
            yt_liked: crate::online::youtube::cached_liked(&settings.yt_profile),
            yt_liked_asked: false,
            yt_play_found: None,
            yt_stream: None,
            yt_prev: None,
            radio_resume: None,
            needle: 0.0,
            animating: false,
            viz_bars: Vec::new(),
            vis: crate::ui::visualizer::Visualizer::new(settings.visualizer),
            waveform: None,
            wave_job: None,
            tempo: None,
            bpm_column: settings.bpm_column,
            bpms: HashMap::new(),
            bpm_job: None,
            bpm_failed: HashSet::new(),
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
            shuffled: crate::playlist::shuffle::Shuffle::new(),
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
            lyrics: crate::app::views::lyrics::LyricsView::new(settings.lyrics),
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
            side,
            album_offset: 0,
            album_groups: Default::default(),
            album_grid: Default::default(),
            album_stacked: false,
            np_tags: None,
            np_offset: 0,
            player_top: false,
            saved_preview: None,
            preview_state: TableState::default(),
            album_snap: false,
            find_letter: None,
            album_art: crate::ui::art::AlbumArt::new(),
            thumbs: crate::ui::art::Thumbs::new(),
            playlists_dir: crate::playlist::saved::default_dir(&db_path),
            saved: crate::playlist::saved::list(&crate::playlist::saved::default_dir(&db_path)),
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
            termux: crate::system::remote::in_termux(),
            notified: None,
            #[cfg(any(target_os = "linux", windows))]
            mpris: None,
            #[cfg(any(target_os = "linux", windows))]
            mpris_told: None,
            cover: None,
            cover_for: None,
            cover_rx: None,
            marquee_start: Instant::now(),
            sel_since: Default::default(),
            started: Instant::now(),
            speed: 1.0,
            ab: None,
            ab_dialog: None,
            lyrics_dialog: None,
            eq_dialog: None,
            screen: Screen::Wide,
            frame_width: 0,
            tier: Tier::Full,
            graphics: None,
            hidden_focus: None,
            body: Rect::default(),
            crumb_count: None,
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
    /// program (see `crate::ui::theme::get`), so this borrow never ends.
    pub(crate) fn t(&self) -> &'static Theme {
        crate::ui::theme::get(self.theme)
    }

    /// The icons in use. `'static` like `t()`.
    pub(crate) fn g(&self) -> &'static Glyphs {
        self.glyphs.glyphs()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_tiers() {
        // Status line + transport bar (5 rows bordered, 3 not; one more
        // when narrow, for the track) + CONTENT_MIN_ROWS.
        assert_eq!(Tier::of(120, 14, true), Tier::Full);
        assert_eq!(Tier::of(120, 13, true), Tier::Compact);
        assert_eq!(Tier::of(120, 12, false), Tier::Full);
        assert_eq!(Tier::of(120, 11, false), Tier::Compact);
        assert_eq!(Tier::of(80, 15, true), Tier::Full);
        assert_eq!(Tier::of(80, 14, true), Tier::Compact);
        assert_eq!(Tier::of(80, 13, false), Tier::Full);
        assert_eq!(Tier::of(80, 12, false), Tier::Compact);
        assert_eq!(Tier::of(120, 12, true), Tier::TooSmall);
        assert_eq!(Tier::of(120, 8, false), Tier::TooSmall);
        // Phones: 40 columns and up.
        assert_eq!(Tier::of(40, 50, true), Tier::Full);
        assert_eq!(Tier::of(39, 50, true), Tier::TooSmall);
    }
}
