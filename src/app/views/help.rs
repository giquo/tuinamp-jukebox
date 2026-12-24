//! The keys cheatsheet (F1, or `?` where there's no F1, like Android's
//! keyboard in Termux), in the style of datarig's: one list of sections
//! that fold (▾ / ▸, with how many keys a folded one has), the section for
//! where it was opened first, a search over all of them, and a cursor:
//! Enter on a key does what it does.
//!
//! ```text
//!   ╭ Keys: Library ─────────────────────────────────────────╮
//!   │ / search all keys · Esc close                          │
//!   │────────────────────────────────────────────────────────│
//!   │ ▾ Library                                              │
//!   │   open the artist: its albums           Enter l        │
//!   │   next / previous album                 } {            │
//!   │ ▸ Normal                                            36 │
//!   ╰ Tuinamp Jukebox 0.12.0  ↑↓ move · Enter run/open · … ─╯
//! ```

use crate::app::*;
use crate::ui::widgets::*;
use std::collections::HashSet;

use crate::ui::theme::Theme;
use ratatui::{
    Frame,
    crossterm::event::KeyCode,
    layout::{Constraint, Flex, Layout, Rect},
    style::Stylize,
    text::{Line, Span},
    widgets::Clear,
};

/// The F1 cheatsheet: sections of (keys, what they do).
pub(crate) const HELP: &[(&str, &[(&str, &str)])] = &[
    (
        n!("Normal"),
        &[
            ("@down @up", n!("move")),
            ("@page_up @page_down", n!("move a page")),
            ("@half_page_down @half_page_up", n!("move half a page")),
            ("@top @bottom", n!("top / bottom")),
            ("@focus_left @focus_down @focus_up @focus_right", n!("move between panels")),
            ("@tab_now_playing-@tab_youtube", n!("Now Playing · Library · Radio · Playlists · Online")),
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
            ("@settings", n!("settings: folders, theme, fades, radio, online")),
            ("@help", n!("this cheatsheet: / searches, Enter runs a key")),
            ("@quit", n!("quit")),
        ],
    ),
    (
        n!("Sidebar"),
        &[
            ("@focus_left", n!("go to the sidebar (narrow screens: it opens over the view)")),
            ("@down @up", n!("move; local views show as you pass")),
            ("Enter", n!("open the view (YouTube lists load)")),
            ("h l", n!("close / open a branch")),
            ("Esc", n!("back to the view")),
        ],
    ),
    (
        n!("Library"),
        &[
            ("Enter l", n!("open the artist: its albums")),
            ("h j k l", n!("Album's covers: move")),
            ("Enter", n!("open the album: its tracks")),
            ("h Backspace", n!("back to the artists, or the covers")),
            ("@tracks.album_next @tracks.album_prev", n!("next / previous album")),
            ("@find_letter", n!("jump to a letter: f, then the letter")),
            ("@find_letter_back", n!("the same, backwards")),
        ],
    ),
    (
        n!("Go to   g …"),
        &[
            ("@go_now_playing", n!("Now Playing · again, or Esc: back")),
            ("@lyrics", n!("lyrics in Now Playing, on / off")),
            ("@correct_lyrics", n!("wrong lyrics: search, paste or read others")),
            ("@go_current", n!("current track")),
            ("@go_artists", n!("artists (a: artist / album artist)")),
            ("@go_albums", n!("albums")),
            ("@go_recently_added", n!("recently added (what's new)")),
            ("@go_recently_played", n!("recently played (history)")),
            ("@go_never_played", n!("never played (unplayed)")),
            ("@go_radio", n!("radio")),
            ("@go_playlist", n!("playlist")),
            ("@go_saved", n!("saved playlists")),
            ("@go_youtube", n!("Online")),
            ("@top", n!("top of the list")),
        ],
    ),
    (
        n!("Playlist   g p"),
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
        n!("Saved playlists   g s"),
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
        n!("Online   g y"),
        &[
            ("@youtube.filter", n!("search YouTube or SoundCloud (Enter runs it)")),
            ("", n!("Tab while typing: YouTube, its playlists, SoundCloud")),
            ("", n!("a playlist: Enter opens it, Esc comes back")),
            ("@youtube.play", n!("play the song now")),
            ("@youtube.add", n!("add it to the playlist")),
            ("@play_next", n!("play it next")),
            ("@copy_link", n!("copy its link (also in Playlist)")),
            ("@play_clipboard", n!("play the link on the clipboard")),
            ("", n!("pasting a link plays it too")),
            ("", n!("plays while it downloads (yt-dlp);")),
            ("", n!("seeking works once it's downloaded")),
            ("", n!("your YouTube lists: in the sidebar, Enter opens one")),
            ("", n!("also there: Subscriptions (their latest)")),
            ("", n!("and History, 100 videos each")),
            ("", n!("♥ next to ⏭: on red, you've liked it")),
            ("", n!("Enter on one plays the rest after it")),
            ("", n!("(search results: just that one)")),
            ("@youtube.filter", n!("on a list's songs: filter them")),
            ("", n!("(Enter keeps it, Esc clears it)")),
        ],
    ),
    (
        n!("Online   Space y …"),
        &[
            ("@youtube_search", n!("search online (from any tab)")),
            ("@youtube_profile", n!("choose your profile")),
            ("@youtube_next_profile", n!("next profile used")),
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
            ("", n!("(also in Settings → Online)")),
            ("3", n!("pick the browser profile you signed")),
            ("", n!("in with, Enter")),
            ("4", n!("g y: your lists are in the sidebar")),
            ("", n!("several accounts? one browser profile")),
            ("", n!("each; Space y n switches")),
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
        n!("Radio   g r"),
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
            ("␣ y …", n!("online (see Online   Space y)")),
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

/// The cheatsheet, while it's open.
#[derive(Default)]
pub struct Help {
    /// `/` search: only keys whose keys, text or section match every word.
    pub filter: String,
    /// Typing the search (keys go into it instead of moving).
    pub typing: bool,
    /// The row the cursor is on, and the first row shown.
    pub cursor: usize,
    pub top: usize,
    /// Sections folded (their index in `HELP`).
    pub closed: HashSet<usize>,
    /// The section for where it was opened: first, and named in the title.
    pub first: usize,
    /// The row the cursor was on last drawn, and since when: a line too
    /// long for the box slides from its start (see `crate::util::fit`).
    since_row: usize,
    since: Option<std::time::Instant>,
}

/// A row of the list.
pub enum HelpRow {
    Head { sec: usize, name: &'static str, count: usize, open: bool },
    Key { sec: usize, keys: String, desc: &'static str, action: Option<crate::config::keymap::Action> },
}

impl HelpRow {
    fn sec(&self) -> usize {
        match self {
            HelpRow::Head { sec, .. } | HelpRow::Key { sec, .. } => *sec,
        }
    }
}

/// A section's name without what follows it ("Playlist   g p" →
/// "Playlist"), for the title.
fn short_name(name: &str) -> &str {
    name.split("   ").next().unwrap_or(name).trim()
}

/// The rows shown: the first section, then the rest in order; while
/// searching, only matching keys, in open sections.
pub fn help_rows(keymap: &crate::config::keymap::Keymap, h: &Help) -> Vec<HelpRow> {
    let words: Vec<String> = crate::library::normalize(&h.filter).split_whitespace().map(str::to_owned).collect();
    let order = std::iter::once(h.first).chain((0..HELP.len()).filter(|&i| i != h.first));
    let mut rows = Vec::new();
    for sec in order {
        let (name, keys) = HELP[sec];
        let name = crate::i18n::tr(name);
        let keys: Vec<HelpRow> = keys
            .iter()
            .map(|&(k, d)| {
                // `@name` in the keys column: that action's keys, as
                // changed in config.toml. A single one can be run.
                let action = k
                    .strip_prefix('@')
                    .filter(|id| !id.contains(' ') && !id.contains('@'))
                    .and_then(|id| crate::config::keymap::DEFS.iter().find(|def| def.id() == id))
                    .map(|def| def.action);
                let keys = if k.contains('@') { keymap.expand(k, false) } else { crate::i18n::tr(k).to_string() };
                HelpRow::Key { sec, keys, desc: if d.is_empty() { d } else { crate::i18n::tr(d) }, action }
            })
            .filter(|r| {
                let HelpRow::Key { keys, desc, .. } = r else { return false };
                let hay = crate::library::normalize(&format!("{name} {keys} {desc}"));
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .collect();
        if keys.is_empty() {
            continue;
        }
        let open = !words.is_empty() || !h.closed.contains(&sec);
        rows.push(HelpRow::Head { sec, name, count: keys.len(), open });
        if open {
            rows.extend(keys);
        }
    }
    rows
}

impl App {
    /// F1 / `?`: the cheatsheet, the section for where focus is first.
    pub fn open_help(&mut self) {
        let name = if self.visual.is_some() || self.pl_visual.is_some() {
            "Visual   v … (Tracks)"
        } else {
            match self.focus {
                Focus::Sidebar => "Sidebar",
                Focus::Playlist if self.playlist_tab == 0 => "Playlist   g p",
                Focus::Playlist => "Saved playlists   g s",
                Focus::Library(_) if self.main_tab == 1 => "Radio   g r",
                Focus::Library(_) if self.main_tab == 2 => "Online   g y",
                Focus::Library(_) => "Library",
                Focus::Player => "Normal",
            }
        };
        let first = HELP.iter().position(|(n, _)| *n == name).unwrap_or(0);
        self.help = Some(Help { first, ..Help::default() });
    }

    pub fn on_help_key(&mut self, code: KeyCode) {
        let rows = match &self.help {
            Some(h) => help_rows(&self.keys, h),
            None => return,
        };
        let Some(h) = &mut self.help else { return };
        let last = rows.len().saturating_sub(1);
        if h.typing {
            match code {
                KeyCode::F(1) => {
                    self.help = None;
                    return;
                }
                KeyCode::Esc if h.filter.is_empty() => h.typing = false,
                KeyCode::Esc => h.filter.clear(),
                KeyCode::Enter => h.typing = false,
                KeyCode::Backspace => {
                    h.filter.pop();
                }
                KeyCode::Char(c) => h.filter.push(c),
                KeyCode::Down => h.cursor = (h.cursor + 1).min(last),
                KeyCode::Up => h.cursor = h.cursor.saturating_sub(1),
                _ => {}
            }
            if matches!(code, KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Esc) {
                // The first key that matches, under its section's name.
                h.cursor = usize::from(!h.filter.is_empty());
                h.top = 0;
            }
            return;
        }
        let row = rows.get(h.cursor.min(last));
        match code {
            KeyCode::Char('j') | KeyCode::Down => h.cursor = (h.cursor + 1).min(last),
            KeyCode::Char('k') | KeyCode::Up => h.cursor = h.cursor.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => h.cursor = (h.cursor + 10).min(last),
            KeyCode::PageUp => h.cursor = h.cursor.saturating_sub(10),
            KeyCode::Home | KeyCode::Char('g') => h.cursor = 0,
            KeyCode::End | KeyCode::Char('G') => h.cursor = last,
            KeyCode::Char('/') => h.typing = true,
            // Open a folded section; on a key, nothing to open.
            KeyCode::Char('l') | KeyCode::Right => {
                if let Some(HelpRow::Head { sec, .. }) = row {
                    h.closed.remove(sec);
                }
            }
            // Fold the section the cursor is in, the cursor on its name.
            KeyCode::Char('h') | KeyCode::Left => {
                if let Some(r) = row {
                    let sec = r.sec();
                    h.closed.insert(sec);
                    h.cursor = rows.iter().position(|r| matches!(r, HelpRow::Head { sec: s, .. } if *s == sec)).unwrap_or(0);
                }
            }
            KeyCode::Enter => match row {
                Some(HelpRow::Head { sec, open, .. }) => {
                    if *open {
                        h.closed.insert(*sec);
                    } else {
                        h.closed.remove(sec);
                    }
                }
                // Do what the key does, where the cheatsheet was opened.
                Some(HelpRow::Key { action: Some(a), .. }) => {
                    let a = *a;
                    self.help = None;
                    self.do_action(a);
                }
                _ => {}
            },
            KeyCode::Esc if !h.filter.is_empty() => {
                h.filter.clear();
                h.cursor = 0;
                h.top = 0;
            }
            KeyCode::Esc | KeyCode::Char('?' | 'q') | KeyCode::F(1) => self.help = None,
            _ => {}
        }
    }

    /// The wheel moves the cursor, three rows a notch.
    pub fn help_wheel(&mut self, down: bool) {
        let n = match &self.help {
            Some(h) => help_rows(&self.keys, h).len(),
            None => return,
        };
        let Some(h) = &mut self.help else { return };
        h.cursor = if down {
            (h.cursor + WHEEL_ROWS as usize).min(n.saturating_sub(1))
        } else {
            h.cursor.saturating_sub(WHEEL_ROWS as usize)
        };
    }
}

/// Returns whether a line slides (so the screen has to keep being drawn).
pub fn draw_help(t: &Theme, frame: &mut Frame, area: Rect, h: &mut Help, keymap: &crate::config::keymap::Keymap) -> bool {
    let mut moving = false;
    draw_help_box(t, frame, area, h, keymap, &mut moving);
    moving
}

fn draw_help_box(t: &Theme, frame: &mut Frame, area: Rect, h: &mut Help, keymap: &crate::config::keymap::Keymap, moving: &mut bool) {
    let rows = help_rows(keymap, h);
    // Most of the screen: datarig's is a big box over the panels.
    let width = area.width.saturating_sub(4).clamp(40.min(area.width), 100);
    let height = area.height.saturating_sub(2).max(6.min(area.height));
    let [row] = Layout::vertical([Constraint::Length(height)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);

    let context = short_name(crate::i18n::tr(HELP[h.first].0));
    let hint = if h.typing {
        t!(" type to search · Enter keep · Esc clear ")
    } else {
        t!(" ↑↓ move · Enter run/open · l/h open/close · Esc close ")
    };
    let block = dialog_box(t, Line::from(format!(" {} ", t!("Keys: {where}", where = context))))
        .title_bottom(Line::from(format!(" Tuinamp Jukebox {} ", env!("CARGO_PKG_VERSION")).fg(t.dim)).left_aligned())
        .title_bottom(Line::from(hint.fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let [search, rule, list] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Fill(1)]).areas(inner);

    // The search line, then a rule under it.
    let search_line = if h.typing || !h.filter.is_empty() {
        let cursor = if h.typing { "▏" } else { "" };
        Line::from(vec![Span::from(" /").fg(t.search).bold(), Span::from(format!("{}{cursor}", h.filter)).fg(t.search)])
    } else {
        Line::from(t!(" / search all keys · Esc close").fg(t.dim))
    };
    frame.render_widget(search_line, search);
    frame.render_widget(Line::from("─".repeat(rule.width as usize).fg(t.border)), rule);

    if rows.is_empty() {
        return frame.render_widget(Line::from(t!("  No keys match").fg(t.dim)), list);
    }
    h.cursor = h.cursor.min(rows.len() - 1);
    if h.since.is_none() || h.since_row != h.cursor {
        h.since = Some(std::time::Instant::now());
        h.since_row = h.cursor;
    }
    let since = h.since.expect("just set");
    let shown = visible_rows(&mut h.top, Some(h.cursor), rows.len(), list.height as usize);
    // The keys column: as wide as the widest keys, within reason.
    let keys_w = rows
        .iter()
        .filter_map(|r| match r {
            HelpRow::Key { keys, .. } => Some(Span::raw(keys.as_str()).width()),
            _ => None,
        })
        .max()
        .unwrap_or(0)
        .clamp(6, 24) as u16;
    // Narrow (a phone): no more than 2/5 of the width, so the
    // descriptions still read.
    let keys_w = keys_w.min((list.width * 2 / 5).saturating_sub(2)).max(6);
    for (y, i) in shown.enumerate() {
        let area = Rect { y: list.y + y as u16, height: 1, ..list };
        let selected = i == h.cursor;
        if selected {
            frame.buffer_mut().set_style(area, selection(t, true));
        }
        let [desc_area, keys_area] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(keys_w + 2)]).spacing(1).areas(area);
        match &rows[i] {
            HelpRow::Head { name, count, open, .. } => {
                let arrow = if *open { "▾" } else { "▸" };
                frame.render_widget(Line::from(format!(" {arrow} {name}").fg(t.accent).bold()), desc_area);
                if !*open {
                    frame.render_widget(Line::from(count.to_string().fg(t.dim)), keys_area);
                }
            }
            HelpRow::Key { keys, desc, .. } => {
                // Cut with …, or sliding on the cursor's row.
                let scroll = selected.then(|| since.elapsed());
                let (desc, m1) = crate::util::fit(desc, desc_area.width.saturating_sub(3) as usize, scroll);
                let (keys, m2) = crate::util::fit(keys, keys_area.width as usize, scroll);
                *moving |= m1 || m2;
                frame.render_widget(Line::from(format!("   {desc}").fg(t.fg)), desc_area);
                frame.render_widget(Line::from(keys.fg(t.search).bold()), keys_area);
            }
        }
    }
}
