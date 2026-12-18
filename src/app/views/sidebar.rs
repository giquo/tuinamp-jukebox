//! The left sidebar (revamp-ui): what the content area on its right shows,
//! like Winamp's Media Library or Windows Media Player.
//!
//! ```text
//!   ▾ Library
//!       Artist
//!       Album Artist
//!       Album
//!       Recently Added
//!       Recently Played
//!       Never Played
//!     Radio
//!     Playlists
//!   ▾ Online
//!       ▷ Firefox · default
//!       Liked videos
//!       Liked music
//!       Watch later
//!       Playlists
//!         …
//!       ☁ hephestosmusic
//!       Likes
//!       Playlists
//!         …
//! ```
//!
//! Library itself is all the music, album by album; h / l (or a tap on
//! the arrow) close and open a branch.
//!
//! Moving the cursor over a local view (the library's, Radio, Playlists)
//! shows it right away; the lists under Online (YouTube's, after your
//! profile, and SoundCloud's, after the user) load from the network, so
//! they open with Enter. The view
//! shown isn't stored here: it comes from the rest of the app's state
//! (`App::main_tab`, the library's view, …), so going somewhere by other
//! means (`g c`, `1`-`9`) moves the marker too.

use crate::app::*;
use crate::ui::widgets::*;
use crate::util::*;

use crate::library::browse::LibView;
use crate::library::browse::{ArtistMode, Browser};
use crate::playlist::Entry;
use crate::ui::glyphs::Glyphs;
use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent},
    layout::{Constraint, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Cell, Paragraph, Row, Table, TableState},
};

/// Width of the sidebar, borders included.
pub const SIDEBAR_WIDTH: u16 = 24;
/// On a wide screen (from `WIDE_FROM` columns) it's wider, so playlists'
/// names fit better.
pub const SIDEBAR_WIDE_WIDTH: u16 = 30;
pub const WIDE_FROM: u16 = 140;

/// The sidebar's width on a screen `width` columns wide.
pub fn width_for(width: u16) -> u16 {
    if width >= WIDE_FROM { SIDEBAR_WIDE_WIDTH } else { SIDEBAR_WIDTH }
}
/// Below this width the sidebar is a drawer, over the view while it has
/// focus (Ctrl+h, or ☰ left of the view's name).
pub const DRAWER_BELOW: u16 = 90;

/// Where ☰ is: the first cells of the view's title row.
pub fn menu_hit(area: Rect, bordered: bool) -> Rect {
    Rect { x: area.x + 1, y: area.y + u16::from(bordered), width: 2.min(area.width), height: 1 }
}

/// The library's entries.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LibEntry {
    Artist,
    AlbumArtist,
    Album,
    RecentlyAdded,
    RecentlyPlayed,
    NeverPlayed,
}

impl LibEntry {
    const ALL: [LibEntry; 6] = [
        LibEntry::Artist,
        LibEntry::AlbumArtist,
        LibEntry::Album,
        LibEntry::RecentlyAdded,
        LibEntry::RecentlyPlayed,
        LibEntry::NeverPlayed,
    ];

    fn label(self) -> &'static str {
        match self {
            LibEntry::Artist => t!("Artist"),
            LibEntry::AlbumArtist => t!("Album Artist"),
            LibEntry::Album => t!("Album"),
            LibEntry::RecentlyAdded => t!("Recently Added"),
            LibEntry::RecentlyPlayed => t!("Recently Played"),
            LibEntry::NeverPlayed => t!("Never Played"),
        }
    }

    /// The browser's view (and artist mode) it shows.
    fn view(self, mode: ArtistMode) -> (LibView, ArtistMode) {
        match self {
            LibEntry::Artist => (LibView::Browse, ArtistMode::Artist),
            LibEntry::AlbumArtist => (LibView::Browse, ArtistMode::AlbumArtist),
            LibEntry::Album => (LibView::Album, mode),
            LibEntry::RecentlyAdded => (LibView::RecentlyAdded, mode),
            LibEntry::RecentlyPlayed => (LibView::RecentlyPlayed, mode),
            LibEntry::NeverPlayed => (LibView::NeverPlayed, mode),
        }
    }
}

