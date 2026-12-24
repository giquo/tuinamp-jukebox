use crate::app::*;
use crate::ui::widgets::*;
use crate::util::*;

use crate::app::views::now_playing::track_title_line;
use crate::playlist::Entry;
use crate::ui::theme::Theme;
use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::Paragraph,
};

/// The most cells the volume's bar takes.
const VOLUME_BAR: u16 = 12;

impl App {
    pub(crate) fn draw_player(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = self.focus == Focus::Player;
        let inner = draw_panel(t, frame, area, self.body, focused, panel(t, "", focused));
        self.hits.push((area, Hit::Panel(Focus::Player)));
        // The name on top, centered, just the letters, a row from the
        // edge; and a row free at the bottom too.
        let [_, title_bar, inner, _] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(inner);
        frame.render_widget(Line::from(t!("Tuinamp Jukebox").fg(t.accent).bold()).centered(), title_bar);
        self.hits.push((title_hit(title_bar), Hit::About));

        // revamp-ui: the head unit on top (art, visualizer, the track's
        // quality), then the seek bar the whole width, and the track and
        // the controls on one row, like the transport bar's; if they don't
        // fit in one, the track goes over the seek bar.
        let beside = track_beside(area.width);
        let (_, modes_width, _) = self.control_widths();
        let [head, track, _, seek, controls] = Layout::vertical([
            Constraint::Min(crate::ui::art::ROWS),
            Constraint::Length(u16::from(!beside)),
            Constraint::Length(1),
            Constraint::Length(SEEK_ROWS),
            Constraint::Length(1),
        ])
        .areas(inner);

        // Head unit: album art, square (cells are about twice as tall as
        // wide) and as tall as the visualizer, then the visualizer, then
        // the quality.
        // Larry (no art) gets a column more: his box's inside odd, see
        // `draw_placeholder`.
        let larry = self.radio_resume.is_some() || self.cover.is_none();
        let side = (head.height * 2 + u16::from(larry)).min(head.width.saturating_sub(11 + modes_width));
        let [cover, viz, quality] =
            Layout::horizontal([Constraint::Length(side), Constraint::Min(10), Constraint::Length(modes_width)])
                .spacing(1)
                .areas(head);
        // The quality on top, shuffle / repeat / EQ under it, a row apart
        // if there's room.
        let gap = u16::from(quality.height > 7);
        let [quality_lines, _, modes] =
            Layout::vertical([Constraint::Length(4), Constraint::Length(gap), Constraint::Length(3)]).areas(quality);
        let cover = Rect { height: cover.height.min(cover.width.div_ceil(2)), ..cover };

        self.draw_visualizer(frame, viz, focused);
        self.draw_art(frame, cover);
        // On the radio, the player shows the station instead of a track.
        let radio = self.radio_resume.is_some();
        let (bitrate, rate) = self.bitrate_rate();
        let bpm = self.bpm_label();
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(format!(" {bitrate}").bold()),
                Line::from(format!(" {rate}").fg(t.dim)),
                Line::from(format!(" {bpm}").fg(t.dim)),
                Line::from(vec![
                    Span::raw(" "),
                    Span::from(format!("{}x", if radio { 1.0 } else { self.speed }))
                        .fg(if self.speed != 1.0 && !radio { t.accent } else { t.dim }),
                    Span::from(match self.ab {
                        _ if radio => "",
                        Some((_, Some(_))) => " A-B",
                        Some((_, None)) => " A-",
                        None => "",
                    })
                    .fg(t.search),
                ]),
            ]),
            quality_lines,
        );
        self.draw_modes(frame, modes);

        self.draw_seek_or_live(frame, seek);
        if beside {
            self.draw_track_controls(frame, controls, false);
        } else {
            self.draw_track_line(frame, track);
            self.draw_controls_row(frame, controls, false);
        }
    }

    /// The visualizer in `viz`, its bars from the spectrum; a tap on it
    /// goes to the next look.
    pub(crate) fn draw_visualizer(&mut self, frame: &mut Frame, viz: Rect, focused: bool) {
        let t = self.t();
        // Before `entry` below borrows `self`, since this needs `&mut self`.
        let bars = self.spectrum_bars(self.vis.mode.bars_for(viz.width, viz.height));
        self.viz_bars = bars.iter().map(|&v| (v * 100.0) as u64).collect();
        // The visualizer fades its bars into `bg`, so give it the panel's.
        let lit;
        let vis_theme = if focused && t.base.is_some() {
            lit = Theme { bg: t.panel_focus, ..t.clone() };
            &lit
        } else {
            t
        };
        self.animating |= self.vis.draw(vis_theme, frame.buffer_mut(), viz, &bars, &self.samples);
        self.hits.push((viz, Hit::Visualizer));
    }

    /// What's playing's bitrate and sample rate (on the radio, "LIVE"),
    /// each empty if not known.
    pub(crate) fn bitrate_rate(&self) -> (String, String) {
        let radio = self.radio_resume.is_some();
        let entry = if radio { None } else { self.queue().current_entry() };
        if radio {
            let info = self.live.as_ref().map(|l| l.stream.info()).unwrap_or_default();
            (
                info.bitrate.map(|b| t!("{b} kbps", b = b)).unwrap_or_default(),
                t!("LIVE").to_string(),
            )
        } else {
            (
                entry
                    .and_then(|e| e.bitrate)
                    .map(|b| t!("{b} kbps", b = b))
                    .unwrap_or_default(),
                entry
                    .and_then(|e| e.sample_rate)
                    .map(|r| format!("{:.1} kHz", r as f64 / 1000.0))
                    .unwrap_or_default(),
            )
        }
    }

    /// The track's tempo at the speed it's playing: "124 BPM", or "— BPM"
    /// if it has no clear beat. Empty until it's known, and on the radio.
    pub(crate) fn bpm_label(&self) -> String {
        let current = if self.radio_resume.is_some() { None } else { self.queue().current_entry() };
        match (current, &self.tempo) {
            (Some(e), Some((path, bpm))) if *path == e.path => match bpm {
                Some(bpm) => format!("{:.0} BPM", bpm * self.speed),
                None => "— BPM".into(),
            },
            _ => String::new(),
        }
    }

    /// The album art filling `cover`; where there's none (or on the
    /// radio), Larry in a box as big. In Now Playing, the radio itself
    /// while a station is on, if it fits.
    pub(crate) fn draw_art(&mut self, frame: &mut Frame, cover: Rect) {
        let t = self.t();
        let radio = self.radio_resume.is_some();
        if radio && self.side.now_playing && self.draw_radio_cover(frame, cover) {
            return;
        }
        // Larry, when there's no art: asleep without music, else going
        // round his looks (so the screen keeps being drawn).
        let hop = self.larry_lift();
        let eyes = if hop.is_some() {
            crate::ui::larry::EYES_HAPPY
        } else if !self.playing {
            crate::ui::larry::EYES_ASLEEP
        } else if !self.larry_animation {
            crate::ui::larry::EYES_OPEN
        } else {
            self.animating |= radio || self.cover.is_none();
            crate::ui::larry::eyes_at(self.started.elapsed().as_millis() as u64)
        };
        // Larry is there to click: a hop.
        if radio || self.cover.is_none() {
            self.hits.push((cover, Hit::Larry));
        }
        let entry = if radio { None } else { self.queue().current_entry() };
        let lift = hop.unwrap_or(0);
        match &self.cover {
            _ if radio => draw_placeholder(t, frame, cover, self.g().radio, eyes, lift),
            // Half blocks under a dialog, so the backdrop dims them too.
            Some(c) => c.render(cover, frame.buffer_mut(), self.graphics.as_ref().filter(|_| !self.dialog_open())),
            None => {
                let icon = entry.map_or(self.g().music, |e| track_icon(self.g(), &e.path));
                draw_placeholder(t, frame, cover, icon, eyes, lift)
            }
        }
    }

    /// The Player on a short screen: the title if there's room, the seek
    /// bar (up to SEEK_ROWS) and one row with the track and the controls;
    /// if they don't fit in one, the track goes over the seek bar.
    pub(crate) fn draw_player_compact(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let focused = self.focus == Focus::Player;
        let inner = draw_panel(t, frame, area, self.body, focused, panel(t, "", focused));
        self.hits.push((area, Hit::Panel(Focus::Player)));
        let rows = inner.height;
        // Track and controls always; then the seek bar, the title, and
        // free rows between them, as the height allows.
        let beside = track_beside(area.width);
        let track_rows = u16::from(!beside);
        let fixed = 1 + track_rows;
        let title = u16::from(rows > fixed + SEEK_ROWS);
        let seek_rows = rows.saturating_sub(fixed + title).clamp(1, SEEK_ROWS);
        let used = fixed + title + seek_rows;
        let spacing = u16::from(rows >= used + fixed + title);
        // Each row but the last with its free row under it, if it's there.
        let [title_bar, _, track, _, seek, _, controls] = Layout::vertical([
            Constraint::Length(title),
            Constraint::Length(title * spacing),
            Constraint::Length(track_rows),
            Constraint::Length(track_rows * spacing),
            Constraint::Length(seek_rows),
            Constraint::Length(spacing),
            Constraint::Length(1),
        ])
        .flex(Flex::Center)
        .areas(inner);
        if title > 0 {
            frame.render_widget(Line::from(t!("Tuinamp Jukebox").fg(t.accent).bold()).centered(), title_bar);
            self.hits.push((title_hit(title_bar), Hit::About));
        }
        self.draw_seek_or_live(frame, seek);
        let track = if beside {
            self.draw_track_controls(frame, controls, true)
        } else {
            self.draw_track_line(frame, track);
            self.draw_controls_row(frame, controls, true);
            track
        };
        // As the transport bar (under the panels), its track opens Now
        // Playing.
        if self.tier.has_panels() {
            self.hits.push((track, Hit::NowPlaying));
        }
    }

    /// The Player's controls on one row: the transport buttons, shuffle /
    /// repeat / EQ (`modes`: the whole Player has them under the quality
    /// instead), and the volume with a bar lying down.
    pub(crate) fn draw_controls_row(&mut self, frame: &mut Frame, area: Rect, modes: bool) {
        let (left, hits) = self.controls_line(modes);
        line_hits(&mut self.hits, area, &left, hits);
        let left_width = left.width() as u16;
        frame.render_widget(left, area);
        self.draw_volume_right(frame, area, left_width);
    }

    /// The track on the left and the controls with the volume on the
    /// right, all on one row. Returns where the track went.
    pub(crate) fn draw_track_controls(&mut self, frame: &mut Frame, area: Rect, modes: bool) -> Rect {
        let (buttons, hits) = self.controls_line(modes);
        let buttons_width = buttons.width() as u16;
        // Room for the longest repeat label, so the buttons stay where
        // they are as it changes.
        let spare = if modes {
            let longest = Span::raw(format!("{} OFF", self.g().repeat)).width();
            longest.saturating_sub(Span::raw(self.repeat_label()).width()) as u16
        } else {
            0
        };
        let (_, _, volume_width) = self.control_widths();
        let right = buttons_width + spare + 2 + volume_width + VOLUME_BAR;
        let [track, controls] = Layout::horizontal([Constraint::Fill(1), Constraint::Length(right)])
            .spacing(2)
            .areas(area);
        self.draw_track_line(frame, track);
        line_hits(&mut self.hits, controls, &buttons, hits);
        frame.render_widget(buttons, controls);
        self.draw_volume_right(frame, controls, buttons_width);
        track
    }

    /// The transport buttons and, with `modes`, shuffle / repeat / EQ, and
    /// what a click on each does.
    fn controls_line(&self, modes: bool) -> (Line<'static>, Vec<Option<Hit>>) {
        let t = self.t();
        let g = self.g();
        let play_pause = if self.playing { g.pause } else { g.play };
        let mut spans = Vec::new();
        let mut hits = Vec::new();
        for (icon, primary, hit) in [
            (g.prev, false, Hit::Prev),
            (play_pause, true, Hit::PlayPause),
            (g.stop, false, Hit::Stop),
            (g.next, false, Hit::Next),
        ] {
            spans.extend([button(t, icon, primary), Span::raw(" ")]);
            hits.extend([Some(hit), None]);
        }
        if let Some(heart) = self.heart() {
            spans.extend([heart, Span::raw(" ")]);
            hits.extend([None, None]);
        }
        spans.push(Span::raw(" "));
        hits.push(None);
        let toggles = [
            (g.shuffle.to_string(), self.shuffle, Hit::Shuffle),
            (self.repeat_label(), self.repeat != Repeat::Off, Hit::Repeat),
            (self.eq_label(), self.eq.on, Hit::Eq),
        ];
        for (text, on, hit) in toggles.into_iter().filter(|_| modes) {
            spans.push(toggle(t, text, on));
            hits.push(Some(hit));
        }
        if modes && self.side.now_playing {
            spans.push(self.lyrics_chip());
            hits.push(Some(Hit::LyricsToggle));
        }
        (Line::from(spans), hits)
    }

    /// Now Playing's lyrics toggle.
    pub(crate) fn lyrics_chip(&self) -> Span<'static> {
        toggle(self.t(), t!("Lyrics").to_string(), self.lyrics.on)
    }

    /// The heart next to `>|`, for a YouTube song once your likes are
    /// known: red on the usual background, or white on red if you've
    /// liked it. It only shows: liking is done on YouTube.
    pub(crate) fn heart(&self) -> Option<Span<'static>> {
        let liked = self.yt_liked.as_ref()?;
        if self.radio_resume.is_some() {
            return None;
        }
        let entry = self.queue().current_entry()?;
        let track = crate::online::track_of(&entry.path).filter(|t| t.source == crate::online::Source::Youtube)?;
        let s = Span::from(format!("  {}  ", self.g().heart));
        Some(if liked.contains(&track.id) {
            s.bg(crate::radio::art::REC_RED).fg(Color::White).bold()
        } else {
            s.fg(crate::radio::art::REC_RED)
        })
    }

    /// The volume at the right of `area`, past its first `left_width`
    /// columns: its label, then a bar of what's left, up to VOLUME_BAR cells, in
    /// eighths of a cell.
    pub(crate) fn draw_volume_right(&mut self, frame: &mut Frame, area: Rect, left_width: u16) {
        let t = self.t();
        let label = format!("{} ", self.volume_label());
        let label_width = Span::raw(label.as_str()).width() as u16;
        let room = area.width.saturating_sub(left_width + 2);
        if room < label_width {
            return;
        }
        let bar_width = (room - label_width).min(VOLUME_BAR);
        let [_, label_area, bar] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(label_width), Constraint::Length(bar_width)])
                .areas(area);
        frame.render_widget(Line::from(label.fg(t.fg)), label_area);
        self.hits.push((label_area, Hit::Mute));
        if bar_width == 0 {
            return;
        }
        self.hits.push((bar, Hit::Volume));
        let vol = if self.muted { 0 } else { self.volume };
        let filled = vol as usize * bar_width as usize * 8 / 100;
        const EIGHTHS: [&str; 9] = [" ", "▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];
        let cells: Vec<Span> = (0..bar_width as usize)
            .map(|k| match filled.saturating_sub(k * 8).min(8) {
                0 => "░".fg(t.dim),
                n => EIGHTHS[n].fg(t.volume),
            })
            .collect();
        frame.render_widget(Line::from(cells), bar);
    }

    /// The track line in `track`, sliding when too long.
    pub(crate) fn draw_track_line(&mut self, frame: &mut Frame, track: Rect) {
        let t = self.t();
        let radio = self.radio_resume.is_some();
        let entry = if radio { None } else { self.queue().current_entry() };
        // Track name
        let track_line = match entry {
            _ if radio => self.radio_track_line(),
            Some(e) => track_title_line(e, t.muted),
            None => Line::from(t!("Nothing loaded: add tracks from the library with p").fg(t.dim)),
        };
        // Too long to fit: slide back and forth, resting at each end.
        let overflow = track_line.width().saturating_sub(track.width as usize);
        let offset = marquee_offset(overflow, self.marquee_start.elapsed());
        let line = Paragraph::new(track_line).scroll((0, offset));
        frame.render_widget(line, track);
        self.animating |= overflow > 0;
    }

    /// The seek bar in `seek`; on the radio, how long it's been on air.
    pub(crate) fn draw_seek_or_live(&mut self, frame: &mut Frame, seek: Rect) {
        let radio = self.radio_resume.is_some();
        let entry = if radio { None } else { self.queue().current_entry() };
        let len = entry.map_or(0.0, Entry::secs);
        // Bars grow up from the bottom row; one-line things sit there too.
        let seek_bottom = Rect { y: seek.bottom().saturating_sub(1), height: 1, ..seek };
        let wave = entry.and_then(|e| {
            let (path, w) = self.waveform.as_ref()?;
            (*path == e.path).then_some(w)
        });
        if radio {
            frame.render_widget(self.radio_live_line(seek_bottom.width as usize), seek_bottom);
        } else {
            let w = wave.cloned();
            self.draw_seek(frame, seek, len, w.as_ref());
        }
    }

    /// The seek bar, SEEK_ROWS rows tall: the track's waveform once it's
    /// known, else a plain bar on the bottom row. The time so far on the left, the
    /// length on the right, both in columns as wide as the longest time can
    /// be, so the bar doesn't change size as the numbers do.
    pub(crate) fn draw_seek(&mut self, frame: &mut Frame, area: Rect, len: f64, wave: Option<&crate::audio::waveform::Waveform>) {
        let t = self.t();
        let top = Rect { height: 1, ..area };
        let bottom = Rect { y: area.bottom().saturating_sub(1), height: 1, ..area };
        let time_text = if self.show_remaining {
            format!("-{}", mmss(len - self.position))
        } else {
            mmss(self.position)
        };
        let total = mmss(len);
        // Room for "-04:52" plus a space next to the bar.
        let label = total.chars().count() + 2;
        let width = (area.width as usize).saturating_sub(2 * label);
        let bar_x = area.x + label as u16;
        self.hits.push((
            Rect {
                x: bar_x,
                width: width as u16,
                ..area
            },
            Hit::Seek,
        ));
        frame.render_widget(
            Line::from(vec![
                Span::from(format!("{time_text:<label$}")).fg(t.accent).bold(),
                Span::raw(" ".repeat(width)),
                Span::from(format!("{total:>label$}")).fg(t.dim),
            ]),
            bottom,
        );
        let bar_row = |row: Rect| Rect {
            x: bar_x,
            width: width as u16,
            ..row
        };
        match wave {
            Some(w) => {
                let played = if len > 0.0 {
                    ((self.position / len).clamp(0.0, 1.0) * width as f64).round() as usize
                } else {
                    0
                };
                // Two bars per cell, see `wave_rows`.
                let rows = wave_rows(t, &w.columns(width * 2), played, area.height as usize);
                for (y, row) in (area.y..).zip(rows) {
                    frame.render_widget(Line::from(row), bar_row(Rect { y, ..top }));
                }
            }
            None => {
                // A local file is all there from the start, so it counts as
                // fully buffered. Youtube streams will report how far
                // they've downloaded here instead.
                let bar = seek_bar(t, width, self.position, len, len);
                frame.render_widget(Line::from(bar.to_vec()), bar_row(bottom));
            }
        }
        // After `g`: where g 0…g 9 would land, over the bar.
        if self.pending.as_deref().is_some_and(|p| self.keys.seeks_after(p))
            && len > 0.0
            && width > 0
        {
            let row = bar_row(top);
            let buf = frame.buffer_mut();
            for n in 0..10u8 {
                let x = row.x + (n as f64 / 10.0 * (width - 1) as f64).round() as u16;
                buf[(x, row.y)].set_char((b'0' + n) as char).set_fg(t.search).modifier.insert(Modifier::BOLD);
            }
        }
        // A-B repeat: A and B over the bar, where they are.
        if let Some((a, b)) = self.ab
            && len > 0.0
            && width > 0
        {
            let row = bar_row(top);
            let buf = frame.buffer_mut();
            for (secs, mark) in std::iter::once((a, 'A')).chain(b.map(|b| (b, 'B'))) {
                let x = row.x + ((secs / len).clamp(0.0, 1.0) * (width - 1) as f64).round() as u16;
                buf[(x, row.y)].set_char(mark).set_fg(t.search).modifier.insert(Modifier::BOLD);
            }
        }
    }

    /// The repeat toggle's label.
    pub(crate) fn repeat_label(&self) -> String {
        let g = self.g();
        match self.repeat {
            Repeat::Playlist => format!("{} ALL", g.repeat),
            Repeat::Single => format!("{} 1", g.repeat),
            Repeat::Off => format!("{} OFF", g.repeat),
        }
    }

    /// The EQ toggle's label: the icon and EQ, or just EQ without icons.
    pub(crate) fn eq_label(&self) -> String {
        let g = self.g();
        if g.eq == "EQ" { g.eq.to_string() } else { format!("{} EQ", g.eq) }
    }

    /// The volume's label: the speaker (or muted one) and the percentage.
    pub(crate) fn volume_label(&self) -> String {
        let g = self.g();
        let vol = if self.muted { 0 } else { self.volume };
        format!("{} {vol:>3}%", if self.muted { g.mute } else { g.vol })
    }

    /// How wide the Player's columns of controls are: the widest button
    /// (pause and play may differ), the widest of the toggles (repeat OFF)
    /// and the quality lines, and the volume label at 100%, so nothing
    /// moves as they change.
    pub(crate) fn control_widths(&self) -> (u16, u16, u16) {
        let g = self.g();
        let w = |s: &str| Span::raw(s).width() as u16;
        let transport = [g.prev, g.play, g.pause, g.stop, g.next].into_iter().map(w).max().unwrap_or(1) + 4;
        let modes = [w(g.shuffle), w(&format!("{} OFF", g.repeat)), w(&self.eq_label()), w("9999 kbps")]
            .into_iter()
            .max()
            .unwrap_or(1)
            + 2;
        let volume = w(g.vol).max(w(g.mute)) + 6;
        (transport, modes, volume)
    }

    /// Shuffle, repeat and EQ, one under the other.
    pub(crate) fn draw_modes(&mut self, frame: &mut Frame, area: Rect) {
        let t = self.t();
        let [shuffle, repeat, eq] = Layout::vertical([Constraint::Length(1); 3]).areas(area);
        let toggles = [
            (shuffle, self.g().shuffle.to_string(), self.shuffle, Hit::Shuffle),
            (repeat, self.repeat_label(), self.repeat != Repeat::Off, Hit::Repeat),
            (eq, self.eq_label(), self.eq.on, Hit::Eq),
        ];
        for (row, text, on, hit) in toggles {
            frame.render_widget(Line::from(toggle(t, text, on)), row);
            self.hits.push((row, hit));
        }
    }

    /// What the radio is doing, in a few words.
    pub(crate) fn radio_state(&self) -> &'static str {
        match &self.live {
            Some(l) if l.attached && l.stream.buffering() => t!("Buffering…"),
            Some(l) if l.attached => "",
            Some(l) if l.stream.connected() => t!("Buffering…"),
            Some(_) => t!("Connecting…"),
            None => t!("Stopped · c to play"),
        }
    }

    /// The player's track line on the radio: station, then the song.
    pub(crate) fn radio_track_line(&self) -> Line<'static> {
        let t = self.t();
        let Some(st) = &self.radio_resume else {
            return Line::default();
        };
        let song = self.live.as_ref().and_then(|l| l.stream.title());
        let after = match (self.radio_state(), song) {
            ("", Some(song)) => song,
            ("", None) => t!("no song title").into(),
            (state, _) => state.into(),
        };
        Line::from(vec![
            Span::from(st.name.clone()).bold(),
            Span::from(format!(" - {after}")).fg(t.muted),
        ])
    }

    /// Where the seek bar goes on the radio: how long it's been on air,
    /// and the recording if there is one.
    pub(crate) fn radio_live_line(&self, width: usize) -> Line<'static> {
        let t = self.t();
        let on_air = self.live.as_ref().and_then(|l| l.on_air);
        let (label, style) = match on_air {
            Some(at) => (
                format!("● LIVE {} ", clock(at.elapsed().as_secs())),
                Style::new().fg(t.accent).bold(),
            ),
            None if self.live.is_some() => (t!("◌ TUNING IN ").into(), Style::new().fg(t.dim)),
            None => (t!("■ STOPPED ").into(), Style::new().fg(t.dim)),
        };
        let rec = self
            .live
            .as_ref()
            .and_then(|l| l.stream.recording())
            .map(|r| format!(" ● REC {}", clock(r.secs)))
            .unwrap_or_default();
        let used = Span::from(label.as_str()).width() + Span::from(rec.as_str()).width();
        let rule = if on_air.is_some() { "━" } else { "─" };
        Line::from(vec![
            Span::styled(label, style),
            Span::from(rule.repeat(width.saturating_sub(used))).fg(if on_air.is_some() {
                t.volume
            } else {
                t.dim
            }),
            Span::from(rec).fg(crate::radio::art::REC_RED).bold(),
        ])
    }

    /// Real spectrum: `n` bars from 0 to 1. Leaves the newest samples in
    /// `samples` (none when nothing plays), for the scope and meter.
    pub(crate) fn spectrum_bars(&mut self, n: usize) -> Vec<f32> {
        // Paused or stopped: no samples, so the analyzer lets the bars fall.
        let rate = match &self.audio {
            Some(a) if self.playing => a.recent_samples(&mut self.samples),
            _ => {
                self.samples.clear();
                0
            }
        };
        let bars = self.analyzer.update(&self.samples, rate, n);
        // Still falling after a pause.
        self.animating |= bars.iter().any(|&v| v > 0.0);
        bars.to_vec()
    }

    /// `␣ v` or a click on the visualizer: its next look.
    pub(crate) fn next_visualizer(&mut self) {
        self.vis.mode = self.vis.mode.next();
        self.status = t!("Visualizer: {look} (␣ v for the next)", look = self.vis.mode.label());
    }
}
