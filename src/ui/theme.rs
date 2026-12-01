//! Color themes: the TUI version of Winamp skins.
//!
//! The drawing code never names a color directly ("cyan"). It asks the theme
//! for a *role* ("accent", "dim", "search"), so a new theme is just a new
//! row of colors.
//!
//! Besides the built-in `THEMES` there are your own, made in Settings →
//! Theme and kept one per file in `~/.config/tuinamp/themes/` (see
//! `user`). Every theme is known by its index: the built-ins first, then
//! yours sorted by name. `get(i)` gives one.

use std::{
    borrow::Cow,
    fs,
    path::{Path, PathBuf},
    sync::RwLock,
};

use ratatui::style::Color;

#[derive(Clone)]
pub struct Theme {
    pub name: Cow<'static, str>,
    /// The ten colors it was made from (see `palette`), to copy or edit
    /// it. None for Terminal, which uses the terminal's own colors.
    pub colors: Option<[u32; 10]>,
    /// The file of one of your own themes; None for a built-in one.
    pub file: Option<PathBuf>,
    /// A light background (dark text). `T` stays within light or dark
    /// themes, so cycling never flashes from one to the other.
    pub light: bool,
    /// Background of the panels. `Color::Reset` keeps the terminal's own.
    pub bg: Color,
    /// Panels without borders: the screen behind them is `base`, a bit
    /// darker than `bg`, and shows in the one-cell gap between panels.
    /// None (the Terminal theme, whose colors can't be mixed) keeps the
    /// rounded borders.
    pub base: Option<Color>,
    /// Background of the panel with focus, a step from `bg` toward
    /// `surface`, and of dialogs, a step further.
    pub panel_focus: Color,
    pub overlay: Color,
    /// Subtle highlight: the playing row, unfocused selections, buttons.
    pub surface: Color,
    /// Background of every other row in lists, so long lists are easier to
    /// follow across. Fainter than `surface`, so selections still stand out.
    pub stripe: Color,
    /// Normal text.
    pub fg: Color,
    /// Secondary text (artist column, inactive tabs).
    pub muted: Color,
    /// Faint text: hints, years, track numbers.
    pub dim: Color,
    /// Borders of panels that don't have focus.
    pub border: Color,
    /// Focus, active tab, NORMAL badge, primary button.
    pub accent: Color,
    /// Text drawn on top of an `accent` (or `search`) background.
    pub on_accent: Color,
    /// SEARCH mode: border, badge and prompt while typing after `/`.
    pub search: Color,
    /// The track that's playing.
    pub playing: Color,
    /// The volume bar and the spectrum visualizer.
    pub volume: Color,
    /// Titles of the panes inside the panels (Album Artist, Album,
    /// Tracks, Stations, On air). The palette's 1st accent, like `accent`.
    pub title: Color,
    /// The played part of the seek bar and waveform. The palette's 3rd
    /// accent, like `playing`.
    pub seek: Color,
}