/// A row of the sidebar.
#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    /// The big Player and Up next.
    NowPlaying,
    /// All the music, album by album; its entries are under it.
    Library,
    Lib(LibEntry),
    Radio,
    Playlists,
    /// The playlist being built (`p`), the one that plays.
    PlCurrent,
    /// A saved playlist, by name: its tracks.
    PlSaved(String),
    Youtube,
    /// The profile My YouTube signs in with: Enter picks another.
    YtProfile,
    /// One of your lists, or the SoundCloud user's, by id.
    YtList(String),
    /// The heading over your YouTube playlists.
    YtPlaylists,
    /// The SoundCloud user whose lists show: Enter types another.
    ScUser,
    /// The heading over their playlists.
    ScPlaylists,
}

impl Node {
    /// The entry showing the library browser's current view.
    pub fn of(b: &Browser) -> Self {
        Node::Lib(match (b.view, b.mode) {
            (LibView::Music, _) => return Node::Library,
            (LibView::Browse, ArtistMode::Artist) => LibEntry::Artist,
            (LibView::Browse, ArtistMode::AlbumArtist) => LibEntry::AlbumArtist,
            (LibView::Album, _) => LibEntry::Album,
            (LibView::RecentlyAdded, _) => LibEntry::RecentlyAdded,
            (LibView::RecentlyPlayed, _) => LibEntry::RecentlyPlayed,
            (LibView::NeverPlayed, _) => LibEntry::NeverPlayed,
        })
    }
}

/// The sidebar's state: the cursor and which branches are open.
pub struct Sidebar {
    pub sel: usize,
    pub lib_open: bool,
    pub yt_open: bool,
    /// The Playlists view is the one shown (it has no `main_tab`).
    pub playlists: bool,
    /// Now Playing is the one shown.
    pub now_playing: bool,
    /// The last frame was narrow: the sidebar is a drawer.
    pub narrow: bool,
    /// The view shown before Now Playing, for Esc (or `g n` again).
    pub before_np: Option<Node>,
    pub pl_open: bool,
    /// YouTube's playlists, and SoundCloud's, under their headings. Kept
    /// between runs: a long list folded stays out of the way of j/k.
    pub yt_playlists_open: bool,
    pub sc_playlists_open: bool,
    /// In the Playlists view: the saved playlist whose tracks show.
    pub preview: Option<String>,
    /// Scroll position.
    pub offset: usize,
}

impl Sidebar {
    pub fn new(yt_playlists_open: bool, sc_playlists_open: bool) -> Self {
        Self {
            sel: 2,
            lib_open: true,
            yt_open: true,
            playlists: false,
            now_playing: false,
            narrow: false,
            before_np: None,
            pl_open: true,
            yt_playlists_open,
            sc_playlists_open,
            preview: None,
            offset: 0,
        }
    }
}

struct SideRow {
    node: Node,
    depth: u16,
    label: String,
}

