//! Color themes: the TUI version of Winamp skins.
//!
//! The drawing code never names a color directly ("cyan"). It asks the theme
//! for a *role* ("accent", "dim", "search"), so a new theme is just a new
//! row of colors.

use ratatui::style::Color;

pub struct Theme {
    pub name: &'static str,
    /// A light background (dark text). `T` stays within light or dark
    /// themes, so cycling never flashes from one to the other.
    pub light: bool,
    /// Background of the whole app. `Color::Reset` keeps the terminal's own.
    pub bg: Color,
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
}

/// `hex(0x89b4fa)` → `Color::Rgb(0x89, 0xb4, 0xfa)`. A `const fn`, so the
/// themes below can be compile-time constants.
const fn hex(c: u32) -> Color {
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
/// Text on accent backgrounds uses `bg`, which works for dark and light themes.
const fn palette(name: &'static str, c: [u32; 10]) -> Theme {
    Theme {
        name,
        light: is_light(c[0]),
        bg: hex(c[0]),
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
    }
}

/// Uses the terminal's own 16-color palette, so it follows whatever theme
/// your terminal already has.
const TERMINAL: Theme = Theme {
    name: "Terminal",
    // Unknown, really; most terminals are dark.
    light: false,
    bg: Color::Reset,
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
};

#[rustfmt::skip]
pub const THEMES: &[Theme] = &[
    TERMINAL,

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
];

/// Find a theme by name, ignoring case, accents, spaces and dashes:
/// "tokyo-night-storm", "Tokyo Night Storm" and "catppuccin-frappe" all match.
/// Part of a name works too, first match wins: "catppuccin" → Catppuccin Mocha,
/// "tokyo" → Tokyo Night, "frappe" → Catppuccin Frappé.
pub fn find(name: &str) -> Option<usize> {
    let squash = |s: &str| {
        deunicode::deunicode(s)
            .to_lowercase()
            .replace([' ', '-', '_'], "")
    };
    let want = squash(name);
    if want.is_empty() {
        return None;
    }
    let names: Vec<String> = THEMES.iter().map(|t| squash(t.name)).collect();
    names
        .iter()
        .position(|n| *n == want)
        .or_else(|| names.iter().position(|n| n.starts_with(&want)))
        .or_else(|| names.iter().position(|n| n.contains(&want)))
}

/// The next theme after `i` that's as light (or dark) as it, wrapping
/// around. What `T` does.
pub fn next_alike(i: usize) -> usize {
    let light = THEMES[i].light;
    (1..=THEMES.len())
        .map(|step| (i + step) % THEMES.len())
        .find(|&j| THEMES[j].light == light)
        .unwrap_or(i)
}

/// Theme indexes grouped for menus: the dark ones, then the light ones,
/// each in `THEMES` order.
pub fn grouped() -> [(&'static str, Vec<usize>); 2] {
    let of = |light: bool| (0..THEMES.len()).filter(|&i| THEMES[i].light == light).collect();
    [("Dark", of(false)), ("Light", of(true))]
}

/// All theme names, for `--help` and error messages.
pub fn names() -> String {
    THEMES.iter().map(|t| t.name).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_themes_are_detected() {
        let light: Vec<&str> = THEMES.iter().filter(|t| t.light).map(|t| t.name).collect();
        assert_eq!(light, ["Catppuccin Latte", "Tokyo Night Day", "Dayfox", "Dawnfox"]);
    }

    #[test]
    fn next_alike_stays_in_its_group() {
        for i in 0..THEMES.len() {
            assert_eq!(THEMES[next_alike(i)].light, THEMES[i].light);
            assert_ne!(next_alike(i), i);
        }
    }
}
