//! User settings that survive restarts: music folders, theme, album sort,
//! volume...
//!
//! Kept in two TOML files:
//!
//! - `~/.config/tuinamp/config.toml`: what you'd set by hand (music
//!   folders, theme, fades, radio and YouTube options). The app saves a
//!   change made in Settings by editing just that value, so your own
//!   comments and order stay.
//! - `~/.local/share/tuinamp/state.toml`: what the app changes as you use
//!   it (volume, shuffle, repeat, the visualizer...). Rewritten whole, so
//!   turning the volume up never touches your config.
//!
//! Unknown keys and bad values are ignored (that setting keeps its
//! default), so an old or hand-edited file never stops the app from
//! starting. A config that isn't valid TOML at all is moved aside to
//! `config.toml.bad` before the app writes a new one.
//!
//! Before 0.7.0 everything was in `settings.conf`, as `key = value` lines;
//! the first start of 0.7.0 moves it to the two new files (see `load`).

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use toml_edit::{Array, DocumentMut, Item, TableLike, Value};

use crate::{
    app::Repeat,
    library::{
        self,
        browse::{AlbumSort, ArtistMode, TrackSort},
    },
    audio::eq::Curve,
    radio::{self, record::MAX_BACK_MINUTES},
    ui::settings_dialog::{expand, tilde},
    ui::theme,
};

#[derive(Clone, PartialEq)]
pub struct Settings {
    /// Folders the library is scanned from. Never empty once loaded.
    pub music_dirs: Vec<PathBuf>,
    /// Index for `theme::get`. Saved by name, so reordering themes is harmless.
    pub theme: usize,
    pub album_sort: AlbumSort,
    /// The Track pane's order, and whether it's the other way round.
    pub track_sort: TrackSort,
    pub track_desc: bool,
    pub artist_mode: ArtistMode,
    pub volume: u16,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub show_remaining: bool,
    /// How far back the radio's `R` starts a recording, in minutes.
    pub record_back_minutes: u32,
    /// Where radio recordings go; None for the default (see `radio::record`).
    pub record_dir: Option<PathBuf>,
    /// Fade out on pause and stop, in tenths of a second (0 to `MAX_FADE`).
    pub fade_out: u16,
    /// Crossfade between tracks, in tenths of a second (0: off).
    pub crossfade: u16,
    /// Online songs (YouTube's and SoundCloud's) not played in this many
    /// days are deleted from the cache at startup (0: never).
    pub yt_clean_days: u32,
    /// How yt-dlp signs in to list your likes and playlists: a browser's
    /// name or a cookies file (see `online::youtube`). Empty: no profile.
    pub yt_profile: String,
    /// The profiles used before, most recent first (`P` in My YouTube
    /// switches between these and `yt_profile`).
    pub yt_recent: Vec<String>,
    /// A SoundCloud user's name (as in soundcloud.com/<name>), whose likes
    /// and playlists show under Online. Empty: none.
    pub sc_user: String,
    /// The playlist's BPM column (`␣ b`).
    pub bpm_column: bool,
    /// Now Playing shows the lyrics in Up next's place.
    pub lyrics: bool,
    /// The visualizer's look (`␣ v` goes to the next).
    pub visualizer: crate::ui::visualizer::Mode,
    /// Nerd Font, Unicode or ASCII icons.
    pub glyphs: crate::ui::glyphs::Mode,
    /// The language of the app's texts.
    pub language: crate::i18n::Lang,
    /// The equalizer: on or off, its curve, and the preset it came from
    /// (its name; None once a slider moves).
    pub eq_on: bool,
    pub eq_curve: Curve,
    pub eq_preset: Option<String>,
    /// Your own presets, in config.toml's `[eq.presets]`.
    pub eq_presets: Vec<(String, Curve)>,
    /// Larry (in place of missing album art) blinks and smiles while
    /// music plays; off, he just looks.
    pub larry_animation: bool,
    /// The example stations' URLs the station list has had (see
    /// `radio::Stations::load`). `None` from before 0.11.0.
    pub radio_examples: Option<Vec<String>>,
    /// The sidebar's YouTube and SoundCloud playlists are unfolded.
    pub yt_playlists_open: bool,
    pub sc_playlists_open: bool,
    /// Ask GitHub once a day whether there's a newer version (see
    /// `system::update`).
    pub check_updates: bool,
    /// When it last asked (seconds since 1970), the latest version it
    /// heard of, and the last one the status line told about.
    pub update_checked: Option<u64>,
    pub update_latest: Option<String>,
    pub update_told: Option<String>,
}

/// How many earlier YouTube profiles are kept.
pub const RECENT_PROFILES: usize = 5;

/// The choices `-` / `+` step through for `yt_clean_days`.
pub const CLEAN_DAYS: [u32; 9] = [0, 7, 14, 30, 60, 90, 180, 365, 730];