impl App {
    /// The rows, top to bottom.
    fn side_rows(&self) -> Vec<SideRow> {
        let row = |node, depth, label: &str| SideRow { node, depth, label: label.to_string() };
        let g = self.g();
        let mut rows = vec![
            row(Node::NowPlaying, 0, &Glyphs::title(g.play, t!("Now Playing"))),
            row(Node::Library, 0, &Glyphs::title(g.t_library, t!("Library"))),
        ];
        if self.side.lib_open {
            rows.extend(LibEntry::ALL.iter().map(|&e| row(Node::Lib(e), 1, e.label())));
        }
        rows.push(row(Node::Radio, 0, &Glyphs::title(g.t_radio, t!("Radio"))));
        rows.push(row(Node::Playlists, 0, &Glyphs::title(g.t_manage, t!("Playlists"))));
        if self.side.pl_open {
            let mut current = match &self.playlist_name {
                Some(name) => format!("{} · {name}", Glyphs::title(g.t_playlist, t!("Current"))),
                None => Glyphs::title(g.t_playlist, t!("Current")),
            };
            if self.playlist_dirty() {
                current.push('*');
            }
            rows.push(SideRow { node: Node::PlCurrent, depth: 1, label: current });
            for sv in &self.saved {
                rows.push(SideRow { node: Node::PlSaved(sv.name.clone()), depth: 1, label: sv.name.clone() });
            }
        }
        rows.push(row(Node::Youtube, 0, &Glyphs::title(g.t_online, t!("Online"))));
        if self.side.yt_open {
            // The lists under it are YouTube's: its logo says whose.
            let profile = if self.yt_profile.is_empty() {
                Glyphs::title(g.youtube, t!("No profile"))
            } else {
                Glyphs::title(g.youtube, &self.yt_profile_label)
            };
            rows.push(SideRow { node: Node::YtProfile, depth: 1, label: profile });
            let (fixed, mine): (Vec<_>, Vec<_>) =
                self.yt_lists_all.iter().partition(|l| l.kind != crate::online::youtube::ListKind::Playlist);
            let icon = |kind| match kind {
                crate::online::youtube::ListKind::Liked => g.liked,
                crate::online::youtube::ListKind::MusicLiked => g.liked_music,
                crate::online::youtube::ListKind::WatchLater => g.watch_later,
                crate::online::youtube::ListKind::Subscriptions => g.subscriptions,
                crate::online::youtube::ListKind::History => g.history,
                crate::online::youtube::ListKind::Likes => g.liked,
                crate::online::youtube::ListKind::Playlist => g.yt_playlist,
            };
            for l in fixed {
                rows.push(SideRow { node: Node::YtList(l.id.clone()), depth: 1, label: Glyphs::title(icon(l.kind), &l.title) });
            }
            if !self.yt_profile.is_empty() {
                let heading = if self.yt_lists_loading {
                    t!("Playlists (loading…)").to_string()
                } else if self.yt_lists_error.is_some() {
                    t!("Playlists (failed · Enter)").to_string()
                } else {
                    t!("Playlists").to_string()
                };
                rows.push(SideRow { node: Node::YtPlaylists, depth: 1, label: heading });
                // No icon: the heading over them says what they are, and
                // the names need the room.
                for l in mine.into_iter().filter(|_| self.side.yt_playlists_open) {
                    rows.push(SideRow { node: Node::YtList(l.id.clone()), depth: 2, label: l.title.clone() });
                }
            }
            // SoundCloud's: the user, their likes and their playlists.
            let user = if self.sc_user.is_empty() { t!("No user") } else { self.sc_user.as_str() };
            rows.push(SideRow { node: Node::ScUser, depth: 1, label: Glyphs::title(g.soundcloud, user) });
            if !self.sc_user.is_empty() {
                let (likes, sets): (Vec<_>, Vec<_>) =
                    self.sc_lists.iter().partition(|l| l.kind == crate::online::ListKind::Likes);
                for l in likes {
                    rows.push(SideRow { node: Node::YtList(l.id.clone()), depth: 1, label: Glyphs::title(icon(l.kind), &l.title) });
                }
                let heading = if self.sc_lists_loading {
                    t!("Playlists (loading…)").to_string()
                } else if self.sc_lists_error.is_some() {
                    t!("Playlists (failed · Enter)").to_string()
                } else {
                    t!("Playlists").to_string()
                };
                rows.push(SideRow { node: Node::ScPlaylists, depth: 1, label: heading });
                for l in sets.into_iter().filter(|_| self.side.sc_playlists_open) {
                    rows.push(SideRow { node: Node::YtList(l.id.clone()), depth: 2, label: l.title.clone() });
                }
            }
        }
        rows
    }

