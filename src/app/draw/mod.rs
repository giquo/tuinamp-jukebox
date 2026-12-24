//! Drawing the app: the frame, the player bar, the lists and the radio.

mod lists;
mod player;
mod radio;

use crate::app::*;
use crate::ui::{dialogs::*, widgets::*};
use crate::util::*;
use std::time::{Duration, Instant};

use crate::app::views::help::draw_help;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear},
};

impl App {
    pub(crate) fn draw(&mut self, frame: &mut Frame) {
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

        // Focus in the library is in the pane its view shows (an album or
        // artist may have been closed by a search or a rescan).
        if self.main_tab == 0 && matches!(self.focus, Focus::Library(_)) {
            self.focus = Focus::Library(self.lib_pane());
        }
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
            Tier::Compact if self.focus == Focus::Playlist => self.draw_playlist(frame, body),
            Tier::Compact if self.focus != Focus::Player => self.draw_main(frame, body),
            Tier::Compact => self.draw_player_compact(frame, body),
            // revamp-ui: the sidebar and a view, the transport bar under
            // them (Now Playing has the whole Player instead).
            // Tall enough: the whole Player on top, the width of the screen.
            // Now Playing on a phone: the whole screen (see `np_mobile`).
            Tier::Full if self.side.now_playing && self.np_mobile(body) => {
                self.player_top = false;
                self.draw_bottom(frame, body)
            }
            // Now Playing wide: the view has the whole Player itself (see
            // `draw_np_wide`), so it isn't cut under a Player on top.
            Tier::Full if self.side.now_playing && self.np_wide(body) => {
                self.player_top = false;
                self.draw_bottom(frame, body)
            }
            Tier::Full if body.height >= player_height(body.width) + top_content_min_rows(t.base.is_none()) => {
                self.player_top = true;
                let [player, rest] =
                    Layout::vertical([Constraint::Length(player_height(body.width)), Constraint::Fill(1)]).areas(body);
                self.draw_player(frame, player);
                self.draw_bottom(frame, rest);
            }
            Tier::Full if self.side.now_playing => {
                self.player_top = false;
                self.draw_bottom(frame, body)
            }
            Tier::Full => {
                self.player_top = false;
                let [main, bar] =
                    Layout::vertical([Constraint::Fill(1), Constraint::Length(bar_height(body.width, t.base.is_none()))]).areas(body);
                self.draw_bottom(frame, main);
                self.draw_player_compact(frame, bar);
            }
        }
        self.draw_status(frame, status);
        // After `g`, Space…: what can follow, in a panel over the bottom.
        if self.pending.is_some() && !self.dialog_open() {
            self.draw_which_key(frame, body);
        }
        if self.dialog_open() {
            dim_backdrop(t, frame);
        }
        if self.confirm_quit {
            draw_confirm_quit(t, frame, area);
        } else if let Some(h) = &mut self.help {
            self.animating |= draw_help(t, frame, area, h, &self.keys);
        } else if self.settings_dialog.is_some() {
            let larry_lift = self.larry_lift().unwrap_or(0);
            let view = crate::ui::settings_dialog::View {
                larry_lift,
                folders: self.folder_info(),
                from_cli: self.roots_from_cli,
                current_theme: self.theme,
                glyphs: self.glyphs,
                record_dir: self.record_dir.clone().unwrap_or_else(crate::radio::record::default_dir),
                record_default: self.record_dir.is_none(),
                back_minutes: self.record_back_minutes,
                fade_out: self.fade_out,
                crossfade: self.crossfade,
                larry_animation: self.larry_animation,
                check_updates: self.check_updates,
                newer_version: self.newer_version().map(String::from),
                yt_clean_days: self.yt_clean_days,
                yt_profile: self.yt_profile.clone(),
                yt_profile_label: self.yt_profile_label.clone(),
                sc_user: self.sc_user.clone(),
                version: version(),
                config_file: self.settings_files.config.clone(),
                data_dir: self.settings_files.state.parent().map(std::path::Path::to_path_buf).unwrap_or_default(),
                terminal: t!(
                    "{w}×{h} · graphics: {graphics} · icons: {icons}",
                    w = area.width,
                    h = area.height,
                    graphics = match &self.graphics {
                        Some(g) => g.name().to_string(),
                        None => t!("no").to_string(),
                    },
                    icons = self.glyphs.label()
                ),
            };
            if let Some(d) = &self.settings_dialog
                && d.page() == crate::ui::settings_dialog::YOUTUBE
                && d.yt_cache.is_none()
            {
                let cache = self.read_yt_cache();
                self.yt.name(cache.iter().filter(|s| s.title.is_empty()).map(|s| s.track.clone()));
                if let Some(d) = &mut self.settings_dialog {
                    d.yt_cache = Some(cache);
                    d.sort_yt();
                }
            }
            if let Some(d) = &mut self.settings_dialog {
                crate::ui::settings_dialog::draw(t, frame, area, d, &view, &mut self.hits);
            }
        } else if let Some(ed) = &mut self.tag_edit {
            crate::ui::tag_edit::draw(t, frame, area, ed, &mut self.hits);
        } else if let Some(d) = &self.name_dialog {
            draw_name_dialog(t, frame, area, d, self.playlist.len());
        } else if let Some(d) = &self.ab_dialog {
            draw_ab_dialog(t, frame, area, d);
        } else if let Some(d) = &mut self.lyrics_dialog {
            crate::ui::lyrics_dialog::draw(t, frame, area, d, &mut self.hits);
        } else if let Some(d) = &self.eq_dialog {
            crate::ui::eq_dialog::draw(t, frame, area, d, &self.eq, &mut self.hits);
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
    pub(crate) fn draw_bottom(&mut self, frame: &mut Frame, area: Rect) {
        // revamp-ui: the sidebar on the left, the view it picks on the
        // right. The current playlist and the queue are hidden for now.
        // Narrow: the view takes the width, and the sidebar is a drawer
        // over it while it has focus.
        self.side.narrow = area.width < crate::app::views::sidebar::DRAWER_BELOW;
        if self.side.narrow {
            self.draw_view(frame, area);
            if self.side.now_playing && !self.player_top {
                // Now Playing has no title row to put ☰ in: over the
                // Player's free top row.
                let menu = crate::app::views::sidebar::menu_hit(area, self.t().base.is_none());
                frame.render_widget(Span::from("☰").fg(self.t().accent).bold(), menu);
            }
            self.hits.push((crate::app::views::sidebar::menu_hit(area, self.t().base.is_none()), Hit::Panel(Focus::Sidebar)));
            if self.focus == Focus::Sidebar {
                let drawer = Rect { width: crate::app::views::sidebar::SIDEBAR_WIDTH.min(area.width), ..area };
                frame.render_widget(Clear, drawer);
                self.draw_sidebar(frame, drawer);
            }
            return;
        }
        // Now Playing wide: no sidebar, the view has the whole width. Esc
        // or `g n` still goes back; focus can't stay on the hidden sidebar.
        if self.side.now_playing && self.np_wide(area) {
            if self.focus == Focus::Sidebar {
                self.focus = self.content_focus();
            }
            return self.draw_view(frame, area);
        }
        let [side, content] =
            Layout::horizontal([Constraint::Length(crate::app::views::sidebar::width_for(area.width)), Constraint::Fill(1)]).areas(area);
        self.draw_sidebar(frame, side);
        self.draw_view(frame, content);
    }

    /// The view the sidebar picks.
    pub(crate) fn draw_view(&mut self, frame: &mut Frame, content: Rect) {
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

    /// For the selected row (`sel`) of the list `list`, if that list has
    /// focus: since when the cursor has been on it, for `fit`.
    /// (Only drawing calls it, so `&self`, with `sel_since` a RefCell.)
    pub(crate) fn scroll_for(&self, list: &'static str, sel: Option<usize>, focused: bool) -> Option<Duration> {
        let sel = sel.filter(|_| focused)?;
        let now = Instant::now();
        let mut since = self.sel_since.borrow_mut();
        let at = since.entry(list).or_insert((sel, now));
        if at.0 != sel {
            *at = (sel, now);
        }
        Some(now - at.1)
    }

    pub(crate) fn draw_main(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        // While typing a search, the whole library panel switches to the
        // search color with a thick border, so it's obvious where keys go.
        let (search, border) = if self.main_tab == 2 {
            // The Youtube tab's own search, typed in its pane.
            (Line::from(t!(" / search online… ").fg(t.dim)), Style::new().fg(t.border))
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
        self.crumb_count = None;
        self.draw_crumb_view(frame, inner);
        // After the view, which says where its cursor is if it has no
        // footer for that.
        let t = self.t();
        let count = self.crumb_count.take().map_or(String::new(), |c| format!(" {c} "));
        // A long path is cut, so the count shows left of the search box.
        let room = (tab_bar.width - search_width) as usize;
        let title = format!(" {} ", self.content_title());
        let (title, _) = fit(&title, room.saturating_sub(count.len()), None);
        let tab_line = Line::from(vec![title.fg(t.accent).bold(), count.fg(t.dim)]);
        bar(frame, tab_bar, tab_line, None, search);
    }

    /// The view under the breadcrumb row.
    fn draw_crumb_view(&mut self, frame: &mut Frame, inner: Rect) {
        let t = self.t();
        match self.main_tab {
            1 => return self.draw_radio(frame, inner),
            // The sidebar has My YouTube's lists: just the results.
            2 => return self.draw_yt_results(frame, inner),
            _ => {}
        }
        // Like Windows Media Player: the artists, then an artist's albums
        // (Enter); Album, the covers, then an album's tracks; Library
        // straight to every album's.
        use crate::library::browse::LibView;
        if self.browser.view == LibView::Browse && !self.browser.artist_open {
            return self.draw_artists(frame, inner);
        }
        // The selected track's details under the tracks, if there's room.
        // Three lines, plus the borders; without them, the free row over
        // the transport bar when that's what follows (see `draw_panel`).
        let detail_h = if t.base.is_none() { 5 } else { 3 + u16::from(inner.bottom() < self.body.bottom()) };
        let inner = if inner.height >= DETAIL_MIN_ROWS && !self.browser.tracks.is_empty() {
            let [list, detail] =
                Layout::vertical([Constraint::Fill(1), Constraint::Length(detail_h)]).areas(inner);
            if self.lib_pane() == 1 {
                self.draw_album_detail(frame, detail);
            } else {
                self.draw_track_detail(frame, detail);
            }
            list
        } else {
            inner
        };
        match self.browser.view {
            LibView::Album if !self.browser.album_open => self.draw_album_grid(frame, inner),
            LibView::Music | LibView::Browse | LibView::Album => self.draw_album_view(frame, inner),
            _ => self.draw_tracks(frame, inner),
        }
    }

    pub(crate) fn draw_status(&self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        // Keys waiting for the rest of a sequence (Space, g, d d): what can
        // follow, from the keymap, so changed keys show up here too.
        let pending_badge = self.pending.as_ref().map_or("", |p| self.keys.badge(p));
        // The keys that can follow are in the panel (see `which_key`).
        let pending_keys: Vec<(String, String)> = vec![("Esc".into(), t!("cancel").into())];
        let settings_keys: &[(&str, &str)] = match &self.settings_dialog {
            Some(d) if d.adding.is_some() && d.page() != crate::ui::settings_dialog::LIBRARY => {
                &[("Tab", n!("complete")), ("⏎", n!("save")), ("^u", n!("clear")), ("Esc", n!("cancel"))]
            }
            Some(d) if d.adding.is_some() => &[("Tab", n!("complete")), ("⏎", n!("add")), ("^u", n!("clear")), ("Esc", n!("cancel"))],
            Some(d) if d.confirm_remove.is_some() => &[("y", n!("remove")), ("n", n!("keep"))],
            Some(d) if d.confirm_clear => &[("y", n!("delete all")), ("n", n!("keep"))],
            Some(d) if d.picker.is_some() && d.quick => &[("jk", n!("move")), ("⏎", n!("choose")), ("Esc", n!("close"))],
            Some(d) if d.picker.is_some() => &[("jk", n!("move")), ("⏎", n!("choose")), ("Esc", n!("back"))],
            Some(d) if d.page() == crate::ui::settings_dialog::YOUTUBE && d.yt_row == crate::ui::settings_dialog::PROFILE => &[
                ("jk", n!("move")),
                ("⏎", n!("choose")),
                ("d", n!("no profile")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == crate::ui::settings_dialog::YOUTUBE && d.yt_row == crate::ui::settings_dialog::SC_USER => &[
                ("jk", n!("move")),
                ("⏎", n!("edit")),
                ("d", n!("none")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == crate::ui::settings_dialog::YOUTUBE && d.yt_row == crate::ui::settings_dialog::CLEAN => &[
                ("jk", n!("move")),
                ("-+", n!("days")),
                ("D", n!("delete all")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == crate::ui::settings_dialog::YOUTUBE => &[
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
            Some(d) if d.page() == crate::ui::settings_dialog::RADIO => &[
                ("jk", n!("move")),
                ("⏎", n!("edit")),
                ("d", n!("default folder")),
                ("-+", n!("minutes")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == crate::ui::settings_dialog::PLAYBACK && matches!(d.playback_row, crate::ui::settings_dialog::LARRY_ANIMATION | crate::ui::settings_dialog::UPDATE_CHECK) => &[
                ("jk", n!("move")),
                ("⏎", n!("on / off")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == crate::ui::settings_dialog::PLAYBACK => &[
                ("jk", n!("move")),
                ("-+", n!("0.1 s")),
                ("d", n!("off")),
                ("Tab", n!("next tab")),
                ("Esc", n!("close")),
            ],
            Some(d) if d.page() == crate::ui::settings_dialog::LANGUAGE => {
                &[("jk", n!("move")), ("⏎", n!("apply")), ("Tab", n!("next tab")), ("Esc", n!("close"))]
            }
            Some(d) if d.page() == crate::ui::settings_dialog::THEME && d.theme_edit.as_ref().is_some_and(|e| e.row == crate::ui::theme_edit::FILE) => &[
                ("hl", n!("move")),
                ("v", n!("select")),
                ("y", n!("copy")),
                ("↑↓", n!("fields")),
                ("⏎", n!("save")),
                ("Esc", n!("cancel")),
            ],
            Some(d) if d.page() == crate::ui::settings_dialog::THEME && d.theme_edit.is_some() => {
                &[("↑↓ Tab", n!("fields")), ("⏎", n!("save")), ("Esc", n!("cancel"))]
            }
            Some(d) if d.page() == crate::ui::settings_dialog::THEME => &[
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
        } else if self.yt_filtering {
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
            Span::from(crate::i18n::tr(mode)).bg(mode_color).fg(t.on_accent).bold(),
            Span::raw(" "),
        ];
        let keys: Vec<(String, String)> = if self.pending.is_some() {
            pending_keys
        } else {
            keys.iter()
                .map(|(k, d)| {
                    // Help with all its keys: there's no F1 on Android's
                    // keyboard (Termux), so ? shows too.
                    let short = *k != "@help";
                    let k = if k.contains('@') { self.keys.expand(k, short) } else { crate::i18n::tr(k).to_string() };
                    (k, crate::i18n::tr(d).to_string())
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
}