/// `hex(0x89b4fa)` → `Color::Rgb(0x89, 0xb4, 0xfa)`. A `const fn`, so the
/// themes below can be compile-time constants.
pub const fn hex(c: u32) -> Color {
    Color::Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Mix two hex colors: `pct` = 0 gives `a`, 100 gives `b`.
const fn blend(a: u32, b: u32, pct: u32) -> u32 {
    let mut out = 0;
    let mut shift = 0;
    while shift < 24 {
        let x = (a >> shift) & 0xff;
        let y = (b >> shift) & 0xff;
        out |= ((x * (100 - pct) + y * pct) / 100) << shift;
        shift += 8;
    }
    out
}

/// Is this background light? Perceived brightness (the eye sees green as
/// much brighter than blue), 0-255, against the middle.
const fn is_light(bg: u32) -> bool {
    let (r, g, b) = ((bg >> 16) & 0xff, (bg >> 8) & 0xff, bg & 0xff);
    (r * 299 + g * 587 + b * 114) / 1000 > 128
}

/// Build a theme from 10 hex colors, in this order:
/// bg, surface, fg, muted, dim, border, accent, search, playing, volume.
/// The last four are the accents, in the order Settings → Theme shows them:
/// 1st focus, selection and pane titles, 2nd search, 3rd the playing
/// track and the seek bar, 4th volume and the visualizer.
/// Text on accent backgrounds uses `bg`, which works for dark and light themes.
const fn palette(name: &'static str, c: [u32; 10]) -> Theme {
    from_colors(Cow::Borrowed(name), c)
}

const fn from_colors(name: Cow<'static, str>, c: [u32; 10]) -> Theme {
    Theme {
        name,
        colors: Some(c),
        file: None,
        light: is_light(c[0]),
        bg: hex(c[0]),
        // Dark themes darken a third toward black; light ones, whose bg is
        // near white, a tenth.
        base: Some(hex(blend(c[0], 0x000000, if is_light(c[0]) { 10 } else { 35 }))),
        panel_focus: hex(blend(c[0], c[1], 18)),
        overlay: hex(blend(c[0], c[1], 30)),
        surface: hex(c[1]),
        // A step from bg toward surface, so stripes are subtle.
        stripe: hex(blend(c[0], c[1], 40)),
        fg: hex(c[2]),
        muted: hex(c[3]),
        dim: hex(c[4]),
        border: hex(c[5]),
        accent: hex(c[6]),
        on_accent: hex(c[0]),
        search: hex(c[7]),
        playing: hex(c[8]),
        volume: hex(c[9]),
        title: hex(c[6]),
        seek: hex(c[8]),
    }
}

/// Uses the terminal's own 16-color palette, so it follows whatever theme
/// your terminal already has.
const TERMINAL: Theme = Theme {
    name: Cow::Borrowed("Terminal"),
    colors: None,
    file: None,
    // Unknown, really; most terminals are dark.
    light: false,
    bg: Color::Reset,
    base: None,
    panel_focus: Color::Reset,
    overlay: Color::Reset,
    surface: Color::Rgb(45, 45, 60),
    // We don't know the terminal's background, so assume a dark one.
    stripe: Color::Rgb(28, 28, 36),
    fg: Color::Reset,
    muted: Color::Gray,
    dim: Color::DarkGray,
    border: Color::Gray,
    accent: Color::Cyan,
    on_accent: Color::Black,
    search: Color::Yellow,
    playing: Color::Cyan,
    volume: Color::Yellow,
    title: Color::Cyan,
    seek: Color::Cyan,
};

#[rustfmt::skip]
pub const THEMES: &[Theme] = &[
    TERMINAL,

    // TUInamp's own: green segments on a dark glass, like the display of
    // an old hardware player, with amber for search like a warning light.
    //  roles:  bg       surface  fg       muted    dim      border   accent   search   playing  volume
    palette("Green LCD",
            [0x0a100b, 0x17281b, 0x8fe39a, 0x62b06f, 0x3e6e47, 0x2a4a30, 0x39ff6a, 0xffb347, 0xb4ff9a, 0x39ff6a]),

    // https://catppuccin.com/palette
    //  roles:  bg       surface0 text     subtext0 overlay0 surface2 blue     peach    green    yellow
    palette("Catppuccin Mocha",
            [0x1e1e2e, 0x313244, 0xcdd6f4, 0xa6adc8, 0x6c7086, 0x585b70, 0x89b4fa, 0xfab387, 0xa6e3a1, 0xf9e2af]),
    palette("Catppuccin Macchiato",
            [0x24273a, 0x363a4f, 0xcad3f5, 0xa5adcb, 0x6e738d, 0x5b6078, 0x8aadf4, 0xf5a97f, 0xa6da95, 0xeed49f]),
    palette("Catppuccin Frappé",
            [0x303446, 0x414559, 0xc6d0f5, 0xa5adce, 0x737994, 0x626880, 0x8caaee, 0xef9f76, 0xa6d189, 0xe5c890]),
    palette("Catppuccin Latte", // light
            [0xeff1f5, 0xccd0da, 0x4c4f69, 0x6c6f85, 0x9ca0b0, 0xacb0be, 0x1e66f5, 0xfe640b, 0x40a02b, 0xdf8e1d]),

    // https://github.com/folke/tokyonight.nvim
    //  roles:  bg       bg_hl    fg       fg_dark  comment  gutter   blue     orange   green    yellow
    palette("Tokyo Night",
            [0x1a1b26, 0x292e42, 0xc0caf5, 0xa9b1d6, 0x565f89, 0x3b4261, 0x7aa2f7, 0xff9e64, 0x9ece6a, 0xe0af68]),
    palette("Tokyo Night Storm",
            [0x24283b, 0x292e42, 0xc0caf5, 0xa9b1d6, 0x565f89, 0x3b4261, 0x7aa2f7, 0xff9e64, 0x9ece6a, 0xe0af68]),
    palette("Tokyo Night Moon",
            [0x222436, 0x2f334d, 0xc8d3f5, 0x828bb8, 0x636da6, 0x3b4261, 0x82aaff, 0xff966c, 0xc3e88d, 0xffc777]),
    palette("Tokyo Night Day", // light
            [0xe1e2e7, 0xc4c8da, 0x3760bf, 0x6172b0, 0x848cb5, 0xa8aecb, 0x2e7de9, 0xb15c00, 0x587539, 0x8c6c3e]),

    // https://github.com/EdenEast/nightfox.nvim
    //  roles:  bg1      sel0     fg1      fg2      comment  bg4      blue     orange   green    yellow
    palette("Nightfox",
            [0x192330, 0x2b3b51, 0xcdcecf, 0xaeafb0, 0x738091, 0x39506d, 0x719cd6, 0xf4a261, 0x81b29a, 0xdbc074]),
    palette("Duskfox",
            [0x232136, 0x433c59, 0xe0def4, 0xcdcbe0, 0x817c9c, 0x4b4673, 0x569fba, 0xea9a97, 0xa3be8c, 0xf6c177]),
    palette("Nordfox",
            [0x2e3440, 0x3e4a5b, 0xcdcecf, 0xabb1bb, 0x60728a, 0x5a657d, 0x81a1c1, 0xc9826b, 0xa3be8c, 0xebcb8b]),
    palette("Terafox",
            [0x152528, 0x293e40, 0xe6eaea, 0xcbd9d8, 0x6d7f8b, 0x2d4f56, 0x5a93aa, 0xff8349, 0x7aa4a1, 0xfda47f]),
    // Carbonfox's "orange" is teal, so search uses its pink instead.
    palette("Carbonfox",
            [0x161616, 0x2a2a2a, 0xf2f4f8, 0xb6b8bb, 0x6e6f70, 0x535353, 0x78a9ff, 0xff7eb6, 0x25be6a, 0x08bdba]),
    palette("Dayfox", // light
            [0xf6f2ee, 0xe7d2be, 0x3d2b5a, 0x643f61, 0x837a72, 0xaab0ad, 0x2848a9, 0x955f61, 0x396847, 0xac5402]),
    palette("Dawnfox", // light
            [0xfaf4ed, 0xd0d8d8, 0x575279, 0x625c87, 0x9893a5, 0xbdbfc9, 0x286983, 0xd7827e, 0x618774, 0xea9d34]),

    // https://github.com/navarasu/onedark.nvim (Atom's One Dark)
    palette("OneDark",
            [0x282c34, 0x3e4452, 0xabb2bf, 0x848b98, 0x5c6370, 0x4b5263, 0x61afef, 0xe5c07b, 0x98c379, 0xd19a66]),

    // https://github.com/morhetz/gruvbox (dark, medium contrast)
    //  roles:  bg0      bg1      fg       fg3      gray     bg3      yellow   orange   green    aqua
    palette("Gruvbox Dark",
            [0x282828, 0x3c3836, 0xebdbb2, 0xbdae93, 0x928374, 0x665c54, 0xfabd2f, 0xfe8019, 0xb8bb26, 0x8ec07c]),

    // https://draculatheme.com/contribute (the spec palette). Dracula has
    // no in-between text color, so muted is mixed from fg and comment.
    //  roles:  bg       cur.line fg       muted                       comment  border                      purple   orange   green    pink
    palette("Dracula",
            [0x282a36, 0x44475a, 0xf8f8f2, blend(0xf8f8f2, 0x6272a4, 45), 0x6272a4, blend(0x44475a, 0x6272a4, 50), 0xbd93f9, 0xffb86c, 0x50fa7b, 0xff79c6]),

    // https://github.com/ayu-theme/ayu-colors
    //  roles:  bg       select   fg       muted                       comment  gutter   accent   keyword  string   tag
    palette("Ayu Dark",
            [0x0a0e14, 0x273747, 0xb3b1ad, blend(0xb3b1ad, 0x626a73, 45), 0x626a73, 0x3d424d, 0xe6b450, 0xff8f40, 0xc2d94c, 0x39bae6]),
    palette("Ayu Mirage",
            [0x1f2430, 0x34455a, 0xcbccc6, blend(0xcbccc6, 0x707a8c, 45), 0x5c6773, 0x3d4752, 0xffcc66, 0xffa759, 0xbae67e, 0x5ccfe6]),

    // https://github.com/robb0wen/synthwave-vscode
    //  roles:  bg       line     fg       muted                       comment  border   pink     yellow   green    cyan
    palette("Synthwave '84",
            [0x262335, 0x34294f, 0xf0eff1, blend(0xf0eff1, 0x848bbd, 45), 0x848bbd, 0x495495, 0xff7edb, 0xfede5d, 0x72f1b8, 0x36f9f6]),
];

/// The names of the ten colors, in `palette` order, as written in a
/// theme file.
pub const ROLES: [&str; 10] = ["bg", "surface", "fg", "muted", "dim", "border", "accent", "search", "playing", "volume"];

/// What a new theme starts from: neutral grays with a blue accent.
pub const NEW_COLORS: [u32; 10] =
    [0x1c1c22, 0x2e2e38, 0xd8d8e0, 0xa0a0ac, 0x6c6c78, 0x4a4a56, 0x6ea8ff, 0xffb060, 0x8cd88c, 0xe8c870];

/// Your own themes, sorted by name. Leaked, so `get` can hand out
/// `'static` borrows like it does for the built-ins: themes are small,
/// and only saving one in the editor makes new ones.
#[cfg(not(test))]
static USER: RwLock<Vec<&'static Theme>> = RwLock::new(Vec::new());

/// `USER`. In tests, one list per test thread instead: tests run in
/// parallel, and one loading themes mustn't change what another sees
/// (`next_alike` wrapping into them, say).
fn user() -> &'static RwLock<Vec<&'static Theme>> {
    #[cfg(not(test))]
    return &USER;
    #[cfg(test)]
    {
        thread_local!(static USER: &'static RwLock<Vec<&'static Theme>> = Box::leak(Box::default()));
        USER.with(|u| *u)
    }
}

/// How many themes there are, built-in and yours.
pub fn count() -> usize {
    THEMES.len() + user().read().map_or(0, |u| u.len())
}

/// Theme `i`: built-in, then yours. Out of range gives the first one.
pub fn get(i: usize) -> &'static Theme {
    if let Some(t) = THEMES.get(i) {
        return t;
    }
    user().read().ok().and_then(|u| u.get(i - THEMES.len()).copied()).unwrap_or(&THEMES[0])
}