    /// The "Playlists" heading an online list is under, if it's under one
    /// (Liked videos, Likes and so on aren't).
    fn list_heading(&self, id: &str) -> Option<Node> {
        use crate::online::ListKind;
        if self.yt_lists_all.iter().any(|l| l.kind == ListKind::Playlist && l.id == id) {
            Some(Node::YtPlaylists)
        } else if self.sc_lists.iter().any(|l| l.kind != ListKind::Likes && l.id == id) {
            Some(Node::ScPlaylists)
        } else {
            None
        }
    }

    /// Whether the branch `node` heads is open; `None` if it isn't one.
    /// The online "Playlists" are only with playlists to show: without,
    /// Enter on them loads.
    fn branch_open(&self, node: &Node) -> Option<bool> {
        use crate::online::ListKind;
        match node {
            Node::Library => Some(self.side.lib_open),
            Node::Youtube => Some(self.side.yt_open),
            Node::Playlists => Some(self.side.pl_open),
            Node::YtPlaylists => {
                let any = self.yt_lists_all.iter().any(|l| l.kind == ListKind::Playlist);
                any.then_some(self.side.yt_playlists_open)
            }
            Node::ScPlaylists => {
                let any = self.sc_lists.iter().any(|l| l.kind != ListKind::Likes);
                any.then_some(self.side.sc_playlists_open)
            }
            _ => None,
        }
    }

    /// The row of the view shown on the right.
    fn side_active(&self) -> Node {
        if self.side.now_playing {
            return Node::NowPlaying;
        }
        if self.side.playlists {
            return match (&self.side.preview, self.playlist_tab) {
                (Some(name), _) => Node::PlSaved(name.clone()),
                (None, 0) => Node::PlCurrent,
                _ => Node::Playlists,
            };
        }
        match self.main_tab {
            1 => Node::Radio,
            2 => match &self.yt_open {
                Some(id) => Node::YtList(id.clone()),
                None => Node::Youtube,
            },
            _ => Node::of(&self.browser),
        }
    }

    /// Focus for the content area, given the view shown.
    pub fn content_focus(&self) -> Focus {
        if self.side.now_playing {
            return Focus::Player;
        }
        if self.side.playlists {
            return Focus::Playlist;
        }
        if self.main_tab != 0 {
            return Focus::Library(self.last_lib_pane);
        }
        Focus::Library(self.lib_pane())
    }

    /// The library pane its view shows: the artists (0), the albums'
    /// covers (1), or tracks (2).
    pub fn lib_pane(&self) -> usize {
        match self.browser.view {
            LibView::Browse if !self.browser.artist_open => 0,
            LibView::Album if !self.browser.album_open => 1,
            _ => 2,
        }
    }

