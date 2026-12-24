use crate::app::*;
use crate::ui::widgets::*;
use crate::util::*;

use crate::ui::glyphs::Glyphs;
use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::Stylize,
    text::{Line, Span},
    widgets::{Cell, Paragraph, Row, Table, TableState},
};

impl App {
    /// The Radio tab: the stations on top, the radio itself below.
    pub(crate) fn draw_radio(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        // Wide: stations on the left at full height, the radio beside them.
        // Otherwise the radio on top and a short stations list under it:
        // borders (if any), title and gap, then STATION_ROWS rows.
        let wide = self.screen == Screen::Wide;
        let chrome = if t.base.is_some() { 2 } else { 4 };
        let [radio_area, list_area] = if wide {
            let [list, radio] = Layout::horizontal([Constraint::Percentage(50); 2]).areas(area);
            [radio, list]
        } else {
            Layout::vertical([Constraint::Fill(1), Constraint::Length(chrome + STATION_ROWS)]).areas(area)
        };
        let focused = matches!(self.focus, Focus::Library(_));
        let n = self.stations.list.len();
        let sel = self.selected_station();
        let body = crumbed_pane(t, frame, list_area, self.body, focused, panel(t, "", focused));
        let at = position(sel.map_or(0, |i| i + 1), n);
        // The count footer only when there's room; if not, by the breadcrumb.
        let body = if wide {
            let [body, footer] =
                Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(body);
            bar(
                frame,
                footer,
                Line::default(),
                None,
                Line::from(t!("{n} stations ", n = at).fg(t.dim)),
            );
            body
        } else {
            self.crumb_count = Some(at);
            body
        };
        if n == 0 {
            centered_message(t, frame, body, t!("No stations yet. Press a to add one."));
        } else {
            let on_air = self.radio_row();
            let live = self.live.is_some();
            let shown = visible_rows(self.station_state.offset_mut(), sel, n, body.height as usize);
            // Narrow (a phone): the names alone, the addresses don't fit.
            let url_width = if body.width < 60 { Constraint::Length(0) } else { Constraint::Fill(2) };
            let cols = [Constraint::Length(1), Constraint::Fill(1), url_width];
            let w = table_widths(body.width, &cols, 1, 0);
            let scroll = self.scroll_for("stations", sel, focused);
            let mut moving = false;
            let rows: Vec<Row> = self.stations.list[shown.clone()].iter().zip(shown.clone()).map(|(st, i)| {
                let sc = scroll.filter(|_| Some(i) == sel);
                let (name, m1) = fit(&st.name, w[1], sc);
                let (url, m2) = fit(&st.url, w[2], sc);
                moving |= m1 || m2;
                let here = Some(i) == on_air;
                let marker = match (here, live) {
                    (true, true) => self.g().play,
                    (true, false) => self.g().stop,
                    _ => " ",
                };
                let row = Row::new(vec![Cell::from(marker), Cell::from(name), Cell::from(url).fg(t.dim)])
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
                    list: RowList::Stations,
                    first: shown.start,
                },
            ));
        }

