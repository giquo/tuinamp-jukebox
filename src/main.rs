//! TUInamp Jukebox: UI skeleton.
//!
//! No audio yet. Everything here is fake data, just to see the layout
//! (based on layout-mockup.md v2) and try some Ratatui widgets.

use std::time::{Duration, Instant};

use color_eyre::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, Event, KeyCode, KeyEventKind},
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Cell, LineGauge, List, ListItem, ListState, Paragraph, Row, Sparkline,
        Table, TableState,
    },
};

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

const ACCENT: Color = Color::Cyan;
const DIM: Color = Color::DarkGray;

/// Fake playlist: (title, artist, seconds)
const TRACKS: &[(&str, &str, u32)] = &[
    ("One More Time", "Daft Punk", 320),
    ("Aerodynamic", "Daft Punk", 207),
    ("Digital Love", "Daft Punk", 298),
    ("Harder, Better, Faster, Stronger", "Daft Punk", 224),
    ("Crescendolls", "Daft Punk", 211),
    ("Nightvision", "Daft Punk", 104),
    ("Superheroes", "Daft Punk", 237),
    ("High Life", "Daft Punk", 201),
    ("Something About Us", "Daft Punk", 231),
    ("Voyager", "Daft Punk", 227),
    ("Veridis Quo", "Daft Punk", 345),
    ("Short Circuit", "Daft Punk", 206),
    ("Face to Face", "Daft Punk", 238),
    ("Too Long", "Daft Punk", 600),
];
const ARTISTS: &[&str] = &[
    "All (128)", "Air", "Boards of Canada", "Daft Punk", "Justice", "Massive Attack",
    "Portishead", "Röyksopp", "Sigur Rós", "Zero 7",
];
const ALBUMS: &[&str] = &["All (4)", "Homework (1997)", "Discovery (2001)", "Human After All (2005)", "Random Access Memories (2013)"];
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

struct App {
    quit: bool,
    playing: bool,
    show_remaining: bool,
    position: f64, // seconds into current track
    current: usize,
    volume: u16,
    muted: bool,
    shuffle: bool,
    repeat: Repeat,
    playlist_tab: usize, // 0 Playlist, 1 Manage, 2 Queue
    main_tab: usize,     // 0 Library, 1 Radio, 2 Youtube
    focus: usize,        // focused library pane: 0 artist, 1 album, 2 tracks
    panes: [ListState; 3],
    playlist_state: TableState,
    album_artist: bool, // Album Artist vs Artist toggle
    started: Instant,
}