    /// Show a node's view on the right, if it has one that's local (no
    /// network): the library's, Radio, Playlists, YouTube's results.
    /// Returns whether it did.
    ///
    /// `back`: an artist's albums go back to the artist list, and an
    /// album to the covers, even if it's the entry shown (Enter, a tap), not only when it changes.
    pub fn side_show(&mut self, node: &Node, back: bool) -> bool {
        if *node == Node::NowPlaying {
            if !self.side.now_playing {
                // A YouTube list is shown again from YouTube (its songs
                // stay).
                self.side.before_np = Some(match self.side_active() {
                    Node::YtList(_) => Node::Youtube,
                    n => n,
                });
            }
            self.side.now_playing = true;
            self.side.playlists = false;
            return true;
        }
        if matches!(node, Node::Library | Node::Lib(_) | Node::Radio | Node::Playlists | Node::PlCurrent | Node::PlSaved(_) | Node::Youtube) {
            self.side.now_playing = false;
        }
        match node {
            Node::Library | Node::Lib(_) => {
                let (view, mode) = match node {
                    Node::Lib(e) => e.view(self.browser.mode),
                    _ => (LibView::Music, self.browser.mode),
                };
                if back || Node::of(&self.browser) != *node || self.main_tab != 0 || self.side.playlists {
                    self.browser.artist_open = false;
                    self.browser.album_open = false;
                }
                self.browser.set_view(&self.lib, view, mode);
                self.side.playlists = false;
                self.main_tab = 0;
                self.album_offset = 0;
                self.last_lib_pane = match self.content_focus() {
                    Focus::Library(p) => p,
                    _ => 0,
                };
            }
            Node::Radio => {
                self.side.playlists = false;
                self.main_tab = 1;
            }
            Node::Playlists => {
                self.side.playlists = true;
                self.side.preview = None;
                self.playlist_tab = 1;
            }
            Node::PlCurrent => {
                self.side.playlists = true;
                self.side.preview = None;
                self.playlist_tab = 0;
            }
            Node::PlSaved(name) => {
                self.side.playlists = true;
                self.side.preview = Some(name.clone());
                self.playlist_tab = 1;
                let at = self.saved.iter().position(|s| &s.name == name);
                self.saved_state.select(at);
            }
            Node::Youtube => {
                self.side.playlists = false;
                self.main_tab = 2;
            }
            _ => return false,
        }
        true
    }

    /// j/k in the sidebar: move, showing local views as the cursor passes.
    pub fn side_scroll(&mut self, delta: isize) {
        let rows = self.side_rows();
        if rows.is_empty() {
            return;
        }
        self.side.sel = (self.side.sel as isize + delta).clamp(0, rows.len() as isize - 1) as usize;
        let node = rows[self.side.sel].node.clone();
        self.side_show(&node, false);
    }

    /// Enter (or `l`) in the sidebar.
    pub fn side_enter(&mut self) {
        let rows = self.side_rows();
        let Some(row) = rows.get(self.side.sel) else { return };
        let node = row.node.clone();
        match &node {
            Node::Playlists => self.side.pl_open = !self.side.pl_open,
            Node::Youtube if !self.side.yt_open => self.side_expand(),
            Node::Youtube => {
                self.side_show(&node, true);
                self.focus = self.content_focus();
            }
            Node::YtProfile => self.quick_yt_profile(),
            // Failed, or none yet: ask for them (again).
            Node::YtPlaylists if self.yt_lists_error.is_some() || self.branch_open(&node).is_none() => self.load_yt_lists(),
            Node::YtPlaylists => self.side.yt_playlists_open = !self.side.yt_playlists_open,
            Node::ScUser => self.quick_sc_user(),
            Node::ScPlaylists if self.sc_lists_error.is_some() || self.branch_open(&node).is_none() => self.load_sc_lists(),
            Node::ScPlaylists => self.side.sc_playlists_open = !self.side.sc_playlists_open,
            Node::YtList(id) => {
                if let Some(list) = self.find_list(id) {
                    self.side_show(&Node::Youtube, true);
                    self.open_list(list);
                    self.focus = self.content_focus();
                }
            }
            _ => {
                self.side_show(&node, true);
                self.focus = self.content_focus();
            }
        }
    }

    /// `l` on a closed branch: open it (YouTube asks for your playlists
    /// the first time).
    fn side_expand(&mut self) {
        let rows = self.side_rows();
        let node = rows.get(self.side.sel).map(|r| &r.node);
        match node {
            Some(n @ Node::YtPlaylists) if self.branch_open(n).is_some() => self.side.yt_playlists_open = true,
            Some(n @ Node::ScPlaylists) if self.branch_open(n).is_some() => self.side.sc_playlists_open = true,
            Some(Node::Library) => self.side.lib_open = true,
            Some(Node::Playlists) => self.side.pl_open = true,
            Some(Node::Youtube) => {
                self.side.yt_open = true;
                if !self.yt_lists_asked {
                    self.load_yt_lists();
                }
                if !self.sc_lists_asked {
                    self.load_sc_lists();
                }
            }
            _ => self.side_enter(),
        }
    }

