use crate::app::*;
use crate::ui::widgets::*;
use crate::util::*;

use crate::ui::glyphs::Glyphs;
use crate::library::browse::ArtistMode;
use crate::ui::theme::Theme;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{BorderType, Cell, List, ListItem, ListState, Paragraph, Row, Table, TableState, Wrap},
};

/// Rows of an online song's picture under the results: on most screens, and
/// from `ONLINE_ART_TALL_FROM` rows for both.
const ONLINE_ART_ROWS: (u16, u16) = (6, 9);
const ONLINE_ART_TALL_FROM: u16 = 28;

impl App {
    /// The search's results, or the songs of the list opened in My YouTube.
    pub(crate) fn draw_yt_results(&mut self, frame: &mut Frame, area: Rect) {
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
        let focused = matches!(self.focus, Focus::Library(_));
        let area = self.draw_online_detail(frame, area);
        let found = self.yt_showing_found();
        let n = if found { self.yt_found.len() } else { self.yt_results.len() };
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
            &Glyphs::title(self.g().t_online, t!("Online")),
            &position(sel.map_or(0, |i| i + 1), n),
        );
        let [query, _, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Fill(1)]).areas(body);
        let line = if self.yt_typing {
            // Where it searches, and what Tab switches to.
            let name = |source: crate::online::Source, lists: bool| {
                if lists { t!("{source} playlists", source = source.name()) } else { source.name().to_string() }
            };
            let what = name(self.yt_search_source, self.yt_search_lists);
            let (next, next_lists) = self.next_search();
            let other = t!("  Tab: {other}", other = name(next, next_lists));
            Line::from(vec![
                Span::from(format!(" {} ", what.to_uppercase())).bg(t.search).fg(t.on_accent).bold(),
                Span::from(" ").fg(t.search),
                Span::from(self.yt_input.clone()).fg(t.fg).bold(),
                Span::from("█").fg(t.search),
                Span::from(other).fg(t.dim),
            ])
        } else if let Some(list) = self.open_list_title() {
            let mut spans = vec![
                Span::from(format!(" {} ", self.g().yt_playlist)).fg(t.accent),
                Span::from(list).fg(t.search).bold(),
            ];
            let typing = self.yt_filtering;
            if self.yt_searching {
                // A SoundCloud list's songs come in one by one: how far.
                let done = self.yt_loading.map(|(done, of)| format!(" {done}/{of}")).unwrap_or_default();
                spans.push(Span::from(format!("{}{done}", t!("  loading…"))).fg(t.dim));
            } else if typing || !self.yt_filter.is_empty() {
                spans.push(Span::raw(" "));
                spans.extend(filter_line(t, &self.yt_filter, typing));
            } else if self.yt_found_sel.is_some() {
                spans.push(Span::from(t!("  / filter · Esc back to the playlists")).fg(t.dim));
            } else {
                spans.push(Span::from(t!("  / filter · ␣ y s search")).fg(t.dim));
            }
            Line::from(spans)
        } else if self.yt_query.is_empty() {
            Line::from(t!(" Press / to search YouTube or SoundCloud").fg(t.dim))
        } else {
            let source = self.g().source(self.yt_query_source);
            let (icon, hint) = match (found, self.yt_searching) {
                (_, true) => (source, t!("  searching…")),
                (true, false) => (self.g().yt_playlist, t!("  playlists · Enter opens one · / new search")),
                (false, false) => (source, t!("  / new search")),
            };
            Line::from(vec![
                Span::from(format!(" {icon} ")).fg(t.accent),
                Span::from(self.yt_query.clone()).fg(t.search).bold(),
                Span::from(hint).fg(t.dim),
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
                t!("Search YouTube or SoundCloud with / (Tab picks which). Enter plays a song, p adds it to the playlist.")
            } else {
                t!("Nothing found.")
            };
            return centered_message(t, frame, body, msg);
        }
        if found {
            return self.draw_found_lists(t, frame, body, focused);
        }
        let playing = self.loaded.clone().or_else(|| self.yt_stream.as_ref().map(|y| y.path.clone()));
        let shown = visible_rows(self.yt_state.offset_mut(), sel, n, body.height as usize);
        let time_w = mmss_width(self.yt_results.iter().map(|s| s.secs as f64));
        let cols = [
            Constraint::Length(1),
            Constraint::Fill(2),
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(time_w),
        ];
        let w = table_widths(body.width, &cols, 1, 0);
        let scroll = self.scroll_for("youtube", sel, focused);
        let mut moving = false;
        let rows: Vec<Row> = self.yt_results[shown.clone()].iter().zip(shown.clone()).map(|(song, i)| {
            let sc = scroll.filter(|_| Some(i) == sel);
            let (title, m1) = fit(&song.title, w[1], sc);
            let (channel, m2) = fit(&song.channel, w[2], sc);
            moving |= m1 || m2;
            let path = song.track.path();
            let here = playing.as_ref() == Some(&path);
            // Downloaded and kept already, or on its way.
            let state = if path.exists() {
                self.g().stored
            } else if self.yt.is_fetching(&song.track) {
                "…"
            } else {
                " "
            };
            let row = Row::new(vec![
                Cell::from(if here { self.g().play } else { self.g().source(song.track.source) }),
                Cell::from(title),
                Cell::from(channel).fg(t.muted),
                Cell::from(state).fg(t.dim),
                Cell::from(format!("{:>w$}", mmss(song.secs as f64), w = time_w as usize)).fg(t.dim),
            ])
            .style(stripe(t, i));
            if here { row.fg(t.playing).bold() } else { row }
        }).collect();
        self.animating |= moving;
        let table = Table::new(rows, cols).row_highlight_style(selection(t, focused));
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

    /// The selected song's (or found playlist's) picture and details, under
    /// the results, if there's room for them. Returns what's left of `area`.
    fn draw_online_detail(&mut self, frame: &mut Frame, area: Rect) -> Rect {
        let t = self.t().clone();
        let Some(sel) = self.yt_state.selected().filter(|_| area.height >= DETAIL_MIN_ROWS) else { return area };
        let source = |s: crate::online::Source| s.name().to_string();
        // Its picture, name, whose it is, facts, and its page.
        let (art, title, by, facts, page) = if self.yt_showing_found() {
            let Some(l) = self.yt_found.get(sel) else { return area };
            (l.art.clone(), l.title.clone(), l.owner.clone(), vec![source(l.source), t!("playlist").to_string()], String::new())
        } else {
            let Some(s) = self.yt_results.get(sel) else { return area };
            let mut facts = vec![source(s.track.source), mmss(s.secs as f64)];
            if s.track.path().exists() {
                facts.push(t!("downloaded").to_string());
            } else if self.yt.is_fetching(&s.track) {
                facts.push(t!("downloading…").to_string());
            }
            (Some(s.track.clone()), s.title.clone(), s.channel.clone(), facts, s.url.clone())
        };
        let rows = if area.height >= ONLINE_ART_TALL_FROM { ONLINE_ART_ROWS.1 } else { ONLINE_ART_ROWS.0 };
        // YouTube's pictures are wide and SoundCloud's square, until it's
        // in and tells.
        let wide = art.as_ref().is_none_or(|a| a.source == crate::online::Source::Youtube);
        let shape = if wide { (16, 9) } else { (1, 1) };
        // The picture leaves most of the width to the text. Narrow (a
        // phone), that makes it less tall: so is the panel, down to a long
        // title's rows and two more.
        let max_cols = |width: u16| width * 2 / 5;
        let art_rows = crate::ui::art::shape_cells(shape, rows, max_cols(area.width.saturating_sub(2))).height;
        let rows = rows.min(art_rows.max(5));
        // The borders; without them, the free row over the transport bar
        // when that's what follows (see `draw_panel`).
        let frame_rows = if t.base.is_none() { 2 } else { u16::from(area.bottom() < self.body.bottom()) };
        let [list, detail] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(rows + frame_rows)]).areas(area);
        let inner = draw_panel(&t, frame, detail, self.body, false, panel(&t, "", false));

        let max_cols = max_cols(inner.width);
        let icon = self.g().source(art.as_ref().map_or(self.yt_query_source, |a| a.source));
        let graphics = self.graphics.as_ref().filter(|_| !self.dialog_open());
        let cover = art.as_ref().map_or(Some(None), |a| self.thumbs.get(a));
        let size = match cover {
            Some(Some(c)) => c.cells(inner.height, max_cols),
            _ => crate::ui::art::shape_cells(shape, inner.height, max_cols),
        };
        let place = Rect { width: size.width, height: size.height, ..inner };
        crate::app::views::album_view::draw_album_cover(&t, frame, place, size.height, 0, cover, graphics, icon);

        let text = Rect { x: place.right() + 2, width: inner.width.saturating_sub(place.width + 2), ..inner };
        // A long title takes two or three rows (wrapped at words, so with
        // some to spare), the rest one each.
        let (long, room) = (Line::from(title.as_str()).width(), text.width as usize);
        let title_rows = if long <= room { 1 } else if long <= room * 3 / 2 { 2 } else { 3 };
        let title = Paragraph::new(title).wrap(Wrap { trim: true }).fg(t.fg).bold();
        let [name, rest] = Layout::vertical([Constraint::Length(title_rows), Constraint::Fill(1)]).areas(text);
        frame.render_widget(title, name);
        let mut lines = vec![Line::from(by.fg(t.muted)), Line::from(facts.join("  ·  ").fg(t.dim))];
        // Its page only whole: half a link is no use.
        if !page.is_empty() && page.len() <= text.width as usize {
            lines.push(Line::from(page.fg(t.dim)));
        }
        frame.render_widget(Paragraph::new(lines), rest);
        list
    }

    /// The playlists a search found: name and whose.
    pub(crate) fn draw_found_lists(&mut self, t: &Theme, frame: &mut Frame, body: Rect, focused: bool) {
        let n = self.yt_found.len();
        let sel = self.yt_state.selected();
        let shown = visible_rows(self.yt_state.offset_mut(), sel, n, body.height as usize);
        let icon = self.g().yt_playlist;
        // Narrow (a phone): the names alone.
        let owner_width = if body.width < 50 { Constraint::Length(0) } else { Constraint::Fill(1) };
        let cols = [Constraint::Length(1), Constraint::Fill(2), owner_width];
        let w = table_widths(body.width, &cols, 1, 0);
        let scroll = self.scroll_for("youtube", sel, focused);
        let mut moving = false;
        let rows: Vec<Row> = self.yt_found[shown.clone()].iter().zip(shown.clone()).map(|(l, i)| {
            let sc = scroll.filter(|_| Some(i) == sel);
            let (title, m1) = fit(&l.title, w[1], sc);
            let (owner, m2) = fit(&l.owner, w[2], sc);
            moving |= m1 || m2;
            Row::new(vec![Cell::from(icon), Cell::from(title), Cell::from(owner).fg(t.muted)]).style(stripe(t, i))
        }).collect();
        self.animating |= moving;
        let table = Table::new(rows, cols).row_highlight_style(selection(t, focused));
        let mut state = TableState::default().with_selected(slice_state(sel, &shown));
        frame.render_stateful_widget(table, body, &mut state);
        self.hits.push((body, Hit::Rows { list: RowList::Youtube, first: shown.start }));
    }

    /// Right side of the playlist's bottom row: what the current tab holds.
    pub(crate) fn playlist_count(&self) -> String {
        match self.playlist_tab {
            0 => {
                let total = (self.playlist.total_ms() / 1000) as u32;
                let count = t!("{n} trk · {time} ", n = self.playlist.len(), time = hmmss(total));
                // The BPM column's progress, while it's being filled.
                let known = self.playlist.entries.iter().filter(|e| self.bpms.contains_key(&e.path)).count();
                if self.bpm_column && known < self.playlist.len() {
                    format!("{}· {count}", t!("{done}/{n} BPM ", done = known, n = self.playlist.len()))
                } else {
                    count
                }
            }
            1 => t!("{n} playlists ", n = self.saved.len()),
            _ => {
                let total = (self.play_queue.total_ms() / 1000) as u32;
                t!("{n} queued · {time} ", n = self.play_queue.len(), time = hmmss(total))
            }
        }
    }

    pub(crate) fn draw_playlist(&mut self, frame: &mut Frame, area: Rect) {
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
                let needle = crate::library::normalize(&self.pl_query);
                let matched: Vec<bool> =
                    shown.clone().map(|i| !needle.is_empty() && self.pl_matches(i, &needle)).collect();
                let time_w = mmss_width(self.playlist.entries.iter().map(Entry::secs));
                let cols = [
                    Constraint::Length(1),
                    Constraint::Length(num_width as u16),
                    Constraint::Length(1),
                    Constraint::Fill(2),
                    artist_width,
                    Constraint::Length(if self.bpm_column { 3 } else { 0 }),
                    Constraint::Length(time_w),
                ];
                let w = table_widths(inner.width, &cols, 1, 0);
                let scroll = self.scroll_for("playlist", sel, focused);
                let mut moving = false;
                let entries = &self.playlist.entries[shown.clone()];
                let rows: Vec<Row> = entries.iter().zip(shown.clone()).map(|(e, i)| {
                    let is_current = Some(i) == self.playlist.current
                        && matches!(self.play_from, PlayFrom::Playlist);
                    let marker = if is_current { self.g().play } else { " " };
                    let sc = scroll.filter(|_| Some(i) == sel);
                    let (title, m1) = fit(&e.title, w[3], sc);
                    let (artist, m2) = fit(&e.artist, w[4], sc);
                    moving |= m1 || m2;
                    let title = Cell::from(title);
                    let row = Row::new(vec![
                        Cell::from(marker),
                        Cell::from(format!("{:>num_width$}", i + 1)).fg(t.dim),
                        Cell::from(track_icon(self.g(), &e.path)).fg(t.dim),
                        if matched[i - shown.start] { title.fg(t.search).bold() } else { title },
                        Cell::from(artist).fg(t.muted),
                        // The tempo as the file has it, not at the speed playing.
                        Cell::from(match self.bpms.get(&e.path) {
                            Some(Some(bpm)) => format!("{bpm:>3.0}"),
                            Some(None) => "  —".into(),
                            None => String::new(),
                        })
                        .fg(t.dim),
                        Cell::from(format!("{:>w$}", mmss(e.secs()), w = time_w as usize)).fg(t.dim),
                    ])
                    .style(stripe(t, i));
                    if picked.contains(&i) {
                        row.style(Style::new().bg(t.surface).fg(t.search).bold())
                    } else if is_current {
                        row.fg(t.playing).bold()
                    } else {
                        row
                    }
                }).collect();
                self.animating |= moving;
                let table = Table::new(rows, cols).row_highlight_style(selection(t, focused));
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
                let cols = [Constraint::Length(1), Constraint::Fill(1), Constraint::Length(9), Constraint::Length(8)];
                let w = table_widths(inner.width, &cols, 1, 0);
                let sel = self.saved_state.selected();
                let scroll = self.scroll_for("saved", sel, focused);
                let mut moving = false;
                let current = self.playlist_name.as_deref();
                let rows: Vec<Row> = self.saved.iter().enumerate().map(|(i, s)| {
                    // The one the playlist came from.
                    let here = Some(s.name.as_str()) == current;
                    let (name, m) = fit(&s.name, w[1], scroll.filter(|_| Some(i) == sel));
                    moving |= m;
                    let row = Row::new(vec![
                        Cell::from(if here { self.g().play } else { " " }),
                        Cell::from(name),
                        Cell::from(t!("{n} trk", n = s.tracks)).fg(t.muted),
                        Cell::from(hmmss(s.secs as u32)).fg(t.dim),
                    ])
                    .style(stripe(t, i));
                    if here { row.fg(t.playing).bold() } else { row }
                }).collect();
                self.animating |= moving;
                let table = Table::new(rows, cols)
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
                let time_w = mmss_width(self.play_queue.entries.iter().map(Entry::secs));
                let rows = self.play_queue.entries[shown.clone()].iter().zip(shown.clone()).map(|(e, i)| {
                    let here = playing && i == 0;
                    let row = Row::new(vec![
                        Cell::from(if here { self.g().play } else { " " }),
                        Cell::from(format!("{:>num_width$}", i + 1)).fg(t.dim),
                        Cell::from(track_icon(self.g(), &e.path)).fg(t.dim),
                        Cell::from(e.title.as_str()),
                        Cell::from(e.artist.as_str()).fg(t.muted),
                        Cell::from(format!("{:>w$}", mmss(e.secs()), w = time_w as usize)).fg(t.dim),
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
                        Constraint::Length(time_w),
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

    pub(crate) fn draw_artists(&mut self, frame: &mut Frame, artist_area: Rect) {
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
        // The highlight symbol takes 2 columns.
        let room = artist_body.width.saturating_sub(2) as usize;
        let scroll = self.scroll_for("artists", sel, focused(0));
        let mut moving = false;
        let items: Vec<ListItem> = shown.clone().map(|i| {
            let item = match i {
                0 => ListItem::new(t!("All ({n})", n = b.artists.len())),
                _ => {
                    let (name, m) = fit(&b.artists[i - 1], room, scroll.filter(|_| sel == Some(i)));
                    moving |= m;
                    ListItem::new(name)
                }
            };
            item.style(stripe(t, i))
        }).collect();
        self.animating |= moving;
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

    pub(crate) fn draw_tracks(&mut self, frame: &mut Frame, track_area: Rect) {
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
        let view = crate::ui::columns::view(track_body.width, &mut self.track_col);
        let last = view.cols.len() - 1;
        let header = view.cols.iter().enumerate().map(|(n, c)| {
            // Arrows on the edges of the scrolling part hint at hidden
            // columns; ▲ ▼ by the column the tracks are sorted by.
            let name = match c.sort() == b.track_sort {
                true => format!("{}{}", c.header(), if b.track_desc { "▼" } else { "▲" }),
                false => c.header().to_string(),
            };
            if n == crate::ui::columns::PINNED_LEFT.len() && view.more_left {
                format!("◂ {name}")
            } else if n == last - crate::ui::columns::PINNED_RIGHT.len() && view.more_right {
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
        let constraints: Vec<Constraint> = view.cols.iter().map(|c| c.constraint()).collect();
        let w = table_widths(track_body.width, &constraints, 1, 0);
        let scroll = self.scroll_for("tracks", sel, focused(2));
        let mut moving = false;
        let rows: Vec<Row> = b.tracks[shown.clone()]
            .iter()
            .zip(shown.clone())
            .map(|(&i, n)| {
                let it = &self.lib.items[i];
                let sc = scroll.filter(|_| sel == Some(n));
                // Selected in VISUAL: a highlight, and the title in the
                // VISUAL color (cells with a color of their own keep it).
                let style = if picked.contains(&n) {
                    Style::new().bg(t.surface).fg(t.search).bold()
                } else {
                    stripe(t, n)
                };
                let cells: Vec<Cell> = view.cols.iter().zip(&w).map(|(c, &cw)| {
                    let (cell, m) = c.cell_fit(it, t, cw, sc);
                    moving |= m;
                    cell
                }).collect();
                let row = Row::new(cells).style(style);
                // Mark the loaded track. Cells with their own color (artist,
                // album...) keep it, so mostly the title changes.
                if Some(&it.track.path) == loaded {
                    row.fg(t.playing).bold()
                } else {
                    row
                }
            })
            .collect();
        let table = Table::new(rows, constraints)
            .header(Row::new(header).fg(t.dim).bold())
            .row_highlight_style(selection(t, focused(2)));
        let mut state = TableState::default().with_selected(slice_state(sel, &shown));
        frame.render_stateful_widget(table, track_body, &mut state);
        self.animating |= moving;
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
}