/// Longest fade out and crossfade, in tenths of a second: 5 s.
pub const MAX_FADE: u16 = 50;

/// 0.5 seconds → 5 tenths, rounded and kept within 0..=MAX_FADE.
fn secs_to_tenths(secs: f64) -> Option<u16> {
    secs.is_finite().then(|| (secs * 10.0).round().clamp(0.0, MAX_FADE as f64) as u16)
}

/// "0.5" → 5 tenths (settings.conf wrote them as text).
fn parse_tenths(value: &str) -> Option<u16> {
    secs_to_tenths(value.trim_end_matches('s').trim().parse().ok()?)
}

/// 5 tenths → "0.5".
pub fn tenths(t: u16) -> String {
    format!("{}.{}", t / 10, t % 10)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            music_dirs: vec![library::default_music_dir()],
            theme: 0,
            album_sort: AlbumSort::Title,
            track_sort: TrackSort::Order,
            track_desc: false,
            artist_mode: ArtistMode::AlbumArtist,
            volume: 70,
            shuffle: false,
            repeat: Repeat::Playlist,
            show_remaining: false,
            record_back_minutes: 5,
            record_dir: None,
            fade_out: 5,
            crossfade: 0,
            yt_clean_days: 0,
            yt_profile: String::new(),
            yt_recent: Vec::new(),
            sc_user: String::new(),
            bpm_column: false,
            lyrics: false,
            visualizer: crate::ui::visualizer::Mode::Bars,
            glyphs: crate::ui::glyphs::Mode::Nerd,
            language: crate::i18n::Lang::En,
            eq_on: false,
            eq_curve: Curve::FLAT,
            eq_preset: Some("Flat".into()),
            eq_presets: Vec::new(),
            larry_animation: true,
            radio_examples: None,
            yt_playlists_open: true,
            sc_playlists_open: true,
            check_updates: true,
            update_checked: None,
            update_latest: None,
            update_told: None,
        }
    }
}

// ─────────────────────────── names in the files ───────────────────────────

fn album_sort_name(s: AlbumSort) -> &'static str {
    match s {
        AlbumSort::Title => "title",
        AlbumSort::Year => "year",
    }
}

fn album_sort_parse(s: &str) -> Option<AlbumSort> {
    match s {
        "title" => Some(AlbumSort::Title),
        "year" => Some(AlbumSort::Year),
        _ => None,
    }
}

fn artist_mode_name(m: ArtistMode) -> &'static str {
    match m {
        ArtistMode::AlbumArtist => "album_artist",
        ArtistMode::Artist => "artist",
    }
}

fn artist_mode_parse(s: &str) -> Option<ArtistMode> {
    match s {
        "album_artist" => Some(ArtistMode::AlbumArtist),
        "artist" => Some(ArtistMode::Artist),
        _ => None,
    }
}

fn repeat_name(r: Repeat) -> &'static str {
    match r {
        Repeat::Playlist => "playlist",
        Repeat::Single => "single",
        Repeat::Off => "off",
    }
}

fn repeat_parse(s: &str) -> Option<Repeat> {
    match s {
        "playlist" => Some(Repeat::Playlist),
        "single" => Some(Repeat::Single),
        "off" => Some(Repeat::Off),
        _ => None,
    }
}

// ─────────────────────────────── the files ───────────────────────────────

/// Where the settings live.
#[derive(Clone)]
pub struct Files {
    /// `~/.config/tuinamp/config.toml`.
    pub config: PathBuf,
    /// `~/.local/share/tuinamp/state.toml`, next to the library and the
    /// session.
    pub state: PathBuf,
    /// `~/.config/tuinamp/settings.conf`, from before 0.7.0.
    pub legacy: PathBuf,
}

impl Files {
    pub fn new() -> Self {
        let config_dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("tuinamp");
        let data_dir = library::default_db_path()
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        Self {
            config: config_dir.join("config.toml"),
            state: data_dir.join("state.toml"),
            legacy: config_dir.join("settings.conf"),
        }
    }

    /// The folder config.toml is in (stations.conf and themes go there too).
    pub fn config_dir(&self) -> PathBuf {
        self.config.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf)
    }
}