        let inner = draw_panel(t, frame, radio_area, self.body, false, panel(t, "", false));
        let [head, _, inner] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(inner);
        let title_color = if t.base.is_some() { t.muted } else { t.title };
        frame.render_widget(Line::from(format!(" {}", Glyphs::title(self.g().t_on_air, t!("On air"))).fg(title_color).bold()), head);
        self.draw_radio_art(frame, inner);
    }

    /// The tabletop radio, `rows` tall at most, animated while it plays.
    fn radio_lines(&mut self, rows: u16) -> Vec<Line<'static>> {
        let t = self.t();
        let live = self.live.as_ref();
        let sounding = live.is_some_and(|l| l.attached && !l.stream.buffering());
        let ms = self.marquee_start.elapsed().as_millis();

        // The needle slides to the station's spot on the dial (or the
        // selected one's, with the radio off), and trembles a bit on air.
        let n = self.stations.list.len();
        let row = self.radio_row().or(self.selected_station());
        let target = match row {
            Some(i) if n > 1 => i as f32 / (n - 1) as f32,
            _ => 0.5,
        };
        self.needle += (target - self.needle) * 0.25;
        // Still sliding to the station picked.
        self.animating |= (target - self.needle).abs() > 0.001;
        let wobble = if sounding { (ms as f32 / 400.0).sin() * 0.015 } else { 0.0 };

        let levels: Vec<f32> = if sounding && !self.viz_bars.is_empty() {
            // The loudest of the visualizer's bars in each slice of it.
            let bars = &self.viz_bars;
            let cells = crate::radio::art::GRILLE;
            (0..cells)
                .map(|c| {
                    let start = c * bars.len() / cells;
                    let end = ((c + 1) * bars.len() / cells).max(start + 1);
                    bars[start..end].iter().copied().max().unwrap_or(0) as f32 / 100.0
                })
                .collect()
        } else {
            Vec::new()
        };
        let waves = match live {
            _ if sounding => (ms / 300 % 4) as usize,
            // Tuning in: one wave, blinking.
            Some(_) => (ms / 500 % 2) as usize,
            None => 0,
        };
        let recording = live.and_then(|l| l.stream.recording());
        let name = self
            .radio_resume
            .as_ref()
            .or(row.and_then(|i| self.stations.list.get(i)))
            .map(|s| s.name.clone());
        let overflow = name.as_ref().map_or(0, |n| {
            n.chars()
                .count()
                .saturating_sub(crate::radio::art::name_width(recording.is_some()))
        });
        self.animating |= overflow > 0;
        let scene = crate::radio::art::Scene {
            station: name.as_deref(),
            scroll: marquee_offset(overflow, self.marquee_start.elapsed()) as usize,
            needle: self.needle + wobble,
            levels: &levels,
            waves,
            on: live.is_some(),
            recording: recording.is_some(),
        };
        // Pad each row to the full width so they line up when centered.
        crate::radio::art::fit(crate::radio::art::lines(t, &scene), rows)
            .into_iter()
            .map(|l| {
                let pad = (crate::radio::art::WIDTH as usize).saturating_sub(l.width());
                let mut spans = l.spans;
                spans.push(Span::raw(" ".repeat(pad)));
                Line::from(spans)
            })
            .collect()
    }

    /// The radio in the album art's place, in Now Playing. Returns whether
    /// it fits there.
    pub(crate) fn draw_radio_cover(&mut self, frame: &mut Frame, area: Rect) -> bool {
        if !crate::radio::art::fits(area.width, area.height) {
            return false;
        }
        let lines = self.radio_lines(area.height);
        let [mid] = Layout::vertical([Constraint::Length(lines.len() as u16)]).flex(Flex::Center).areas(area);
        frame.render_widget(Paragraph::new(lines).centered(), mid);
        true
    }

    /// The radio, and what's on under it.
    pub(crate) fn draw_radio_art(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let live = self.live.as_ref();
        let recording = live.and_then(|l| l.stream.recording());

        // Under the radio: the song, details, and recording.
        let mut info = Vec::new();
        let song = live.and_then(|l| l.stream.title());
        info.push(match (self.radio_state(), song) {
            ("", Some(s)) => Line::from(format!("♪ {s}").fg(t.fg).bold()),
            ("", None) => Line::from(t!("♪ (the station sends no song titles)").fg(t.dim)),
            (_, _) if self.radio_resume.is_none() => {
                Line::from(t!("Pick a station and press Enter").fg(t.dim))
            }
            (state, _) => Line::from(state.fg(t.dim)),
        });
        if let Some(l) = live {
            let info_ = l.stream.info();
            let mut parts = Vec::new();
            if let Some(at) = l.on_air {
                parts.push(format!("on air {}", clock(at.elapsed().as_secs())));
            }
            if let Some(b) = info_.bitrate {
                parts.push(t!("{b} kbps", b = b));
            }
            if let Some(codec) = info_.codec {
                parts.push(codec);
            } else if !info_.mime.is_empty() {
                parts.push(info_.mime.clone());
            }
            info.push(Line::from(parts.join(" · ").fg(t.muted)));
        }
        info.push(match &recording {
            Some(r) => Line::from(vec![
                Span::from(format!("● REC {} ", clock(r.secs))).fg(crate::radio::art::REC_RED).bold(),
                Span::from(file_name(&r.path)).fg(t.muted),
            ]),
            None if live.is_some_and(|l| l.attached) => Line::from(
                t!("r record · R record from {minutes} min back", minutes = self.record_back_minutes).fg(t.dim),
            ),
            None => Line::default(),
        });

        let info_rows = info.len() as u16;
        let art_rows = area.height.saturating_sub(info_rows + 1).min(crate::radio::art::HEIGHT);
        let mut lines = Vec::new();
        if crate::radio::art::fits(area.width, art_rows) {
            lines = self.radio_lines(art_rows);
            lines.push(Line::default());
        }
        lines.extend(info);
        let height = (lines.len() as u16).min(area.height);
        let [mid] = Layout::vertical([Constraint::Length(height)])
            .flex(Flex::Center)
            .areas(area);
        frame.render_widget(Paragraph::new(lines).centered(), mid);
    }
}
