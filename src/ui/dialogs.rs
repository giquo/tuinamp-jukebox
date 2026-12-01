use crate::app::*;
use crate::ui::widgets::*;

use crate::ui::theme::Theme;
use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::Stylize,
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

/// A small box in the middle of the screen asking to confirm quitting.
pub(crate) fn draw_confirm_quit(t: &Theme, frame: &mut Frame, area: Rect) {
    let [row] = Layout::vertical([Constraint::Length(5)])
        .flex(Flex::Center)
        .areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(34)])
        .flex(Flex::Center)
        .areas(row);
    // Wipe what's underneath first, or the panels would show through.
    frame.render_widget(Clear, dialog);
    let block = dialog_box(t, t!(" Quit "));
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(t!("Music is playing. Quit anyway?")),
            Line::from(""),
            Line::from(vec![
                Span::from("y").fg(t.accent).bold(),
                Span::from(t!(" quit    ")).fg(t.dim),
                Span::from("n").fg(t.accent).bold(),
                Span::from(t!(" keep listening")).fg(t.dim),
            ]),
        ])
        .centered()
        .block(block),
        dialog,
    );
}

/// The Add / Edit station dialog.
pub(crate) fn draw_station_edit(t: &Theme, frame: &mut Frame, area: Rect, ed: &StationEdit) {
    let width = area.width.min(72);
    let [row] = Layout::vertical([Constraint::Length(8)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let title = if ed.index.is_some() { t!(" Edit station ") } else { t!(" Add station ") };
    let block = dialog_box(t, title)
        .title_bottom(Line::from(t!(" Tab switch · Enter save · Esc cancel ").fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let [_, name, url, _, err] = Layout::vertical([Constraint::Length(1); 5]).areas(inner);
    let field_width = inner.width.saturating_sub(10) as usize;
    frame.render_widget(field_line(t, t!("Name"), 6, &ed.name, !ed.on_url, field_width), name);
    frame.render_widget(field_line(t, t!("URL"), 6, &ed.url, ed.on_url, field_width), url);
    let hint = match &ed.error {
        Some(e) => Line::from(format!("  {e}").fg(crate::radio::art::REC_RED)),
        None if !ed.on_url && ed.name.text.is_empty() => {
            Line::from(t!("  An empty name uses the URL's host").fg(t.dim))
        }
        None => Line::from(t!("  Paste works too").fg(t.dim)),
    };
    frame.render_widget(hint, err);
}

/// `B`: A-B repeat's start and end.
pub(crate) fn draw_ab_dialog(t: &Theme, frame: &mut Frame, area: Rect, d: &AbDialog) {
    let width = area.width.min(52);
    let [row] = Layout::vertical([Constraint::Length(8)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let block = dialog_box(t, t!(" A-B repeat "))
        .title_bottom(Line::from(t!(" Tab next · Enter loop · Esc cancel ").fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let [_, a, b, _, msg, msg2] = Layout::vertical([Constraint::Length(1); 6]).areas(inner);
    let w = inner.width.saturating_sub(12) as usize;
    frame.render_widget(field_line(t, t!("From (A)"), 9, &d.a, !d.on_b, w), a);
    frame.render_widget(field_line(t, t!("To (B)"), 9, &d.b, d.on_b, w), b);
    let (line, line2) = match &d.error {
        Some(e) => (Line::from(format!("  {e}").fg(crate::radio::art::REC_RED)), Line::default()),
        None => (
            Line::from(t!("  Times like 1:23, 1:23.5 or 83 (seconds).").fg(t.dim)),
            Line::from(t!("  Both empty: A-B repeat off.").fg(t.dim)),
        ),
    };
    frame.render_widget(line, msg);
    frame.render_widget(line2, msg2);
}

/// Save as / Rename: the playlist's name.
pub(crate) fn draw_name_dialog(t: &Theme, frame: &mut Frame, area: Rect, d: &NameDialog, tracks: usize) {
    let width = area.width.min(64);
    let [row] = Layout::vertical([Constraint::Length(7)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let (title, hint) = match (&d.rename, &d.replace) {
        (_, Some(_)) => (t!(" Save playlist as "), t!(" y replace · n back ")),
        (Some(_), _) => (t!(" Rename playlist "), t!(" Enter rename · Esc cancel ")),
        (None, _) => (t!(" Save playlist as "), t!(" Enter save · Esc cancel ")),
    };
    let block = dialog_box(t, title)
        .title_bottom(Line::from(hint.fg(t.dim)).right_aligned());
    let inner = block.inner(dialog);
    frame.render_widget(block, dialog);
    let [_, field, _, msg, msg2] = Layout::vertical([Constraint::Length(1); 5]).areas(inner);
    let w = inner.width.saturating_sub(10) as usize;
    frame.render_widget(field_line(t, t!("Name"), 6, &d.field, d.replace.is_none(), w), field);
    let (line, line2) = match (&d.replace, &d.error, &d.rename) {
        (Some(other), _, _) => (
            Line::from(t!("  “{other}” already exists. Replace it?", other = other).fg(t.fg).bold()),
            Line::from(vec![
                Span::from("  y").fg(t.accent).bold(),
                Span::from(t!(" replace    ")).fg(t.dim),
                Span::from("n").fg(t.accent).bold(),
                Span::from(t!(" pick another name")).fg(t.dim),
            ]),
        ),
        (None, Some(e), _) => (Line::from(format!("  {e}").fg(crate::radio::art::REC_RED)), Line::default()),
        (None, None, Some(_)) => (Line::from(t!("  Renames the file; the tracks stay the same").fg(t.dim)), Line::default()),
        (None, None, None) => (
            Line::from(
                if tracks == 1 {
                    t!("  1 track as a .m3u8 file").to_string()
                } else {
                    t!("  {tracks} tracks as a .m3u8 file", tracks = tracks)
                }
                .fg(t.dim),
            ),
            Line::default(),
        ),
    };
    frame.render_widget(line, msg);
    frame.render_widget(line2, msg2);
}

/// "Delete this playlist?" / "Load over unsaved changes?"
pub(crate) fn draw_confirm(t: &Theme, frame: &mut Frame, area: Rect, c: &Confirm, current: Option<&str>) {
    let (title, question, detail, yes) = match c {
        Confirm::Delete(name) => (
            t!(" Delete playlist "),
            t!("Delete “{name}”?", name = name),
            t!("Its file goes; the tracks themselves stay.").to_string(),
            t!(" delete    "),
        ),
        Confirm::Load(name) => (
            t!(" Load playlist "),
            t!("Load “{name}” over the playlist?", name = name),
            t!("Unsaved changes to “{name}” are lost.", name = current.unwrap_or(t!("Untitled"))),
            t!(" load    "),
        ),
        Confirm::Close => (
            t!(" Close playlist "),
            t!("Close “{name}” without saving?", name = current.unwrap_or(t!("Untitled"))),
            t!("Its unsaved changes are lost.").to_string(),
            t!(" close    "),
        ),
    };
    let text_w = Span::from(question.as_str()).width().max(Span::from(detail.as_str()).width());
    let width = (text_w as u16 + 6).clamp(34, area.width);
    let [row] = Layout::vertical([Constraint::Length(6)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let block = dialog_box(t, title);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(question.fg(t.fg).bold()),
            Line::from(detail.fg(t.muted)),
            Line::from(""),
            Line::from(vec![
                Span::from("y").fg(t.accent).bold(),
                Span::from(yes).fg(t.dim),
                Span::from("n").fg(t.accent).bold(),
                Span::from(t!(" keep it")).fg(t.dim),
            ]),
        ])
        .centered()
        .block(block),
        dialog,
    );
}

/// "Delete this station?"
pub(crate) fn draw_confirm_delete(t: &Theme, frame: &mut Frame, area: Rect, name: &str) {
    let text = t!("Delete “{name}”?", name = name);
    let width = (Span::from(text.as_str()).width() as u16 + 6).clamp(30, area.width);
    let [row] = Layout::vertical([Constraint::Length(5)]).flex(Flex::Center).areas(area);
    let [dialog] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(row);
    frame.render_widget(Clear, dialog);
    let block = dialog_box(t, t!(" Delete station "));
    frame.render_widget(
        Paragraph::new(vec![
            Line::from(text),
            Line::from(""),
            Line::from(vec![
                Span::from("y").fg(t.accent).bold(),
                Span::from(t!(" delete    ")).fg(t.dim),
                Span::from("n").fg(t.accent).bold(),
                Span::from(t!(" keep it")).fg(t.dim),
            ]),
        ])
        .centered()
        .block(block),
        dialog,
    );
}
