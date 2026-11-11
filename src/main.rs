//! TUInamp Jukebox.
//!
//! No audio yet: the player pretends to play, advancing a timer through the
//! playlist. The library (see `library/`) and the playlist (`playlist.rs`)
//! are real; saved playlists (the Manage tab) are still fake data.

mod columns;
mod library;
mod playlist;
mod theme;

use std::{
    path::PathBuf,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use color_eyre::Result;
use library::{
    Library,
    browse::{ArtistMode, Browser},
    scan::{self, ScanEvent, ScanReport},
};
use playlist::{Entry, Playlist};
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Cell, LineGauge, List, ListItem, ListState, Paragraph, Row, Sparkline,
        Table, TableState,
    },
};
use theme::{THEMES, Theme};

// Nerd Font glyphs (Font Awesome set included in Nerd Fonts).
const ICON_PREV: &str = "\u{f048}";
const ICON_PLAY: &str = "\u{f04b}";
const ICON_PAUSE: &str = "\u{f04c}";
const ICON_STOP: &str = "\u{f04d}";
const ICON_NEXT: &str = "\u{f051}";
const ICON_SHUFFLE: &str = "\u{f074}";
const ICON_REPEAT: &str = "\u{f01e}";
const ICON_VOL: &str = "\u{f028}";
const ICON_MUTE: &str = "\u{f026}";

/// Fake saved playlists for the Manage tab: (name, tracks, length).
const SAVED: &[(&str, u32, &str)] = &[
    ("Discovery", 14, "1:00:49"),
    ("Chill evening", 32, "2:14:51"),
    ("Running", 25, "1:32:10"),
    ("90s trip-hop", 41, "3:05:44"),
];

#[derive(Clone, Copy, PartialEq)]
enum Repeat {
    Playlist,
    Single,
    Off,
}

/// Which panel receives j/k. Laid out like the screen:
///
/// ```text
///   Player          | Playlist
///   Artist | Album  | Tracks
/// ```
/// Ctrl+h/j/k/l moves between them.
#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Player,
    Playlist,
    /// 0 artist, 1 album, 2 tracks
    Library(usize),
}

struct App {
    quit: bool,
    playing: bool,
    show_remaining: bool,
    position: f64, // seconds into current track
    playlist: Playlist,
    volume: u16,
    muted: bool,
    shuffle: bool,
    repeat: Repeat,
    playlist_tab: usize, // 0 Playlist, 1 Manage, 2 Queue
    main_tab: usize,     // 0 Library, 1 Radio, 2 Youtube
    focus: Focus,
    playlist_state: TableState,
    saved_state: TableState,
    started: Instant,
    /// Index into `theme::THEMES`.
    theme: usize,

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
    db_path: PathBuf,
    roots: Vec<PathBuf>,
    /// Messages from the background scanner, while a scan is running.
    scan_rx: Option<Receiver<ScanEvent>>,
    scan_progress: Option<(usize, usize)>,
    /// One-line message shown on the right of the status bar.
    status: String,
}

impl App {
    fn new(db_path: PathBuf, roots: Vec<PathBuf>, theme: usize) -> Self {
        // Load the cached library from SQLite: instant, no files are opened.
        // Then rescan in the background to pick up changes since last time.
        let (tracks, status) =
            match library::db::open(&db_path).and_then(|c| library::db::load_all(&c)) {
                Ok(t) => (t, String::new()),
                Err(e) => (Vec::new(), format!("Library DB error: {e}")),
            };
        let lib = Library::new(tracks);
        let mut browser = Browser::new();
        browser.rebuild(&lib);
        let scan_rx = Some(scan::spawn(db_path.clone(), roots.clone()));
        Self {
            quit: false,
            playing: false,
            show_remaining: false,
            position: 0.0,
            playlist: Playlist::default(),
            volume: 70,
            muted: false,
            shuffle: false,
            repeat: Repeat::Playlist,
            playlist_tab: 0,
            main_tab: 0,
            focus: Focus::Library(0),
            playlist_state: TableState::default(),
            saved_state: TableState::default().with_selected(Some(0)),
            started: Instant::now(),
            theme,
            lib,
            browser,
            pane_states: Default::default(),
            track_state: TableState::default(),
            track_col: 0,
            searching: false,
            db_path,
            roots,
            scan_rx,
            scan_progress: Some((0, 0)),
            status,
        }
    }

