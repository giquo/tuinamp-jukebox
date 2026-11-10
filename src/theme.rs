//! Color themes: the TUI version of Winamp skins.
//!
//! The drawing code never names a color directly ("cyan"). It asks the theme
//! for a *role* ("accent", "dim", "search"), so a new theme is just a new
//! table of colors.

use ratatui::style::Color;

pub struct Theme {
    pub name: &'static str,
    /// Background of the whole app. `Color::Reset` keeps the terminal's own.
    pub bg: Color,
    /// Subtle highlight: the playing row, unfocused selections, buttons.
    pub surface: Color,
    /// Normal text.
    pub fg: Color,
    /// Secondary text (artist column, unfocused borders' titles).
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
    pub spectrum: Color,
    pub volume: Color,
}

/// `hex(0x89b4fa)` → `Color::Rgb(0x89, 0xb4, 0xfa)`. A `const fn`, so the
/// themes below can be compile-time constants.
const fn hex(c: u32) -> Color {
    Color::Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// Uses the terminal's own 16-color palette, so it follows whatever theme
/// your terminal already has.
const TERMINAL: Theme = Theme {
    name: "Terminal",
    bg: Color::Reset,
    surface: Color::Rgb(45, 45, 60),
    fg: Color::Reset,
    muted: Color::Gray,
    dim: Color::DarkGray,
    border: Color::Gray,
    accent: Color::Cyan,
    on_accent: Color::Black,
    search: Color::Yellow,
    playing: Color::Cyan,
    spectrum: Color::Green,
    volume: Color::Yellow,
};

/// https://catppuccin.com (Mocha flavor)
const CATPPUCCIN_MOCHA: Theme = Theme {
    name: "Catppuccin Mocha",
    bg: hex(0x1e1e2e),      // base
    surface: hex(0x313244), // surface0
    fg: hex(0xcdd6f4),      // text
    muted: hex(0xa6adc8),   // subtext0
    dim: hex(0x6c7086),     // overlay0
    border: hex(0x585b70),  // surface2
    accent: hex(0x89b4fa),  // blue
    on_accent: hex(0x1e1e2e),
    search: hex(0xfab387),  // peach
    playing: hex(0xa6e3a1), // green
    spectrum: hex(0xcba6f7), // mauve
    volume: hex(0xf9e2af),  // yellow
};

/// https://github.com/folke/tokyonight.nvim ("night" style)
const TOKYO_NIGHT: Theme = Theme {
    name: "Tokyo Night",
    bg: hex(0x1a1b26),
    surface: hex(0x292e42),
    fg: hex(0xc0caf5),
    muted: hex(0xa9b1d6),
    dim: hex(0x565f89),
    border: hex(0x3b4261),
    accent: hex(0x7aa2f7),
    on_accent: hex(0x1a1b26),
    search: hex(0xff9e64),
    playing: hex(0x9ece6a),
    spectrum: hex(0xbb9af7),
    volume: hex(0xe0af68),
};

/// https://github.com/EdenEast/nightfox.nvim (Nightfox variant)
const NIGHTFOX: Theme = Theme {
    name: "Nightfox",
    bg: hex(0x192330),
    surface: hex(0x2b3b51),
    fg: hex(0xcdcecf),
    muted: hex(0xaeafb0),
    dim: hex(0x71839b),
    border: hex(0x39506d),
    accent: hex(0x719cd6),
    on_accent: hex(0x192330),
    search: hex(0xf4a261),
    playing: hex(0x81b29a),
    spectrum: hex(0x63cdcf),
    volume: hex(0xdbc074),
};

/// https://github.com/navarasu/onedark.nvim (Atom's One Dark)
const ONEDARK: Theme = Theme {
    name: "OneDark",
    bg: hex(0x282c34),
    surface: hex(0x3e4452),
    fg: hex(0xabb2bf),
    muted: hex(0x848b98),
    dim: hex(0x5c6370),
    border: hex(0x4b5263),
    accent: hex(0x61afef),
    on_accent: hex(0x282c34),
    search: hex(0xe5c07b),
    playing: hex(0x98c379),
    spectrum: hex(0xc678dd),
    volume: hex(0xd19a66),
};

pub const THEMES: &[Theme] = &[TERMINAL, CATPPUCCIN_MOCHA, TOKYO_NIGHT, NIGHTFOX, ONEDARK];

/// Find a theme by name, ignoring case, spaces and dashes:
/// "catppuccin-mocha", "Catppuccin Mocha" and "catppuccinmocha" all match.
/// Just "catppuccin" or "tokyo" works too (first theme starting with it).
pub fn find(name: &str) -> Option<usize> {
    let squash = |s: &str| s.to_lowercase().replace([' ', '-', '_'], "");
    let want = squash(name);
    THEMES.iter().position(|t| squash(t.name) == want)
        .or_else(|| THEMES.iter().position(|t| squash(t.name).starts_with(&want)))
}