/// Read the settings. Defaults for whatever is missing or can't be read.
/// The second value is something to tell the user, if anything: the old
/// settings.conf was moved over, or config.toml has an error.
pub fn load(files: &Files) -> (Settings, Option<String>) {
    let mut s = Settings::default();
    let config = fs::read_to_string(&files.config);
    if config.is_err()
        && let Ok(text) = fs::read_to_string(&files.legacy)
    {
        // First start of 0.7.0: move settings.conf over, once.
        let mut s = parse_legacy(&text);
        s.language = crate::i18n::Lang::from_system().unwrap_or(crate::i18n::Lang::En);
        let old = files.legacy.with_extension("conf.old");
        let note = match s.save(files).and_then(|()| fs::rename(&files.legacy, &old)) {
            Ok(()) => t!("Settings moved to {config} and {state}", config = tilde(&files.config), state = tilde(&files.state)),
            Err(e) => t!("Couldn't move settings.conf to config.toml: {e}", e = e),
        };
        return (s, Some(note));
    }
    let mut note = None;
    let mut has_language = false;
    if let Ok(text) = &config {
        if let Err(e) = read_config(text, &mut s) {
            note = Some(t!("{file} has an error, using defaults: {e}", file = tilde(&files.config), e = e));
        }
        has_language = text.parse::<DocumentMut>().is_ok_and(|d| d.contains_key("language"));
    }
    if let Ok(text) = fs::read_to_string(&files.state) {
        // A broken state file isn't worth a message: it's the app's own,
        // and rewritten at the next change.
        let _ = read_state(&text, &mut s);
    }
    // The first start (or a config from before languages): the system's
    // language, kept from now on.
    if !has_language && note.is_none() {
        s.language = crate::i18n::Lang::from_system().unwrap_or(crate::i18n::Lang::En);
        let _ = s.save(files);
    }
    (s, note)
}

impl Settings {
    /// Write both files, each only if its text changed. A config.toml
    /// that isn't valid TOML is moved to config.toml.bad first, so the
    /// hand edits in it aren't lost.
    pub fn save(&self, files: &Files) -> io::Result<()> {
        let old = fs::read_to_string(&files.config).ok();
        let doc = old.as_deref().map(str::parse::<DocumentMut>);
        if let Some(Err(_)) = doc {
            fs::rename(&files.config, files.config.with_extension("toml.bad"))?;
        }
        let doc = doc.and_then(Result::ok);
        let config = config_text(doc, self);
        if old.as_deref() != Some(config.as_str()) {
            write_atomic(&files.config, &config)?;
        }
        let state = state_text(self);
        if fs::read_to_string(&files.state).ok().as_deref() != Some(state.as_str()) {
            write_atomic(&files.state, &state)?;
        }
        Ok(())
    }
}

/// One of your themes was renamed: if config.toml names it (in full,
/// not just part of the name), put the new name there.
pub fn rename_theme(files: &Files, old: &str, new: &str) -> io::Result<()> {
    let Ok(text) = fs::read_to_string(&files.config) else { return Ok(()) };
    let Ok(mut doc) = text.parse::<DocumentMut>() else { return Ok(()) };
    let squash = |s: &str| theme::squash(s);
    if doc.get("theme").and_then(Item::as_str).is_some_and(|t| squash(t) == squash(old)) {
        set(doc.as_table_mut(), "theme", new.into());
        write_atomic(&files.config, &doc.to_string())?;
    }
    Ok(())
}

/// Write to a temp file and rename it over the old one, so a crash
/// mid-write never leaves a half-written file.
fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

// ─────────────────────────────── config.toml ───────────────────────────────

/// A new config.toml, with every setting at its default and a comment
/// on each. `config_text` then puts the actual values in.
fn template() -> String {
    format!(
        "# Tuinamp config. Edit it by hand, or in the app (Space , opens Settings):\n\
         # the app changes only the values you change there, and keeps your comments.\n\
         # A bad value is ignored (that setting keeps its default).\n\
         # Volume, shuffle and the like are kept in state.toml instead.\n\
         \n\
         # The app's language: en, es, de, fr, it or pt.\n\
         language = \"en\"\n\
         # Library folders.\n\
         music_dirs = []\n\
         # Color theme, by name:\n\
         {}\
         theme = \"\"\n\
         # Icons: nerd (Nerd Font glyphs), unicode (symbols most fonts have)\n\
         # or ascii.\n\
         glyphs = \"nerd\"\n\
         # Seconds (0-5, in steps of 0.1): fade out on pause and stop,\n\
         # and crossfade between tracks (0 = off).\n\
         fade_out = 0.5\n\
         crossfade = 0.0\n\
         # Larry, in place of missing album art, blinks and smiles while music\n\
         # plays (false: he keeps still).\n\
         larry_animation = true\n\
         # Once a day, ask GitHub whether there's a newer version, and say so\n\
         # (nothing is downloaded). false: never ask.\n\
         check_updates = true\n\
         \n\
         [radio]\n\
         # R records from this many minutes back (1-{MAX_BACK_MINUTES}), kept in\n\
         # memory while a station plays.\n\
         record_back_minutes = 5\n\
         # Recordings folder. Empty for {}.\n\
         record_dir = \"\"\n\
         \n\
         [youtube]\n\
         # Delete cached songs not played in this many days, at startup\n\
         # (0 = never). They're fetched again if they play.\n\
         clean_days = 0\n\
         # Your sign-in, to list your likes and playlists: a browser you're\n\
         # signed in to YouTube with, or a cookies.txt file. Empty: none.\n\
         # Browsers: {}.\n\
         profile = \"\"\n\
         \n\
         [soundcloud]\n\
         # A SoundCloud user, as in soundcloud.com/<user>: their likes and\n\
         # playlists show under Online. Empty: none.\n\
         user = \"\"\n\
         \n\
         # Keys: change any by its action's name, to a key, a list of them, or\n\
         # \"\" for none. Global ones go in [keys], the others in [keys.playlist],\n\
         # [keys.queue], [keys.radio]... `tuinamp --keys` lists them all.\n\
         # [keys]\n\
         # play_pause = \"c\"\n\
         # next = [\">\", \"Space n\"]\n\
         # [keys.playlist]\n\
         # paste_after = \"p\"\n\
         \n\
         # Your equalizer presets (s in the equalizer saves one): a name, then\n\
         # 11 numbers in dB (-12 to 12): the preamp, then 31 Hz, 62, 125, 250,\n\
         # 500, 1k, 2k, 4k, 8k and 16k. For example:\n\
         #   \"My bass\" = [-6, 7, 6, 5, 3, 1, 0, 0, 0, 0, 0]\n\
         [eq.presets]\n",
        comment_list(&theme::names()),
        tilde(&radio::record::default_dir()),
        crate::online::youtube::BROWSERS.join(", "),
    )
}