/// Every theme, in index order.
pub fn all() -> Vec<&'static Theme> {
    THEMES.iter().chain(user().read().map(|u| u.clone()).unwrap_or_default()).collect()
}

/// Find a theme by name, ignoring case, accents, spaces and dashes:
/// "tokyo-night-storm", "Tokyo Night Storm" and "catppuccin-frappe" all match.
/// Part of a name works too, first match wins: "catppuccin" → Catppuccin Mocha,
/// "tokyo" → Tokyo Night, "frappe" → Catppuccin Frappé.
pub fn find(name: &str) -> Option<usize> {
    let want = squash(name);
    if want.is_empty() {
        return None;
    }
    let names: Vec<String> = all().iter().map(|t| squash(&t.name)).collect();
    names
        .iter()
        .position(|n| *n == want)
        .or_else(|| names.iter().position(|n| n.starts_with(&want)))
        .or_else(|| names.iter().position(|n| n.contains(&want)))
}

/// A name as `find` compares it.
pub fn squash(s: &str) -> String {
    deunicode::deunicode(s).to_lowercase().replace([' ', '-', '_', '\''], "")
}

/// The theme with exactly this name (as `find` compares names, but not
/// just part of it), to keep two themes from sharing one.
pub fn named(name: &str) -> Option<usize> {
    let want = squash(name);
    all().iter().position(|t| squash(&t.name) == want)
}