    /// The current theme. `'static` because THEMES is a constant that
    /// lives for the whole program, so this borrow never ends.
    fn t(&self) -> &'static Theme {
        &THEMES[self.theme]
    }

    fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        let tick = Duration::from_millis(50);
        let mut last = Instant::now();
        while !self.quit {
            terminal.draw(|f| self.draw(f))?;
            // Wait for a key, but at most one tick, so the animation keeps going.
            if event::poll(tick)? {
                if let Event::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        self.on_key(key);
                    }
                }
            }
            self.poll_scan();
            let dt = last.elapsed().as_secs_f64();
            last = Instant::now();
            if self.playing {
                self.position += dt;
                match self.playlist.current_entry() {
                    Some(e) if self.position >= e.secs() => self.next(),
                    Some(_) => {}
                    None => self.stop(),
                }
            }
        }
        Ok(())
    }

    fn next(&mut self) {
        self.position = 0.0;
        self.playlist.next();
        self.playlist_state.select(self.playlist.current);
    }

    fn prev(&mut self) {
        self.position = 0.0;
        self.playlist.prev();
        self.playlist_state.select(self.playlist.current);
    }

    fn stop(&mut self) {
        self.playing = false;
        self.position = 0.0;
    }

    fn toggle_play(&mut self) {
        // Nothing to play on an empty playlist.
        self.playing = !self.playing && self.playlist.current.is_some();
    }

    /// Enter in the library: add what's selected to the end of the playlist,
    /// skipping tracks it already has.
    /// In the Tracks pane that's one track; in the Artist or Album pane it's
    /// every track the Tracks pane currently shows (all of the album, all of
    /// the artist, or everything matching the search).
    fn add_to_playlist(&mut self, pane: usize) {
        let b = &self.browser;
        let picked: &[usize] = if pane == 2 {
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
            ([], _) => "Nothing to add".into(),
            ([i], 1) => format!("Added “{}”", lib.items[*i].title),
            ([i], _) => format!("“{}” is already in the playlist", lib.items[*i].title),
            (_, 0) => format!("All {skipped} tracks are already in the playlist"),
            (_, n) if skipped > 0 => format!("Added {n} tracks ({skipped} already there)"),
            (_, n) => format!("Added {n} tracks"),
        };
        // Step to the next track, so pressing ⏎ repeatedly adds a run of
        // songs. Also when it was already there, so you never get stuck.
        if pane == 2 {
            self.browser.move_selection(&self.lib, 2, 1);
        }
    }

    /// d / Delete in the playlist: remove the selected row.
    fn remove_from_playlist(&mut self) {
        let Some(i) = self.playlist_state.selected() else {
            return;
        };
        let Some(title) = self.playlist.entries.get(i).map(|e| e.title.clone()) else {
            return;
        };
        if self.playlist.remove(i) {
            // It was the one in the player. Without real audio there's no
            // way to keep "playing" a track that's gone, so stop.
            self.stop();
        }
        // Keep the cursor on the same row, so pressing d again removes the
        // next one; at the end, step back onto the new last row.
        let len = self.playlist.len();
        self.playlist_state
            .select((len > 0).then(|| i.min(len - 1)));
        self.status = format!("Removed “{title}”");
    }

    /// Drain any messages the scanner thread has sent, without waiting.
    fn poll_scan(&mut self) {
        let Some(rx) = &self.scan_rx else { return };
        loop {
            match rx.try_recv() {
                Ok(ScanEvent::Progress { done, total }) => self.scan_progress = Some((done, total)),
                Ok(ScanEvent::Done { report, tracks }) => {
                    self.lib = Library::new(tracks);
                    self.browser.reload(&self.lib);
                    self.status = report_line(&report, self.lib.len());
                    self.finish_scan();
                    return;
                }
                Ok(ScanEvent::Failed(e)) => {
                    self.status = format!("Scan failed: {e}");
                    self.finish_scan();
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.status = "Scan stopped unexpectedly".into();
                    self.finish_scan();
                    return;
                }
            }
        }
    }

    fn finish_scan(&mut self) {
        self.scan_rx = None;
        self.scan_progress = None;
    }

    fn rescan(&mut self) {
        if self.scan_rx.is_none() {
            self.scan_rx = Some(scan::spawn(self.db_path.clone(), self.roots.clone()));
            self.scan_progress = Some((0, 0));
        }
    }

    fn cycle_theme(&mut self) {
        self.theme = (self.theme + 1) % THEMES.len();
        self.status = format!("Theme: {}", self.t().name);
    }

    // ───────────────────────────── input ─────────────────────────────

    /// Keys while typing a search: everything goes into the query.
    fn on_search_key(&mut self, code: KeyCode) {
        let mut query = self.browser.query.clone();
        match code {
            KeyCode::Enter => self.searching = false, // keep the filter
            KeyCode::Esc => {
                self.searching = false;
                query.clear();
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

    /// Ctrl+h/j/k/l: move focus to the panel in that direction.
    fn move_focus(&mut self, dir: char) {
        use Focus::*;
        self.focus = match (self.focus, dir) {
            (Player, 'l') => Playlist,
            (Playlist, 'h') => Player,
            (Player, 'j') => Library(0),
            (Playlist, 'j') => Library(2),
            (Library(p), 'h') => Library(p.saturating_sub(1)),
            (Library(p), 'l') => Library((p + 1).min(2)),
            // Tracks sits under the Playlist, Artist/Album under the Player.
            (Library(2), 'k') => Playlist,
            (Library(_), 'k') => Player,
            (f, _) => f,
        };
    }

    /// j/k/PgUp/PgDn/g/G: move the selection in the focused panel.
    fn scroll(&mut self, delta: isize) {
        match self.focus {
            Focus::Library(pane) => self.browser.move_selection(&self.lib, pane, delta),
            Focus::Playlist => match self.playlist_tab {
                0 => move_table(&mut self.playlist_state, self.playlist.len(), delta),
                1 => move_table(&mut self.saved_state, SAVED.len(), delta),
                _ => {} // queue: nothing selectable yet
            },
            Focus::Player => {}
        }
    }

    fn on_key(&mut self, key: KeyEvent) {
        if self.searching {
            return self.on_search_key(key.code);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l')) => self.move_focus(c),
                KeyCode::Left => self.move_focus('h'),
                KeyCode::Down => self.move_focus('j'),
                KeyCode::Up => self.move_focus('k'),
                KeyCode::Right => self.move_focus('l'),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc => self.browser.set_query(&self.lib, String::new()),
            KeyCode::Char('/') => {
                self.main_tab = 0;
                self.searching = true;
                if !matches!(self.focus, Focus::Library(_)) {
                    self.focus = Focus::Library(0);
                }
            }
            KeyCode::Char('u') => self.rescan(),
            KeyCode::Char('T') => self.cycle_theme(),
            KeyCode::Char(' ') => self.toggle_play(),
            KeyCode::Char('x') => self.stop(),
            KeyCode::Enter => {
                if let Focus::Library(pane) = self.focus {
                    self.add_to_playlist(pane);
                }
            }
            KeyCode::Char('d') | KeyCode::Delete
                if self.focus == Focus::Playlist && self.playlist_tab == 0 =>
            {
                self.remove_from_playlist()
            }
            KeyCode::Char('<') => self.prev(),
            KeyCode::Char('>') => self.next(),
            KeyCode::Char('t') => self.show_remaining = !self.show_remaining,
            KeyCode::Char('+') | KeyCode::Char('=') => self.volume = (self.volume + 5).min(100),
            KeyCode::Char('-') => self.volume = self.volume.saturating_sub(5),
            KeyCode::Char('m') => self.muted = !self.muted,
            KeyCode::Char('s') => self.shuffle = !self.shuffle,
            KeyCode::Char('r') => {
                self.repeat = match self.repeat {
                    Repeat::Playlist => Repeat::Single,
                    Repeat::Single => Repeat::Off,
                    Repeat::Off => Repeat::Playlist,
                }
            }
            KeyCode::Char('a') => self.browser.toggle_mode(&self.lib),
            KeyCode::Tab => self.playlist_tab = (self.playlist_tab + 1) % 3,
            KeyCode::Char('1') => self.main_tab = 0,
            KeyCode::Char('2') => self.main_tab = 1,
            KeyCode::Char('3') => self.main_tab = 2,
            KeyCode::Char('j') | KeyCode::Down => self.scroll(1),
            KeyCode::Char('k') | KeyCode::Up => self.scroll(-1),
            KeyCode::PageDown => self.scroll(20),
            KeyCode::PageUp => self.scroll(-20),
            KeyCode::Char('g') | KeyCode::Home => self.scroll(isize::MIN / 2),
            KeyCode::Char('G') | KeyCode::End => self.scroll(isize::MAX / 2),
            // Side-scroll the track table's columns. `draw` clamps the
            // offset to what's actually worth scrolling to.
            KeyCode::Char('h') | KeyCode::Left if self.focus == Focus::Library(2) => {
                self.track_col = self.track_col.saturating_sub(1)
            }
            KeyCode::Char('l') | KeyCode::Right if self.focus == Focus::Library(2) => {
                self.track_col += 1
            }
            _ => {}
        }
    }

    // ───────────────────────────── drawing ─────────────────────────────

    fn draw(&mut self, frame: &mut Frame) {
        let t = self.t();
        // Paint the theme's background and default text color everywhere
        // first; widgets drawn afterwards only override what they set.
        let area = frame.area();
        frame
            .buffer_mut()
            .set_style(area, Style::new().bg(t.bg).fg(t.fg));

        let [top, main, status] = Layout::vertical([
            Constraint::Length(12),
            Constraint::Min(8),
            Constraint::Length(1),
        ])
        .areas(area);
        let [player, playlist] = Layout::horizontal([Constraint::Percentage(50); 2]).areas(top);

        self.draw_player(frame, player);
        self.draw_playlist(frame, playlist);
        self.draw_main(frame, main);
        self.draw_status(frame, status);
    }

    fn draw_player(&self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let block = panel(t, " TUInamp Jukebox ", self.focus == Focus::Player);
        let inner = block.inner(area);
        frame.render_widget(block, area);

        let [head, track, seek, _, controls] = Layout::vertical([
            Constraint::Length(5),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(inner);

        // Head unit: time | visualizer | quality
        let [time, viz, quality] = Layout::horizontal([
            Constraint::Length(12),
            Constraint::Min(10),
            Constraint::Length(10),
        ])
        .spacing(1)
        .areas(head);

        let entry = self.playlist.current_entry();
        let len = entry.map_or(0.0, Entry::secs);
        let time_text = if self.show_remaining {
            format!("-{}", mmss(len - self.position))
        } else {
            mmss(self.position)
        };
        let state_icon = if self.playing { ICON_PLAY } else { ICON_PAUSE };
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(format!(" {state_icon}  {time_text}").bold().fg(t.accent)),
                Line::from(
                    if self.show_remaining {
                        "  remaining"
                    } else {
                        "  elapsed"
                    }
                    .fg(t.dim),
                ),
            ]),
            time,
        );

        frame.render_widget(
            Sparkline::default()
                .data(self.fake_spectrum(viz.width as usize))
                .max(100)
                .style(Style::new().fg(t.spectrum)),
            viz,
        );

        let bitrate = entry
            .and_then(|e| e.bitrate)
            .map(|b| format!("{b} kbps"))
            .unwrap_or_default();
        let rate = entry
            .and_then(|e| e.sample_rate)
            .map(|r| format!("{:.1} kHz", r as f64 / 1000.0))
            .unwrap_or_default();
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(bitrate.bold()),
                Line::from(rate.fg(t.dim)),
            ]),
            quality,
        );

        // Track name
        let track_line = match entry {
            Some(e) => Line::from(vec![
                Span::from(e.title.as_str()).bold(),
                Span::from(format!(" - {} - {}", e.artist, e.album)).fg(t.muted),
            ]),
            None => Line::from("Nothing loaded: add tracks from the library with ⏎".fg(t.dim)),
        };
        frame.render_widget(Paragraph::new(track_line), track);

        // Seek bar
        frame.render_widget(
            LineGauge::default()
                .ratio(if len > 0.0 {
                    (self.position / len).clamp(0.0, 1.0)
                } else {
                    0.0
                })
                .label(format!("{} / {}", mmss(self.position), mmss(len)))
                .filled_style(Style::new().fg(t.accent))
                .unfilled_style(Style::new().fg(t.dim)),
            seek,
        );

        // Controls: transport buttons | shuffle/repeat | volume
        let [buttons, modes, volume] = Layout::horizontal([
            Constraint::Length(20),
            Constraint::Length(14),
            Constraint::Min(10),
        ])
        .areas(controls);

        let play_pause = if self.playing { ICON_PAUSE } else { ICON_PLAY };
        frame.render_widget(
            Line::from(vec![
                button(t, ICON_PREV, false),
                Span::raw(" "),
                button(t, play_pause, true),
                Span::raw(" "),
                button(t, ICON_STOP, false),
                Span::raw(" "),
                button(t, ICON_NEXT, false),
            ]),
            buttons,
        );

        let repeat_label = match self.repeat {
            Repeat::Playlist => format!("{ICON_REPEAT} ALL"),
            Repeat::Single => format!("{ICON_REPEAT} 1"),
            Repeat::Off => format!("{ICON_REPEAT} OFF"),
        };
        frame.render_widget(
            Line::from(vec![
                toggle(t, ICON_SHUFFLE.to_string(), self.shuffle),
                Span::raw(" "),
                toggle(t, repeat_label, self.repeat != Repeat::Off),
            ]),
            modes,
        );

        let vol = if self.muted { 0 } else { self.volume };
        frame.render_widget(
            LineGauge::default()
                .ratio(vol as f64 / 100.0)
                .label(format!(
                    "{} {:>3}%",
                    if self.muted { ICON_MUTE } else { ICON_VOL },
                    vol
                ))
                .filled_style(Style::new().fg(t.volume))
                .unfilled_style(Style::new().fg(t.dim)),
            volume,
        );
    }

    fn draw_playlist(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = self.focus == Focus::Playlist;
        let total = (self.playlist.total_ms() / 1000) as u32;
        let block = panel(t, "", focused)
            .title(tabs(t, &["Playlist", "Manage", "Queue"], self.playlist_tab))
            .title_bottom(Line::from(" [Save] [Save as] ").left_aligned())
            .title_bottom(Line::from(" Untitled* ".fg(t.accent)).centered())
            .title_bottom(
                Line::from(format!(" {} trk · {} ", self.playlist.len(), hmmss(total)))
                    .right_aligned(),
            );
        let inner = block.inner(area);
        frame.render_widget(block, area);

        match self.playlist_tab {
            0 if self.playlist.is_empty() => centered_message(
                t,
                frame,
                inner,
                "Empty. Press ⏎ on a track, album or artist in the library to add it.",
            ),
            0 => {
                // Wide enough for the biggest row number.
                let num_width = self.playlist.len().to_string().len();
                let rows = self.playlist.entries.iter().enumerate().map(|(i, e)| {
                    let is_current = Some(i) == self.playlist.current;
                    let marker = if is_current { ICON_PLAY } else { " " };
                    let row = Row::new(vec![
                        Cell::from(marker),
                        Cell::from(format!("{:>num_width$}", i + 1)).fg(t.dim),
                        Cell::from(e.title.as_str()),
                        Cell::from(e.artist.as_str()).fg(t.muted),
                        Cell::from(mmss(e.secs())).fg(t.dim),
                    ])
                    .style(stripe(t, i));
                    if is_current {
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
                        Constraint::Fill(2),
                        Constraint::Fill(1),
                        Constraint::Length(5),
                    ],
                )
                .row_highlight_style(selection(t, focused));
                frame.render_stateful_widget(table, inner, &mut self.playlist_state);
            }
            1 => {
                let rows = SAVED.iter().enumerate().map(|(i, (n, c, d))| {
                    Row::new(vec![
                        Cell::from(*n),
                        Cell::from(format!("{c} trk")),
                        Cell::from(*d),
                    ])
                    .style(stripe(t, i))
                });
                let table = Table::new(
                    rows,
                    [
                        Constraint::Fill(1),
                        Constraint::Length(8),
                        Constraint::Length(8),
                    ],
                )
                .header(Row::new(["Name", "Tracks", "Time"]).fg(t.dim))
                .row_highlight_style(selection(t, focused));
                frame.render_stateful_widget(table, inner, &mut self.saved_state);
            }
            _ => {
                // Queue: the last two played, then the next four up.
                let entries = &self.playlist.entries;
                let cur = self.playlist.current.unwrap_or(0);
                let mut lines: Vec<Line> = entries[..cur]
                    .iter()
                    .rev()
                    .take(2)
                    .rev()
                    .map(|e| Line::from(format!("  ✓ {}", e.title)).fg(t.dim))
                    .collect();
                lines.extend(
                    entries
                        .iter()
                        .skip(cur + 1)
                        .take(4)
                        .enumerate()
                        .map(|(i, e)| Line::from(format!("  {}. {}", i + 1, e.title))),
                );
                frame.render_widget(Paragraph::new(lines), inner);
            }
        }
    }

    fn draw_main(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        // While typing a search, the whole library panel switches to the
        // search color with a thick border, so it's obvious where keys go.
        let (search, border) = if self.searching {
            (
                Line::from(vec![
                    Span::from(" SEARCH ").bg(t.search).fg(t.on_accent).bold(),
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
                    Span::from("Esc clears ").fg(t.dim),
                ]),
                Style::new().fg(t.border),
            )
        } else {
            (
                Line::from(" / search… ".fg(t.dim)),
                Style::new().fg(t.border),
            )
        };
        let block = Block::bordered()
            .border_type(if self.searching {
                BorderType::Thick
            } else {
                BorderType::Rounded
            })
            .border_style(border)
            .title(tabs(t, &["Library", "Radio", "Youtube"], self.main_tab))
            .title(search.right_aligned());
        let inner = block.inner(area);
        frame.render_widget(block, area);

        if self.main_tab != 0 {
            let msg = [
                "",
                "Radio stations: coming soon",
                "Youtube Music: coming soon",
            ][self.main_tab];
            centered_message(t, frame, inner, msg);
            return;
        }

        let [artist_area, album_area, track_area] = Layout::horizontal([
            Constraint::Percentage(22),
            Constraint::Percentage(25),
            Constraint::Percentage(53),
        ])
        .areas(inner);

        let b = &self.browser;
        let focused = |pane: usize| self.focus == Focus::Library(pane);

        // Artist pane
        let artist_title = match b.mode {
            ArtistMode::AlbumArtist => " Album Artist ",
            ArtistMode::Artist => " Artist ",
        };
        let items = std::iter::once(ListItem::new(format!("All ({})", b.artists.len())))
            .chain(b.artists.iter().map(|a| ListItem::new(a.as_str())))
            .enumerate()
            .map(|(i, item)| item.style(stripe(t, i)));
        let list = List::new(items)
            .block(panel(t, artist_title, focused(0)))
            .highlight_symbol("▸ ")
            .highlight_style(selection(t, focused(0)));
        self.pane_states[0].select(Some(b.sel[0]));
        frame.render_stateful_widget(list, artist_area, &mut self.pane_states[0]);

        // Album pane: "Discovery  2001", plus the artist when showing All.
        let show_album_artist = b.sel[0] == 0;
        let items = std::iter::once(ListItem::new(format!("All ({})", b.albums.len())))
            .chain(b.albums.iter().map(|al| {
                let mut spans = vec![Span::raw(al.name.as_str())];
                if let Some(y) = al.year {
                    spans.push(format!("  {y}").fg(t.dim));
                }
                if show_album_artist {
                    spans.push(format!("  · {}", al.album_artist).fg(t.dim));
                }
                ListItem::new(Line::from(spans))
            }))
            .enumerate()
            .map(|(i, item)| item.style(stripe(t, i)));
        let list = List::new(items)
            .block(panel(t, " Album ", focused(1)))
            .highlight_symbol("▸ ")
            .highlight_style(selection(t, focused(1)));
        self.pane_states[1].select(Some(b.sel[1]));
        frame.render_stateful_widget(list, album_area, &mut self.pane_states[1]);

        // Track pane
        let total_ms: u64 = b
            .tracks
            .iter()
            .map(|&i| self.lib.items[i].track.duration_ms as u64)
            .sum();
        let block = panel(t, " Tracks ", focused(2)).title_bottom(
            Line::from(format!(
                " {} tracks · {} ",
                b.tracks.len(),
                hmmss((total_ms / 1000) as u32)
            ))
            .right_aligned(),
        );
        if b.tracks.is_empty() {
            let msg = if self.scan_rx.is_some() && self.lib.len() == 0 {
                "Scanning your music for the first time…"
            } else if !b.query.is_empty() {
                "No matches"
            } else {
                "No tracks found"
            };
            let inner = block.inner(track_area);
            frame.render_widget(block, track_area);
            centered_message(t, frame, inner, msg);
            return;
        }
        // Inner width = pane minus its two border cells.
        let view = columns::view(track_area.width.saturating_sub(2), &mut self.track_col);
        let last = view.cols.len() - 1;
        let header = view.cols.iter().enumerate().map(|(n, c)| {
            // Arrows on the edges of the scrolling part hint at hidden columns.
            let name = c.header();
            if n == columns::PINNED_LEFT.len() && view.more_left {
                format!("◂ {name}")
            } else if n == last - columns::PINNED_RIGHT.len() && view.more_right {
                format!("{name} ▸")
            } else {
                name.to_string()
            }
        });
        let rows = b.tracks.iter().enumerate().map(|(n, &i)| {
            let it = &self.lib.items[i];
            Row::new(view.cols.iter().map(|c| c.cell(it, t))).style(stripe(t, n))
        });
        let table = Table::new(rows, view.cols.iter().map(|c| c.constraint()))
            .header(Row::new(header).fg(t.dim).bold())
            .block(block)
            .row_highlight_style(selection(t, focused(2)));
        self.track_state.select(Some(b.sel[2]));
        frame.render_stateful_widget(table, track_area, &mut self.track_state);
    }

    fn draw_status(&self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        // What Enter / d do depends on the focused panel, so say so.
        let context: &[(&str, &str)] = match self.focus {
            Focus::Library(_) => &[("⏎", "add to playlist")],
            Focus::Playlist if self.playlist_tab == 0 => &[("d", "remove")],
            _ => &[],
        };
        let (mode, mode_color, keys): (&str, _, &[(&str, &str)]) = if self.searching {
            (
                " SEARCH ",
                t.search,
                &[
                    ("type", "filter library"),
                    ("⏎", "keep filter"),
                    ("Esc", "clear"),
                ],
            )
        } else {
            (
                " NORMAL ",
                t.accent,
                &[
                    ("^hjkl", "panel"),
                    ("jk", "move"),
                    ("hl", "columns"),
                    ("/", "search"),
                    ("␣", "play/pause"),
                    ("<>", "prev/next"),
                    ("+-", "vol"),
                    ("s", "shuffle"),
                    ("r", "repeat"),
                    ("Tab", "playlist tab"),
                    ("a", "artist mode"),
                    ("u", "rescan"),
                    ("T", "theme"),
                    ("q", "quit"),
                ],
            )
        };
        let mut spans = vec![
            Span::from(mode).bg(mode_color).fg(t.on_accent).bold(),
            Span::raw(" "),
        ];
        let keys = if self.searching {
            keys
        } else {
            &[context, keys].concat()
        };
        for (k, d) in keys {
            spans.push(Span::from(*k).fg(mode_color).bold());
            spans.push(Span::from(format!(" {d}  ")).fg(t.dim));
        }

        let right = match self.scan_progress {
            Some((_, 0)) => "Scanning folders…".to_string(),
            Some((done, total)) => format!("Reading tags {done}/{total}…"),
            None => self.status.clone(),
        };
        let right = Line::from(format!("{right} ").fg(t.muted));
        let [left_area, right_area] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(right.width() as u16),
        ])
        .areas(area);
        frame.render_widget(Line::from(spans), left_area);
        frame.render_widget(right, right_area);
    }

    /// Fake spectrum: a few sine waves moving over time. Freezes when paused.
    fn fake_spectrum(&self, n: usize) -> Vec<u64> {
        let t = if self.playing {
            self.started.elapsed().as_secs_f64()
        } else {
            0.0
        };
        (0..n)
            .map(|i| {
                let x = i as f64 / n.max(1) as f64;
                let v = (x * 9.0 + t * 3.1).sin() * 0.5 + (x * 23.0 - t * 5.3).sin() * 0.3 + 0.9;
                let falloff = 1.0 - x * 0.6; // bass louder than treble
                if self.playing {
                    (v * falloff * 55.0).clamp(0.0, 100.0) as u64
                } else {
                    2
                }
            })
            .collect()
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

fn panel<'a>(t: &Theme, title: &'a str, focused: bool) -> Block<'a> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if focused { t.accent } else { t.border }))
        .title(title)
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
fn tabs(t: &Theme, names: &[&str], selected: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            spans.push(Span::from(" │ ").fg(t.dim));
        }
        let s = Span::from(name.to_string());
        spans.push(if i == selected {
            s.fg(t.accent).bold().underlined()
        } else {
            s.fg(t.muted)
        });
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
}