    /// `h`: close the branch the cursor is in, the cursor going to its
    /// heading.
    fn side_collapse(&mut self) {
        let rows = self.side_rows();
        let Some(row) = rows.get(self.side.sel) else { return };
        let heading = match &row.node {
            // A playlist, or its heading: that heading's branch first, then
            // (it's shut) Online.
            Node::YtList(id) => self.list_heading(id).or(Some(Node::Youtube)),
            h @ (Node::YtPlaylists | Node::ScPlaylists) if self.branch_open(h) == Some(true) => Some(h.clone()),
            Node::Library => Some(Node::Library),
            Node::Youtube => Some(Node::Youtube),
            Node::Playlists | Node::PlCurrent | Node::PlSaved(_) => Some(Node::Playlists),
            Node::Lib(_) => Some(Node::Library),
            Node::YtProfile | Node::YtPlaylists | Node::ScUser | Node::ScPlaylists => Some(Node::Youtube),
            _ => None,
        };
        match heading {
            Some(Node::Library) => self.side.lib_open = false,
            Some(Node::Playlists) => self.side.pl_open = false,
            Some(Node::Youtube) => self.side.yt_open = false,
            Some(Node::YtPlaylists) => self.side.yt_playlists_open = false,
            Some(Node::ScPlaylists) => self.side.sc_playlists_open = false,
            _ => return,
        }
        let heading = heading.unwrap();
        if let Some(i) = self.side_rows().iter().position(|r| r.node == heading) {
            self.side.sel = i;
        }
    }

    /// Put the cursor on `node`'s row, opening its branch if it's shut.
    pub fn side_select(&mut self, node: &Node) {
        match node {
            Node::Lib(_) => self.side.lib_open = true,
            Node::PlCurrent | Node::PlSaved(_) => self.side.pl_open = true,
            Node::YtProfile | Node::YtList(_) | Node::YtPlaylists | Node::ScUser | Node::ScPlaylists => {
                self.side.yt_open = true
            }
            _ => {}
        }
        if let Node::YtList(id) = node {
            match self.list_heading(id) {
                Some(Node::YtPlaylists) => self.side.yt_playlists_open = true,
                Some(Node::ScPlaylists) => self.side.sc_playlists_open = true,
                _ => {}
            }
        }
        if let Some(i) = self.side_rows().iter().position(|r| r.node == *node) {
            self.side.sel = i;
        }
    }

    /// Keys of the sidebar's own, before the keymap: h/l and the arrows
    /// close and open branches. Returns whether it took the key.
    pub fn on_side_key(&mut self, key: KeyEvent) -> bool {
        if !key.modifiers.is_empty() {
            return false;
        }
        match key.code {
            KeyCode::Char('h') | KeyCode::Left => self.side_collapse(),
            KeyCode::Char('l') | KeyCode::Right => self.side_expand(),
            // Back to the view (and the drawer closes).
            KeyCode::Esc => self.focus = self.content_focus(),
            _ => return false,
        }
        true
    }

    /// A tap on row `i`, `x` columns in: on a branch's arrow it opens or
    /// closes it; elsewhere the row is selected and does what Enter does,
    /// but focus stays in the sidebar.
    pub fn tap_side(&mut self, i: usize, x: u16) {
        self.focus = Focus::Sidebar;
        let rows = self.side_rows();
        let Some(row) = rows.get(i) else { return };
        self.side.sel = i;
        let indent = row.depth * 2;
        if (indent..indent + 2).contains(&x)
            && let Some(open) = self.branch_open(&row.node)
        {
            return if open { self.side_collapse() } else { self.side_expand() };
        }
        let focus = self.focus;
        self.side_enter();
        self.focus = focus;
    }