/// The next theme after `i` that's as light (or dark) as it, wrapping
/// around. What `T` does.
pub fn next_alike(i: usize) -> usize {
    let all = all();
    let light = all.get(i).is_some_and(|t| t.light);
    (1..=all.len())
        .map(|step| (i + step) % all.len())
        .find(|&j| all[j].light == light)
        .unwrap_or(i)
}

/// Theme indexes grouped for menus: the dark built-ins, the light ones,
/// then yours (if any), each in index order.
pub fn grouped() -> Vec<(&'static str, Vec<usize>)> {
    let of = |light: bool| (0..THEMES.len()).filter(|&i| THEMES[i].light == light).collect();
    let mut groups = vec![(n!("Dark"), of(false)), (n!("Light"), of(true))];
    let yours = THEMES.len()..count();
    if !yours.is_empty() {
        groups.push((n!("Yours"), yours.collect()));
    }
    groups
}

/// All theme names, for `--help` and error messages.
pub fn names() -> String {
    all().iter().map(|t| t.name.as_ref()).collect::<Vec<_>>().join(", ")
}

// ─────────────────────────────── your themes ───────────────────────────────

/// `~/.config/tuinamp/themes/`.
pub fn user_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("themes")
}

/// Read your themes from `dir`, replacing the ones read before. Gives a
/// message for each file that couldn't be used.
pub fn load_user(dir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let mut found: Vec<Theme> = Vec::new();
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    files.sort();
    for path in files {
        let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let theme = fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|text| parse(&text));
        match theme {
            Ok((name, colors)) => {
                let taken = THEMES.iter().chain(found.iter()).any(|t| squash(&t.name) == squash(&name));
                if taken {
                    problems.push(t!("Theme {file}: there's already a theme called {name}", file = file, name = name));
                    continue;
                }
                let mut t = from_colors(Cow::Owned(name), colors);
                t.file = Some(path);
                found.push(t);
            }
            Err(e) => problems.push(t!("Theme {file}: {e}", file = file, e = e)),
        }
    }
    found.sort_by_key(|t| squash(&t.name));
    let leaked = found.into_iter().map(|t| &*Box::leak(Box::new(t))).collect();
    if let Ok(mut user) = user().write() {
        *user = leaked;
    }
    problems
}