/// "a, b, c" as `# ` comment lines no wider than a terminal, ending in ".".
fn comment_list(items: &str) -> String {
    let mut out = String::new();
    let mut line = String::from("#");
    for word in format!("{items}.").split(' ') {
        if line.len() + 1 + word.len() > 76 {
            out += &line;
            out.push('\n');
            line = String::from("#");
        }
        line.push(' ');
        line += word;
    }
    out + &line + "\n"
}

/// The config file's text with `s`'s values: the existing document with
/// only the values that differ changed (each keeping its comments), or
/// the template for a new file.
fn config_text(doc: Option<DocumentMut>, s: &Settings) -> String {
    let mut doc = doc.unwrap_or_else(|| template().parse().expect("the template is valid TOML"));
    let dirs: Array = s.music_dirs.iter().map(|d| tilde(d)).collect();
    let root = doc.as_table_mut();
    set(root, "music_dirs", Value::Array(dirs));
    // "tokyo" for Tokyo Night stays as written.
    let theme_now = root.get("theme").and_then(Item::as_str).and_then(theme::find);
    if theme_now != Some(s.theme) {
        set(root, "theme", theme::get(s.theme).name.as_ref().into());
    }
    set(root, "glyphs", s.glyphs.name().into());
    set(root, "language", s.language.code().into());
    set(root, "fade_out", (s.fade_out as f64 / 10.0).into());
    set(root, "crossfade", (s.crossfade as f64 / 10.0).into());
    set(root, "larry_animation", s.larry_animation.into());
    set(root, "check_updates", s.check_updates.into());
    let record_dir = s.record_dir.as_deref().map(tilde).unwrap_or_default();
    let radio = table(&mut doc, "radio");
    set(radio, "record_back_minutes", (s.record_back_minutes as i64).into());
    set(radio, "record_dir", record_dir.into());
    let youtube = table(&mut doc, "youtube");
    set(youtube, "clean_days", (s.yt_clean_days as i64).into());
    set(youtube, "profile", s.yt_profile.as_str().into());
    let soundcloud = table(&mut doc, "soundcloud");
    set(soundcloud, "user", s.sc_user.as_str().into());
    let eq = table(&mut doc, "eq");
    if !eq.get("presets").is_some_and(Item::is_table_like) {
        eq.insert("presets", toml_edit::table());
    }
    let presets = eq.get_mut("presets").and_then(Item::as_table_like_mut).expect("just made sure it's a table");
    let gone: Vec<String> = presets
        .iter()
        .map(|(k, _)| k.to_string())
        .filter(|k| !s.eq_presets.iter().any(|(name, _)| name == k))
        .collect();
    for k in gone {
        presets.remove(&k);
    }
    for (name, curve) in &s.eq_presets {
        set(presets, name, Value::Array(curve_array(curve)));
    }
    doc.to_string()
}

/// A curve as the 11 numbers it's written as, whole where they are.
fn curve_array(c: &Curve) -> Array {
    c.values()
        .iter()
        .map(|&v| {
            let v = (v as f64 * 10.0).round() / 10.0;
            if v.fract() == 0.0 { Value::from(v as i64) } else { Value::from(v) }
        })
        .collect()
}

/// A curve from the 11 numbers it's written as.
fn curve_of(v: Option<&Item>) -> Option<Curve> {
    let values: Option<Vec<f32>> = v
        .and_then(Item::as_array)?
        .iter()
        .map(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).map(|f| f as f32))
        .collect();
    Curve::from_values(&values?)
}