    /// Keep the cursor on a row that exists (lists come and go).
    fn side_clamp(&mut self, len: usize) {
        self.side.sel = self.side.sel.min(len.saturating_sub(1));
    }

    pub fn draw_sidebar(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = self.focus == Focus::Sidebar;
        let rows = self.side_rows();
        self.side_clamp(rows.len());
        let active = self.side_active();
        let inner = draw_panel(t, frame, area, self.body, focused, panel(t, "", focused));
        self.hits.push((area, Hit::Panel(Focus::Sidebar)));
        let shown = visible_rows(&mut self.side.offset, Some(self.side.sel), rows.len(), inner.height as usize);
        for (y, i) in shown.clone().enumerate() {
            let r = &rows[i];
            let line_area = Rect { y: inner.y + y as u16, height: 1, ..inner };
            let branch = self.branch_open(&r.node);
            // Rows inside a branch that aren't one themselves take one
            // column for the arrow they don't have, not two.
            let arrow = match branch {
                Some(true) => "▾ ",
                Some(false) => "▸ ",
                None if r.depth > 0 => " ",
                None => "  ",
            };
            // A closed branch shows the marker of the view inside it.
            let is_active = r.node == active
                || (r.node == Node::Library && !self.side.lib_open && matches!(active, Node::Lib(_)))
                || (r.node == Node::Youtube && !self.side.yt_open && matches!(active, Node::YtList(_)))
                || (branch == Some(false)
                    && matches!(&active, Node::YtList(id) if self.list_heading(id).as_ref() == Some(&r.node)))
                || (r.node == Node::Playlists
                    && !self.side.pl_open
                    && matches!(active, Node::PlCurrent | Node::PlSaved(_)));
            let heading =
                matches!(r.node, Node::NowPlaying | Node::Library | Node::Radio | Node::Playlists | Node::Youtube);
            let mut style = Style::new().fg(t.fg);
            if heading {
                style = style.bold();
            }
            if matches!(r.node, Node::YtProfile | Node::YtPlaylists) {
                style = style.fg(t.dim);
            }
            if is_active {
                style = style.fg(t.accent).bold();
            }
            if i == self.side.sel {
                style = style.patch(selection(t, focused));
            }
            let indent = " ".repeat(r.depth as usize * 2);
            let mark = if is_active { "●" } else { " " };
            let lead = format!("{indent}{arrow}");
            let width = inner.width as usize;
            // The name in what's left (the last column is for ●): cut
            // with …, or sliding while the cursor is on it.
            let room = width.saturating_sub(Span::raw(lead.as_str()).width() + 2);
            let scroll = if i == self.side.sel { self.scroll_for("sidebar", Some(i), focused) } else { None };
            let (label, moving) = fit(&r.label, room, scroll);
            self.animating |= moving;
            let mut line = format!("{lead}{label}");
            let pad = width.saturating_sub(Span::raw(line.as_str()).width() + 1);
            line.push_str(&" ".repeat(pad));
            line.push_str(mark);
            frame.render_widget(Paragraph::new(Line::from(Span::styled(line, style))), line_area);
        }
        self.hits.push((inner, Hit::SideRow { first: shown.start }));
    }

    /// The content area's heading: what's shown, as a path.
    pub fn content_title(&self) -> String {
        let title = self.view_title();
        if self.side.narrow { format!("☰ {title}") } else { title }
    }