/// "#89b4fa" (or "89b4fa", or "#8bf") → 0x89b4fa.
pub fn parse_hex(s: &str) -> Option<u32> {
    let h = s.trim().trim_start_matches('#');
    if !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        6 => u32::from_str_radix(h, 16).ok(),
        3 => {
            let v = u32::from_str_radix(h, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xf, (v >> 4) & 0xf, v & 0xf);
            Some(((r * 0x11) << 16) | ((g * 0x11) << 8) | (b * 0x11))
        }
        _ => None,
    }
}

pub fn hex_text(c: u32) -> String {
    format!("#{c:06x}")
}

/// A theme file's name and ten colors.
fn parse(text: &str) -> Result<(String, [u32; 10]), String> {
    let doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    let name = doc.get("name").and_then(|v| v.as_str()).map(str::trim).unwrap_or_default();
    if name.is_empty() {
        return Err("it has no name".into());
    }
    let mut colors = [0; 10];
    for (c, role) in colors.iter_mut().zip(ROLES) {
        let v = doc.get(role).and_then(|v| v.as_str());
        *c = v.and_then(parse_hex).ok_or_else(|| match v {
            Some(v) => t!("{role} = “{v}” isn't a color like #89b4fa", role = role, v = v),
            None => t!("{role} is missing", role = role),
        })?;
    }
    Ok((name.to_string(), colors))
}