/// A borderless "button": glyph with a background highlight.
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

fn centered_message(t: &Theme, frame: &mut Frame, area: Rect, msg: &str) {
    let [_, mid, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(msg.fg(t.dim)).centered(), mid);
}

fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn hmmss(s: u32) -> String {
    format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

/// "Library: 8,091 tracks · 12 read · 8,079 unchanged · 352 WMA skipped · 1.2 s"
fn report_line(r: &ScanReport, total: usize) -> String {
    let mut s = format!(
        "Library: {} tracks · {} read · {} unchanged",
        total, r.read, r.unchanged
    );
    if r.removed > 0 {
        s += &format!(" · {} removed", r.removed);
    }
    if r.unreadable > 0 {
        s += &format!(" · {} unreadable", r.unreadable);
    }
    if r.unsupported > 0 {
        s += &format!(" · {} WMA skipped", r.unsupported);
    }
    s + &format!(" · {:.1} s", r.elapsed.as_secs_f64())
}

const USAGE: &str = "\
Usage: tuinamp [--theme NAME] [FOLDER...]   open the TUI, scanning FOLDERs (default: ~/Music)
       tuinamp scan [FOLDER...]             scan only, print a report, no TUI

Press T in the app to cycle themes.";

/// `tuinamp scan`: run the scanner in the terminal, without the UI.
/// Handy for testing and for timing the scan.
fn scan_only(db_path: PathBuf, roots: Vec<PathBuf>) -> Result<()> {
    eprintln!("Scanning {roots:?}\nDatabase: {}", db_path.display());
    let rx = scan::spawn(db_path, roots);
    for event in rx {
        match event {
            ScanEvent::Progress { done, total } => eprint!("\rReading tags: {done}/{total}"),
            ScanEvent::Done { report, tracks } => {
                eprintln!();
                println!("{}", report_line(&report, tracks.len()));
                return Ok(());
            }
            ScanEvent::Failed(e) => return Err(color_eyre::eyre::eyre!(e)),
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    color_eyre::install()?;

    let mut args = std::env::args().skip(1).peekable();
    let scan_mode = args.next_if(|a| a == "scan").is_some();
    let mut theme = 0;
    let mut roots = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}\nThemes: {}", theme::names());
                return Ok(());
            }
            "--theme" => {
                let name = args.next().unwrap_or_default();
                let Some(found) = theme::find(&name) else {
                    eprintln!("Unknown theme {name:?}.\nAvailable: {}", theme::names());
                    std::process::exit(2);
                };
                theme = found;
            }
            _ => roots.push(PathBuf::from(arg)),
        }
    }
    if roots.is_empty() {
        roots.push(library::default_music_dir());
    }
    let db_path = library::default_db_path();

    if scan_mode {
        return scan_only(db_path, roots);
    }
    let mut terminal = ratatui::init();
    let result = App::new(db_path, roots, theme).run(&mut terminal);
    ratatui::restore();
    result
}