    fn view_title(&self) -> String {
        let g = self.g();
        match self.side_active() {
            Node::Library => Glyphs::title(g.t_library, t!("Library")),
            Node::Lib(e) => {
                let mut title = format!("{} › {}", Glyphs::title(g.t_library, t!("Library")), e.label());
                if self.browser.view == LibView::Browse && self.browser.artist_open {
                    title.push_str(" › ");
                    title.push_str(self.browser.selected_artist().unwrap_or(t!("All albums")));
                }
                if self.browser.view == LibView::Album
                    && self.browser.album_open
                    && let Some(al) = self.browser.selected_album()
                {
                    title.push_str(" › ");
                    title.push_str(&al.name);
                }
                title
            }
            Node::NowPlaying => Glyphs::title(g.play, t!("Now Playing")),
            Node::Radio => Glyphs::title(g.t_radio, t!("Radio")),
            Node::Playlists => Glyphs::title(g.t_manage, t!("Playlists")),
            Node::PlCurrent => format!("{} › {}", Glyphs::title(g.t_manage, t!("Playlists")), t!("Current")),
            Node::PlSaved(name) => format!("{} › {name}", Glyphs::title(g.t_manage, t!("Playlists"))),
            Node::YtList(_) => format!(
                "{} › {}",
                Glyphs::title(g.t_online, t!("Online")),
                self.open_list_title().unwrap_or_default()
            ),
            _ => Glyphs::title(g.t_online, t!("Online")),
        }
    }

    /// A saved playlist's tracks (the sidebar's entry for it), read when
    /// it's picked. Its keys are Manage's: Enter loads it, `a` appends it.
    pub fn draw_saved_preview(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let Some(name) = self.side.preview.clone() else { return };
        if self.saved_preview.as_ref().is_none_or(|(n, _)| *n != name) {
            let entries = self
                .saved
                .iter()
                .find(|s| s.name == name)
                .and_then(|s| self.read_saved(&s.path).ok())
                .map(|(e, _)| e)
                .unwrap_or_default();
            self.preview_state.select((!entries.is_empty()).then_some(0));
            self.saved_preview = Some((name.clone(), entries));
        }
        let focused = self.focus == Focus::Playlist;
        let entries = &self.saved_preview.as_ref().expect("just read").1;
        let secs: f64 = entries.iter().map(Entry::secs).sum();
        let right = t!("{n} tracks · {time}", n = entries.len(), time = hmmss(secs as u32));
        let title = self.content_title();
        let body = titled_pane(t, frame, area, self.body, focused, panel(t, "", focused), &title, &right);
        self.hits.push((area, Hit::Panel(Focus::Playlist)));
        let [list, hint] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(body);
        frame.render_widget(
            Line::from(t!("Enter load · a append · R rename · d delete").fg(t.dim)),
            hint,
        );
        if entries.is_empty() {
            return centered_message(t, frame, list, t!("Empty playlist"));
        }
        let sel = self.preview_state.selected();
        let shown = visible_rows(self.preview_state.offset_mut(), sel, entries.len(), list.height as usize);
        // Each track's source: a file of yours, or YouTube.
        let cols =
            [Constraint::Length(3), Constraint::Length(1), Constraint::Fill(3), Constraint::Fill(2), Constraint::Length(6)];
        let w = table_widths(list.width, &cols, 1, 0);
        let scroll = self.scroll_for("preview", sel, focused);
        let mut moving = false;
        let entries = &self.saved_preview.as_ref().expect("just read").1;
        let rows: Vec<Row> = entries[shown.clone()].iter().zip(shown.clone()).map(|(e, i)| {
            let sc = scroll.filter(|_| sel == Some(i));
            let (title, m1) = fit(&e.title, w[2], sc);
            let (artist, m2) = fit(&e.artist, w[3], sc);
            moving |= m1 || m2;
            Row::new(vec![
                Cell::from(format!("{:>3}", i + 1)),
                Cell::from(track_icon(self.g(), &e.path)).fg(t.dim),
                Cell::from(title),
                Cell::from(artist),
                Cell::from(mmss(e.secs())),
            ])
            .style(stripe(t, i))
        }).collect();
        self.animating |= moving;
        let table = Table::new(rows, cols).column_spacing(1).row_highlight_style(selection(t, focused));
        let mut state = TableState::default().with_selected(slice_state(sel, &shown));
        frame.render_stateful_widget(table, list, &mut state);
    }
}