impl App {
    fn new() -> Self {
        Self {
            quit: false,
            playing: true,
            show_remaining: false,
            position: 0.0,
            current: 2,
            volume: 70,
            muted: false,
            shuffle: false,
            repeat: Repeat::Playlist,
            playlist_tab: 0,
            main_tab: 0,
            focus: 0,
            panes: [
                ListState::default().with_selected(Some(3)),
                ListState::default().with_selected(Some(2)),
                ListState::default().with_selected(Some(0)),
            ],
            playlist_state: TableState::default().with_selected(Some(2)),
            album_artist: true,
            started: Instant::now(),
        }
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
                        self.on_key(key.code);
                    }
                }
            }
            let dt = last.elapsed().as_secs_f64();
            last = Instant::now();
            if self.playing {
                self.position += dt;
                if self.position >= TRACKS[self.current].2 as f64 {
                    self.next();
                }
            }
        }
        Ok(())
    }

    fn next(&mut self) {
        self.position = 0.0;
        self.current = (self.current + 1) % TRACKS.len();
        self.playlist_state.select(Some(self.current));
    }

    fn prev(&mut self) {
        self.position = 0.0;
        self.current = (self.current + TRACKS.len() - 1) % TRACKS.len();
        self.playlist_state.select(Some(self.current));
    }

    fn on_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Char(' ') => self.playing = !self.playing,
            KeyCode::Char('x') => {
                self.playing = false;
                self.position = 0.0;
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
            KeyCode::Char('a') => self.album_artist = !self.album_artist,
            KeyCode::Tab => self.playlist_tab = (self.playlist_tab + 1) % 3,
            KeyCode::Char('1') => self.main_tab = 0,
            KeyCode::Char('2') => self.main_tab = 1,
            KeyCode::Char('3') => self.main_tab = 2,
            KeyCode::Char('h') | KeyCode::Left => self.focus = self.focus.saturating_sub(1),
            KeyCode::Char('l') | KeyCode::Right => self.focus = (self.focus + 1).min(2),
            KeyCode::Char('j') | KeyCode::Down => self.panes[self.focus].select_next(),
            KeyCode::Char('k') | KeyCode::Up => self.panes[self.focus].select_previous(),
            _ => {}
        }
    }

    // ───────────────────────────── drawing ─────────────────────────────

    fn draw(&mut self, frame: &mut Frame) {
        let [top, main, status] = Layout::vertical([
            Constraint::Length(12),
            Constraint::Min(8),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        let [player, playlist] =
            Layout::horizontal([Constraint::Percentage(50); 2]).areas(top);

        self.draw_player(frame, player);
        self.draw_playlist(frame, playlist);
        self.draw_main(frame, main);
        draw_status(frame, status);
    }

    fn draw_player(&self, frame: &mut Frame, area: Rect) {
        let block = panel(" TUInamp Jukebox ", true);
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

        let len = TRACKS[self.current].2 as f64;
        let time_text = if self.show_remaining {
            format!("-{}", mmss(len - self.position))
        } else {
            mmss(self.position)
        };
        let state_icon = if self.playing { ICON_PLAY } else { ICON_PAUSE };
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(format!(" {state_icon}  {time_text}").bold().fg(ACCENT)),
                Line::from(if self.show_remaining { "  remaining" } else { "  elapsed" }.fg(DIM)),
            ]),
            time,
        );

        frame.render_widget(
            Sparkline::default()
                .data(self.fake_spectrum(viz.width as usize))
                .max(100)
                .style(Style::new().fg(Color::Green)),
            viz,
        );

        frame.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from("320 kbps".bold()),
                Line::from("44.1 kHz".fg(DIM)),
                Line::from("stereo".fg(DIM)),
            ]),
            quality,
        );

        // Track name
        let (title, artist, _) = TRACKS[self.current];
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::from(title).bold(),
                Span::from(format!(" - {artist} - Discovery")).fg(Color::Gray),
            ])),
            track,
        );

        // Seek bar
        frame.render_widget(
            LineGauge::default()
                .ratio((self.position / len).clamp(0.0, 1.0))
                .label(format!("{} / {}", mmss(self.position), mmss(len)))
                .filled_style(Style::new().fg(ACCENT))
                .unfilled_style(Style::new().fg(DIM)),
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
                button(ICON_PREV, false),
                Span::raw(" "),
                button(play_pause, true),
                Span::raw(" "),
                button(ICON_STOP, false),
                Span::raw(" "),
                button(ICON_NEXT, false),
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
                toggle(ICON_SHUFFLE.to_string(), self.shuffle),
                Span::raw(" "),
                toggle(repeat_label, self.repeat != Repeat::Off),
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
                .filled_style(Style::new().fg(Color::Yellow))
                .unfilled_style(Style::new().fg(DIM)),
            volume,
        );
    }

    fn draw_playlist(&mut self, frame: &mut Frame, area: Rect) {
        let total: u32 = TRACKS.iter().map(|t| t.2).sum();
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(Color::Gray))
            .title(tabs(&["Playlist", "Manage", "Queue"], self.playlist_tab))
            .title_bottom(Line::from(" [Save] [Save as] ").left_aligned())
            .title_bottom(Line::from(" Discovery* ".fg(ACCENT)).centered())
            .title_bottom(
                Line::from(format!(" {} trk · {} ", TRACKS.len(), hmmss(total))).right_aligned(),
            );
        let inner = block.inner(area);
        frame.render_widget(block, area);

        match self.playlist_tab {
            0 => {
                let rows = TRACKS.iter().enumerate().map(|(i, (t, a, d))| {
                    let marker = if i == self.current { ICON_PLAY } else { " " };
                    let row = Row::new(vec![
                        Cell::from(marker),
                        Cell::from(format!("{:>2}", i + 1)),
                        Cell::from(*t),
                        Cell::from(*a),
                        Cell::from(mmss(*d as f64)),
                    ]);
                    if i == self.current {
                        row.fg(ACCENT).bold()
                    } else {
                        row
                    }
                });
                let table = Table::new(
                    rows,
                    [
                        Constraint::Length(1),
                        Constraint::Length(2),
                        Constraint::Fill(2),
                        Constraint::Fill(1),
                        Constraint::Length(5),
                    ],
                )
                .row_highlight_style(Style::new().bg(Color::Rgb(40, 40, 60)));
                frame.render_stateful_widget(table, inner, &mut self.playlist_state);
            }
            1 => {
                let rows = SAVED.iter().map(|(n, c, d)| {
                    Row::new(vec![Cell::from(*n), Cell::from(format!("{c} trk")), Cell::from(*d)])
                });
                let table = Table::new(
                    rows,
                    [Constraint::Fill(1), Constraint::Length(8), Constraint::Length(8)],
                )
                .header(Row::new(["Name", "Tracks", "Time"]).fg(DIM));
                frame.render_widget(table, inner);
            }
            _ => {
                let mut lines: Vec<Line> = TRACKS[..self.current]
                    .iter()
                    .rev()
                    .take(2)
                    .rev()
                    .map(|(t, _, _)| Line::from(format!("  ✓ {t}")).fg(DIM))
                    .collect();
                lines.extend(
                    TRACKS[self.current + 1..]
                        .iter()
                        .take(4)
                        .enumerate()
                        .map(|(i, (t, _, _))| Line::from(format!("  {}. {t}", i + 1))),
                );
                frame.render_widget(Paragraph::new(lines), inner);
            }
        }
    }

    fn draw_main(&mut self, frame: &mut Frame, area: Rect) {
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(Color::Gray))
            .title(tabs(&["Library", "Radio", "Youtube"], self.main_tab))
            .title(Line::from(" / search… ".fg(DIM)).right_aligned());
        let inner = block.inner(area);
        frame.render_widget(block, area);

        if self.main_tab != 0 {
            let msg = ["", "Radio stations: coming soon", "Youtube Music: coming soon"][self.main_tab];
            let [_, mid, _] =
                Layout::vertical([Constraint::Fill(1), Constraint::Length(1), Constraint::Fill(1)])
                    .areas(inner);
            frame.render_widget(Paragraph::new(msg.fg(DIM)).centered(), mid);
            return;
        }

        let cols: [Rect; 3] = Layout::horizontal([
            Constraint::Percentage(25),
            Constraint::Percentage(25),
            Constraint::Percentage(50),
        ])
        .areas(inner);

        let artist_title = if self.album_artist { " Album Artist " } else { " Artist " };
        let track_items: Vec<String> = TRACKS
            .iter()
            .enumerate()
            .map(|(i, (t, _, d))| format!("{:>2}  {t:<34} {}", i + 1, mmss(*d as f64)))
            .collect();
        let data: [(&str, Vec<String>); 3] = [
            (artist_title, ARTISTS.iter().map(|s| s.to_string()).collect()),
            (" Album ", ALBUMS.iter().map(|s| s.to_string()).collect()),
            (" Tracks ", track_items),
        ];

        for (i, (title, items)) in data.into_iter().enumerate() {
            let focused = self.focus == i;
            let list = List::new(items.into_iter().map(ListItem::new))
                .block(panel(title, focused))
                .highlight_symbol("▸ ")
                .highlight_style(if focused {
                    Style::new().bg(ACCENT).fg(Color::Black).add_modifier(Modifier::BOLD)
                } else {
                    Style::new().fg(ACCENT)
                });
            frame.render_stateful_widget(list, cols[i], &mut self.panes[i]);
        }
    }

    /// Fake spectrum: a few sine waves moving over time. Freezes when paused.
    fn fake_spectrum(&self, n: usize) -> Vec<u64> {
        let t = if self.playing { self.started.elapsed().as_secs_f64() } else { 0.0 };
        (0..n)
            .map(|i| {
                let x = i as f64 / n.max(1) as f64;
                let v = (x * 9.0 + t * 3.1).sin() * 0.5 + (x * 23.0 - t * 5.3).sin() * 0.3 + 0.9;
                let falloff = 1.0 - x * 0.6; // bass louder than treble
                if self.playing { (v * falloff * 55.0).clamp(0.0, 100.0) as u64 } else { 2 }
            })
            .collect()
    }
}