/// The table `[name]`, made if the file doesn't have it.
fn table<'a>(doc: &'a mut DocumentMut, name: &str) -> &'a mut dyn TableLike {
    if !doc.get(name).is_some_and(Item::is_table_like) {
        doc[name] = toml_edit::table();
    }
    doc[name].as_table_like_mut().expect("just made sure it's a table")
}

/// Put `new` under `key`, unless it already holds the same value (then
/// it stays exactly as written). A changed value keeps its comments.
fn set(t: &mut dyn TableLike, key: &str, mut new: Value) {
    match t.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) if same(old, &new) => {}
        Some(old) => {
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        None => {
            t.insert(key, Item::Value(new));
        }
    }
}

/// Same value, however it's written: `2` and `2.0` are the same number,
/// and an array spread over several lines the same as on one.
fn same(a: &Value, b: &Value) -> bool {
    let num = |v: &Value| v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
    match (a, b) {
        (Value::String(x), Value::String(y)) => x.value() == y.value(),
        (Value::Boolean(x), Value::Boolean(y)) => x.value() == y.value(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(x, y)| same(x, y))
        }
        _ => matches!((num(a), num(b)), (Some(x), Some(y)) if x == y),
    }
}

/// A number, integer or not.
fn number(v: Option<&Item>) -> Option<f64> {
    v.and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
}

/// A whole number that fits a u32.
fn whole(v: Option<&Item>) -> Option<u32> {
    v.and_then(Item::as_integer).and_then(|i| u32::try_from(i).ok())
}