/// A theme file's text.
pub fn file_text(name: &str, colors: &[u32; 10]) -> String {
    let mut doc = toml_edit::DocumentMut::new();
    doc.decor_mut().set_prefix(
        "# A TUInamp theme, made in Settings → Theme (e there edits it).\n\
         # Colors as \"#rrggbb\". bg is the background, surface the selected row\n\
         # and buttons, fg the text, muted and dim fainter text, border the\n\
         # borders; then the accents: accent (focus and titles), search,\n\
         # playing (the track playing and the seek bar), volume (and the\n\
         # visualizer).\n",
    );
    doc["name"] = toml_edit::value(name);
    for (c, role) in colors.iter().zip(ROLES) {
        doc[role] = toml_edit::value(hex_text(*c));
    }
    doc.to_string()
}

/// A file name for a new theme in `dir`: "My Theme" → my-theme.toml, or
/// my-theme-2.toml if that's taken.
pub fn new_file(dir: &Path, name: &str) -> PathBuf {
    let slug: String = deunicode::deunicode(name)
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = if slug.is_empty() { "theme".to_string() } else { slug };
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{slug}.toml") } else { format!("{slug}-{n}.toml") }))
        .find(|p| !p.exists())
        .expect("some number is free")
}

/// Build a theme from its name and colors, as the editor previews it.
pub fn preview(name: &str, colors: [u32; 10]) -> Theme {
    from_colors(Cow::Owned(name.to_string()), colors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_themes_are_detected() {
        let light: Vec<&str> = THEMES.iter().filter(|t| t.light).map(|t| t.name.as_ref()).collect();
        assert_eq!(light, ["Catppuccin Latte", "Tokyo Night Day", "Dayfox", "Dawnfox"]);
    }

    #[test]
    fn theme_files_round_trip() {
        let colors = THEMES[2].colors.unwrap();
        assert_eq!(parse(&file_text("Mine", &colors)), Ok(("Mine".into(), colors)));
        assert!(parse("name = \"x\"\nbg = \"#zzz\"\n").unwrap_err().contains("bg"));
        assert!(parse("bg = \"#000\"\n").unwrap_err().contains("no name"));
        assert_eq!(parse_hex("#8bf"), Some(0x88bbff));
        assert_eq!(parse_hex("89B4FA"), Some(0x89b4fa));
        assert_eq!(parse_hex("#89b4f"), None);
    }

    #[test]
    fn user_themes_load_after_the_built_ins() {
        let dir = std::env::temp_dir().join(format!("tuinamp-themes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("b.toml"), file_text("Zebra", &NEW_COLORS)).unwrap();
        fs::write(dir.join("a.toml"), file_text("Apple", &NEW_COLORS)).unwrap();
        fs::write(dir.join("c.toml"), file_text("dracula", &NEW_COLORS)).unwrap();
        fs::write(dir.join("d.toml"), "name = 3").unwrap();
        let problems = load_user(&dir);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert_eq!(count(), THEMES.len() + 2);
        assert_eq!(get(THEMES.len()).name, "Apple");
        assert_eq!(find("zebra"), Some(THEMES.len() + 1));
        assert_eq!(named("dracula"), find("Dracula"));
        assert_eq!(new_file(&dir, "Zébra Two!"), dir.join("zebra-two.toml"));
        fs::write(dir.join("zebra-two.toml"), "").unwrap();
        assert_eq!(new_file(&dir, "Zébra Two!"), dir.join("zebra-two-2.toml"));
        assert_eq!(grouped().last().unwrap().0, "Yours");
        load_user(&dir.join("none"));
        assert_eq!(count(), THEMES.len());
    }

    #[test]
    fn next_alike_stays_in_its_group() {
        for i in 0..THEMES.len() {
            assert_eq!(THEMES[next_alike(i)].light, THEMES[i].light);
            assert_ne!(next_alike(i), i);
        }
    }
}