// ───────────────────────────── helpers ─────────────────────────────

fn panel(title: &str, focused: bool) -> Block<'_> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if focused { ACCENT } else { Color::Gray }))
        .title(title)
}

/// Tabs rendered inside a border title: " Playlist │ Manage │ Queue "
fn tabs(names: &[&str], selected: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            spans.push(Span::from(" │ ").fg(DIM));
        }
        let s = Span::from(name.to_string());
        spans.push(if i == selected { s.fg(ACCENT).bold().underlined() } else { s.fg(Color::Gray) });
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
}

/// A borderless "button": glyph with a background highlight.
fn button(icon: &str, primary: bool) -> Span<'static> {
    let s = Span::from(format!("  {icon}  "));
    if primary { s.bg(ACCENT).fg(Color::Black) } else { s.bg(Color::Rgb(50, 50, 50)) }
}

fn toggle(label: String, on: bool) -> Span<'static> {
    let s = Span::from(format!(" {label} "));
    if on { s.fg(ACCENT).bold() } else { s.fg(DIM) }
}

fn draw_status(frame: &mut Frame, area: Rect) {
    let keys = [
        ("␣", "play/pause"), ("x", "stop"), ("<>", "prev/next"), ("t", "time"),
        ("+-", "vol"), ("m", "mute"), ("s", "shuffle"), ("r", "repeat"),
        ("Tab", "playlist tab"), ("1-3", "main tab"), ("hjkl", "move"), ("a", "artist mode"), ("q", "quit"),
    ];
    let mut spans = vec![Span::from(" NORMAL ").bg(ACCENT).fg(Color::Black).bold(), Span::raw(" ")];
    for (k, d) in keys {
        spans.push(Span::from(k).fg(ACCENT).bold());
        spans.push(Span::from(format!(" {d}  ")).fg(DIM));
    }
    frame.render_widget(Line::from(spans), area);
}

fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn hmmss(s: u32) -> String {
    format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

fn main() -> Result<()> {
    color_eyre::install()?;
    let mut terminal = ratatui::init();
    let result = App::new().run(&mut terminal);
    ratatui::restore();
    result
}