/// Fill `s` from config.toml's text. Err only if it isn't TOML at all.
fn read_config(text: &str, s: &mut Settings) -> Result<(), String> {
    let doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in doc.get("music_dirs").and_then(Item::as_array).into_iter().flatten() {
        if let Some(d) = dir.as_str().filter(|d| !d.trim().is_empty()) {
            let d = expand(d);
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
    }
    if !dirs.is_empty() {
        s.music_dirs = dirs;
    }
    if let Some(i) = doc.get("theme").and_then(Item::as_str).and_then(theme::find) {
        s.theme = i;
    }
    if let Some(l) = doc.get("language").and_then(Item::as_str).and_then(crate::i18n::Lang::parse) {
        s.language = l;
    }
    if let Some(g) = doc.get("glyphs").and_then(Item::as_str).and_then(crate::ui::glyphs::Mode::parse) {
        s.glyphs = g;
    }
    if let Some(t) = number(doc.get("fade_out")).and_then(secs_to_tenths) {
        s.fade_out = t;
    }
    if let Some(t) = number(doc.get("crossfade")).and_then(secs_to_tenths) {
        s.crossfade = t;
    }
    if let Some(b) = doc.get("larry_animation").and_then(Item::as_bool) {
        s.larry_animation = b;
    }
    if let Some(b) = doc.get("check_updates").and_then(Item::as_bool) {
        s.check_updates = b;
    }
    if let Some(radio) = doc.get("radio").and_then(Item::as_table_like) {
        if let Some(m) = whole(radio.get("record_back_minutes")) {
            s.record_back_minutes = m.clamp(1, MAX_BACK_MINUTES);
        }
        if let Some(d) = radio.get("record_dir").and_then(Item::as_str) {
            s.record_dir = (!d.trim().is_empty()).then(|| expand(d));
        }
    }
    if let Some(yt) = doc.get("youtube").and_then(Item::as_table_like) {
        if let Some(d) = whole(yt.get("clean_days")) {
            s.yt_clean_days = d;
        }
        if let Some(p) = yt.get("profile").and_then(Item::as_str) {
            s.yt_profile = p.trim().to_string();
        }
    }
    if let Some(user) = doc.get("soundcloud").and_then(|sc| sc.get("user")).and_then(Item::as_str) {
        s.sc_user = crate::online::soundcloud::check_user(user).unwrap_or_default();
    }
    let presets = doc.get("eq").and_then(Item::as_table_like).and_then(|eq| eq.get("presets"));
    for (name, value) in presets.and_then(Item::as_table_like).into_iter().flat_map(|t| t.iter()) {
        let name = name.trim();
        if let Some(curve) = curve_of(Some(value))
            && !name.is_empty()
            && !s.eq_presets.iter().any(|(n, _)| n == name)
        {
            s.eq_presets.push((name.to_string(), curve));
        }
    }
    Ok(())
}

// ─────────────────────────────── state.toml ───────────────────────────────

fn state_text(s: &Settings) -> String {
    let mut doc = DocumentMut::new();
    doc.decor_mut().set_prefix(
        "# Kept by Tuinamp as you use it: rewritten whenever one of these changes.\n\
         # Your own settings are in config.toml.\n",
    );
    doc["volume"] = toml_edit::value(s.volume as i64);
    doc["shuffle"] = toml_edit::value(s.shuffle);
    doc["repeat"] = toml_edit::value(repeat_name(s.repeat));
    doc["show_remaining"] = toml_edit::value(s.show_remaining);
    doc["visualizer"] = toml_edit::value(s.visualizer.name());
    doc["bpm_column"] = toml_edit::value(s.bpm_column);
    doc["lyrics"] = toml_edit::value(s.lyrics);
    doc["album_sort"] = toml_edit::value(album_sort_name(s.album_sort));
    doc["track_sort"] = toml_edit::value(s.track_sort.name());
    doc["track_desc"] = toml_edit::value(s.track_desc);
    doc["artist_mode"] = toml_edit::value(artist_mode_name(s.artist_mode));
    doc["youtube_playlists_open"] = toml_edit::value(s.yt_playlists_open);
    doc["soundcloud_playlists_open"] = toml_edit::value(s.sc_playlists_open);
    let recent: Array = s.yt_recent.iter().map(String::as_str).collect();
    doc["youtube_recent"] = toml_edit::value(recent);
    let mut eq = toml_edit::Table::new();
    eq["on"] = toml_edit::value(s.eq_on);
    eq["preset"] = toml_edit::value(s.eq_preset.as_deref().unwrap_or(""));
    eq["curve"] = toml_edit::value(curve_array(&s.eq_curve));
    doc["eq"] = Item::Table(eq);
    if let Some(urls) = &s.radio_examples {
        let urls: Array = urls.iter().map(String::as_str).collect();
        doc["radio_examples"] = toml_edit::value(urls);
        doc["radio_examples"].as_value_mut().unwrap().decor_mut().set_suffix(
            "  # example stations already added to the list, so deleted ones stay deleted",
        );
    }
    if let Some(at) = s.update_checked {
        let mut update = toml_edit::Table::new();
        update["checked"] = toml_edit::value(i64::try_from(at).unwrap_or(i64::MAX));
        update["latest"] = toml_edit::value(s.update_latest.as_deref().unwrap_or(""));
        update["told"] = toml_edit::value(s.update_told.as_deref().unwrap_or(""));
        update.decor_mut().set_prefix("\n# The check for a newer version: when, what it found, what was said.\n");
        doc["update"] = Item::Table(update);
    }
    doc.to_string()
}

fn read_state(text: &str, s: &mut Settings) -> Result<(), toml_edit::TomlError> {
    let doc: DocumentMut = text.parse()?;
    let str_of = |key| doc.get(key).and_then(Item::as_str);
    let bool_of = |key| doc.get(key).and_then(Item::as_bool);
    if let Some(v) = whole(doc.get("volume")) {
        s.volume = v.min(100) as u16;
    }
    s.shuffle = bool_of("shuffle").unwrap_or(s.shuffle);
    s.repeat = str_of("repeat").and_then(repeat_parse).unwrap_or(s.repeat);
    s.show_remaining = bool_of("show_remaining").unwrap_or(s.show_remaining);
    s.visualizer = str_of("visualizer").and_then(crate::ui::visualizer::Mode::parse).unwrap_or(s.visualizer);
    s.bpm_column = bool_of("bpm_column").unwrap_or(s.bpm_column);
    s.lyrics = bool_of("lyrics").unwrap_or(s.lyrics);
    s.album_sort = str_of("album_sort").and_then(album_sort_parse).unwrap_or(s.album_sort);
    s.track_sort = str_of("track_sort").and_then(TrackSort::parse).unwrap_or(s.track_sort);
    s.track_desc = bool_of("track_desc").unwrap_or(s.track_desc);
    s.artist_mode = str_of("artist_mode").and_then(artist_mode_parse).unwrap_or(s.artist_mode);
    s.yt_playlists_open = bool_of("youtube_playlists_open").unwrap_or(s.yt_playlists_open);
    s.sc_playlists_open = bool_of("soundcloud_playlists_open").unwrap_or(s.sc_playlists_open);
    for p in doc.get("youtube_recent").and_then(Item::as_array).into_iter().flatten() {
        if let Some(p) = p.as_str().filter(|p| !p.is_empty())
            && !s.yt_recent.iter().any(|r| r == p)
            && s.yt_recent.len() < RECENT_PROFILES
        {
            s.yt_recent.push(p.to_string());
        }
    }
    if let Some(urls) = doc.get("radio_examples").and_then(Item::as_array) {
        s.radio_examples = Some(urls.iter().filter_map(|u| u.as_str()).map(String::from).collect());
    }
    if let Some(update) = doc.get("update").and_then(Item::as_table_like) {
        s.update_checked = update.get("checked").and_then(Item::as_integer).and_then(|i| u64::try_from(i).ok());
        let text = |key| update.get(key).and_then(Item::as_str).filter(|v| !v.is_empty()).map(String::from);
        s.update_latest = text("latest");
        s.update_told = text("told");
    }
    if let Some(eq) = doc.get("eq").and_then(Item::as_table_like) {
        s.eq_on = eq.get("on").and_then(Item::as_bool).unwrap_or(s.eq_on);
        if let Some(c) = curve_of(eq.get("curve")) {
            s.eq_curve = c;
            s.eq_preset = None;
        }
        if let Some(p) = eq.get("preset").and_then(Item::as_str) {
            s.eq_preset = (!p.is_empty()).then(|| p.to_string());
        }
    }
    Ok(())
}

// ───────────────────────── settings.conf (before 0.7.0) ─────────────────────────

/// Read the old `key = value` settings.conf.
fn parse_legacy(text: &str) -> Settings {
    let mut s = Settings::default();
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
            "album_sort" => s.album_sort = album_sort_parse(value).unwrap_or(s.album_sort),
            "artist_mode" => s.artist_mode = artist_mode_parse(value).unwrap_or(s.artist_mode),
            "volume" => s.volume = value.parse::<u16>().map_or(s.volume, |v| v.min(100)),
            "shuffle" => s.shuffle = value.parse().unwrap_or(s.shuffle),
            "repeat" => s.repeat = repeat_parse(value).unwrap_or(s.repeat),
            "show_remaining" => s.show_remaining = value.parse().unwrap_or(s.show_remaining),
            "record_back_minutes" => {
                s.record_back_minutes = value
                    .parse::<u32>()
                    .map_or(s.record_back_minutes, |m| m.clamp(1, MAX_BACK_MINUTES))
            }
            "fade_out" => s.fade_out = parse_tenths(value).unwrap_or(s.fade_out),
            "crossfade" => s.crossfade = parse_tenths(value).unwrap_or(s.crossfade),
            "youtube_clean_days" => s.yt_clean_days = value.parse().unwrap_or(s.yt_clean_days),
            "youtube_profile" => s.yt_profile = value.to_string(),
            "visualizer" => s.visualizer = crate::ui::visualizer::Mode::parse(value).unwrap_or(s.visualizer),
            "youtube_recent_profile" if !value.is_empty() => {
                if !s.yt_recent.iter().any(|p| p == value) && s.yt_recent.len() < RECENT_PROFILES {
                    s.yt_recent.push(value.to_string());
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Settings {
        Settings {
            music_dirs: vec![PathBuf::from("/music/a"), PathBuf::from("/mnt/b c")],
            theme: theme::THEMES.len() - 1,
            album_sort: AlbumSort::Year,
            track_sort: TrackSort::SampleRate,
            track_desc: true,
            artist_mode: ArtistMode::Artist,
            volume: 35,
            shuffle: true,
            repeat: Repeat::Off,
            show_remaining: true,
            record_back_minutes: 12,
            record_dir: Some(PathBuf::from("/tmp/rec")),
            fade_out: 0,
            crossfade: 37,
            yt_clean_days: 90,
            yt_profile: "chrome:Profile 1".into(),
            yt_recent: vec!["firefox:/home/me/.mozilla/firefox/x.default".into(), "/home/me/cookies.txt".into()],
            sc_user: "hephestosmusic".into(),
            bpm_column: true,
            lyrics: true,
            visualizer: crate::ui::visualizer::Mode::Scope,
            glyphs: crate::ui::glyphs::Mode::Ascii,
            language: crate::i18n::Lang::Pt,
            eq_on: true,
            eq_curve: Curve { preamp: -3.5, bands: [6.0, 5.0, 3.0, 0.0, 0.0, -2.0, -2.0, 0.0, 3.0, 12.0] },
            eq_preset: None,
            eq_presets: vec![
                ("My bass".into(), Curve { preamp: -6.0, bands: [7.0, 6.0, 5.0, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0] }),
                ("Night \"quiet\"".into(), Curve { preamp: 0.0, bands: [-4.0, -3.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.5, -2.0, -3.0] }),
            ],
            larry_animation: false,
            radio_examples: Some(vec!["https://a.example/live".into(), "http://b.example/x.m3u8".into()]),
            yt_playlists_open: false,
            sc_playlists_open: false,
            check_updates: false,
            update_checked: Some(1_765_500_000),
            update_latest: Some("1.2.0".into()),
            update_told: Some("1.1.0".into()),
        }
    }

    /// Both files' text, read back.
    fn round(s: &Settings, config: Option<&str>) -> (Settings, String) {
        let config = config_text(config.map(|c| c.parse().unwrap()), s);
        let mut back = Settings::default();
        read_config(&config, &mut back).unwrap();
        read_state(&state_text(s), &mut back).unwrap();
        (back, config)
    }

    /// A folder of its own under the system temp dir, emptied first.
    fn temp_files(name: &str) -> Files {
        let dir = std::env::temp_dir().join(format!("tuinamp-settings-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Files {
            config: dir.join("config.toml"),
            state: dir.join("data/state.toml"),
            legacy: dir.join("settings.conf"),
        }
    }

    #[test]
    fn round_trip() {
        let s = sample();
        assert!(round(&s, None).0 == s);
        let d = Settings::default();
        assert!(round(&d, None).0 == d);
    }

    #[test]
    fn saving_keeps_comments_and_unchanged_values() {
        let mine = "# my comment\nmusic_dirs = [\n  \"/music/a\",\n  \"/mnt/b c\",\n]\n\
                    theme = \"synthwave\" # short name\nfade_out = 0 # silence\n";
        let (back, text) = round(&sample(), Some(mine));
        assert!(back == sample());
        assert!(text.starts_with("# my comment\nmusic_dirs = [\n  \"/music/a\",\n"), "{text}");
        // Same theme by a shorter name: left as written.
        assert!(text.contains("theme = \"synthwave\" # short name"), "{text}");
        assert!(text.contains("fade_out = 0 # silence"), "{text}");
        // A changed value keeps its comment.
        let mut s = sample();
        s.fade_out = 12;
        let (_, text) = round(&s, Some(mine));
        assert!(text.contains("fade_out = 1.2 # silence"), "{text}");
    }

    #[test]
    fn bad_values_keep_defaults() {
        let mut s = Settings::default();
        read_config(
            "theme = \"nope\"\nfade_out = \"loud\"\nmusic_dirs = 3\n[radio]\nrecord_back_minutes = -4\n",
            &mut s,
        )
        .unwrap();
        read_state("volume = \"loud\"\nrepeat = \"single\"\nshuffle = 1\n", &mut s).unwrap();
        assert!(s.theme == 0 && s.volume == 70 && s.fade_out == 5 && !s.shuffle);
        assert!(s.repeat == Repeat::Single && s.record_back_minutes == 5);
        assert!(s.music_dirs == vec![library::default_music_dir()]);
        assert!(read_config("theme = = 3", &mut s).is_err());
    }

    #[test]
    fn fades_in_tenths() {
        let mut s = Settings::default();
        read_config("fade_out = 1.25\ncrossfade = 9\n", &mut s).unwrap();
        assert!(s.fade_out == 13 && s.crossfade == MAX_FADE);
        let s = parse_legacy("fade_out = -1\ncrossfade = nope\n");
        assert!(s.fade_out == 0 && s.crossfade == 0);
        assert_eq!(tenths(5), "0.5");
        assert_eq!(tenths(50), "5.0");
    }

    #[test]
    fn music_dirs_skip_duplicates() {
        let mut s = Settings::default();
        read_config("music_dirs = [\"/a\", \"/b\", \"/a\", \"\"]\n", &mut s).unwrap();
        assert!(s.music_dirs == vec![PathBuf::from("/a"), PathBuf::from("/b")]);
        let s = parse_legacy("music_dir = /a\nmusic_dir = /b\nmusic_dir = /a\nmusic_dir =\n");
        assert!(s.music_dirs == vec![PathBuf::from("/a"), PathBuf::from("/b")]);
    }

    #[test]
    fn settings_conf_moves_over() {
        let f = temp_files("migrate");
        fs::write(
            &f.legacy,
            "music_dir = /m/one\nmusic_dir = /m/two\ntheme = Dracula\nvolume = 42\n\
             repeat = single\nfade_out = 1.5\nyoutube_recent_profile = firefox\n",
        )
        .unwrap();
        let (s, note) = load(&f);
        assert!(note.is_some_and(|n| n.contains("config.toml")));
        assert!(!f.legacy.exists() && f.legacy.with_extension("conf.old").exists());
        assert!(f.config.exists() && f.state.exists());
        // And it reads back the same from the new files.
        let (again, note) = load(&f);
        assert!(note.is_none() && again == s);
        assert!(s.music_dirs == vec![PathBuf::from("/m/one"), PathBuf::from("/m/two")]);
        assert!(theme::get(s.theme).name == "Dracula" && s.volume == 42 && s.fade_out == 15);
        assert!(s.repeat == Repeat::Single && s.yt_recent == ["firefox"]);
    }

    #[test]
    fn state_changes_leave_config_alone() {
        let f = temp_files("state");
        let mut s = sample();
        s.save(&f).unwrap();
        fs::write(&f.config, fs::read_to_string(&f.config).unwrap() + "# mine\n").unwrap();
        s.volume = 99;
        s.save(&f).unwrap();
        assert!(fs::read_to_string(&f.config).unwrap().ends_with("# mine\n"));
        assert!(load(&f).0 == s);
    }

    #[test]
    fn a_broken_config_is_kept_aside() {
        let f = temp_files("broken");
        fs::write(&f.config, "theme = = oops\n").unwrap();
        let (s, note) = load(&f);
        assert!(note.is_some_and(|n| n.contains("has an error")));
        s.save(&f).unwrap();
        assert!(fs::read_to_string(f.config.with_extension("toml.bad")).unwrap() == "theme = = oops\n");
        assert!(load(&f).1.is_none());
    }
}
