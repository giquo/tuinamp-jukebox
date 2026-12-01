//! Columns of the library's track table.
//!
//! Everything about a column (header, width, cell text) lives in one `match`
//! per method, so adding a column means adding one enum variant and filling
//! in each match — the compiler tells you if you forget one.
//!
//! The table scrolls sideways one column at a time, like freeze panes in a
//! spreadsheet: `#` and Title stay pinned on the left, Time on the right,
//! and the columns in `SCROLLING` slide in between.

use ratatui::{layout::Constraint, style::Stylize, widgets::Cell};

use crate::{
    library::{Item, browse::TrackSort},
    util::mmss,
    ui::theme::Theme,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Col {
    Num,
    Title,
    Artist,
    Album,
    Year,
    Genre,
    Plays,
    Bitrate,
    SampleRate,
    Time,
}

pub const PINNED_LEFT: [Col; 2] = [Col::Num, Col::Title];
pub const SCROLLING: [Col; 7] = [
    Col::Artist,
    Col::Album,
    Col::Year,
    Col::Genre,
    Col::Plays,
    Col::Bitrate,
    Col::SampleRate,
];
pub const PINNED_RIGHT: [Col; 1] = [Col::Time];

/// Title takes whatever space is left, but never less than this
/// (unless the pane is too narrow for even one scrolling column).
const TITLE_MIN: u16 = 20;
/// Gap between columns; matches `Table`'s default `column_spacing`.
const SPACING: u16 = 1;

impl Col {
    pub fn header(self) -> &'static str {
        match self {
            Col::Num => "#",
            Col::Title => t!("Title"),
            Col::Artist => t!("Artist"),
            Col::Album => t!("Album"),
            Col::Year => t!("Year"),
            Col::Genre => t!("Genre"),
            Col::Plays => t!("Plays"),
            Col::Bitrate => t!("Bitrate"),
            Col::SampleRate => t!("Rate"),
            Col::Time => t!("Time"),
        }
    }

    /// The order sorting by this column gives; `#` is play order.
    pub fn sort(self) -> TrackSort {
        match self {
            Col::Num => TrackSort::Order,
            Col::Title => TrackSort::Title,
            Col::Artist => TrackSort::Artist,
            Col::Album => TrackSort::Album,
            Col::Year => TrackSort::Year,
            Col::Genre => TrackSort::Genre,
            Col::Plays => TrackSort::Plays,
            Col::Bitrate => TrackSort::Bitrate,
            Col::SampleRate => TrackSort::SampleRate,
            Col::Time => TrackSort::Time,
        }
    }

    /// Width in terminal cells. Title is the only flexible column.
    fn width(self) -> u16 {
        match self {
            Col::Num => 4,
            Col::Title => TITLE_MIN,
            Col::Artist => 20,
            Col::Album => 22,
            Col::Year => 6,
            Col::Genre => 14,
            Col::Plays => 5,
            Col::Bitrate => 9,
            Col::SampleRate => 7,
            Col::Time => 5,
        }
    }

    pub fn constraint(self) -> Constraint {
        match self {
            Col::Title => Constraint::Fill(1),
            c => Constraint::Length(c.width()),
        }
    }

    /// The cell in a column `width` wide: the text columns cut with `…`,
    /// or sliding on the selected row (`scroll`, see `crate::util::fit`). The
    /// second value: it slides.
    pub fn cell_fit<'a>(self, it: &'a Item, t: &Theme, width: usize, scroll: Option<std::time::Duration>) -> (Cell<'a>, bool) {
        let text = match self {
            Col::Title => it.title.as_str(),
            Col::Artist => &*it.artist,
            Col::Album => &*it.album,
            Col::Genre => it.track.genre.as_deref().unwrap_or(""),
            _ => return (self.cell(it, t), false),
        };
        let (text, moving) = crate::util::fit(text, width, scroll);
        let cell = Cell::from(text);
        let cell = match self {
            Col::Artist => cell.fg(t.muted),
            Col::Album | Col::Genre => cell.fg(t.dim),
            _ => cell,
        };
        (cell, moving)
    }

    pub fn cell<'a>(self, it: &'a Item, t: &Theme) -> Cell<'a> {
        let tr = &it.track;
        match self {
            Col::Num => {
                let num = match (tr.disc, tr.track_no) {
                    (Some(d), Some(n)) if d > 1 => format!("{d}-{n:02}"),
                    (_, Some(n)) => format!("{n:>2}"),
                    _ => String::new(),
                };
                Cell::from(num).fg(t.dim)
            }
            Col::Title => Cell::from(it.title.as_str()),
            Col::Artist => Cell::from(&*it.artist).fg(t.muted),
            Col::Album => Cell::from(&*it.album).fg(t.dim),
            Col::Year => Cell::from(tr.year.map(|y| y.to_string()).unwrap_or_default()).fg(t.dim),
            Col::Genre => Cell::from(tr.genre.as_deref().unwrap_or("")).fg(t.dim),
            // Blank instead of 0, so the tracks you do play stand out.
            Col::Plays => Cell::from(match tr.play_count {
                0 => String::new(),
                n => format!("{n:>5}"),
            })
            .fg(t.muted),
            Col::Bitrate => Cell::from(
                tr.bitrate
                    .map(|b| format!("{b:>4} kbps"))
                    .unwrap_or_default(),
            )
            .fg(t.dim),
            Col::SampleRate => Cell::from(
                tr.sample_rate
                    .map(|r| format!("{:>4.1}k", r as f64 / 1000.0))
                    .unwrap_or_default(),
            )
            .fg(t.dim),
            Col::Time => Cell::from(mmss(tr.duration_ms as f64 / 1000.0)).fg(t.dim),
        }
    }
}

/// Which columns are on screen for a table `width` cells wide.
pub struct View {
    pub cols: Vec<Col>,
    /// There are hidden columns to the left / right of the scrolling part.
    pub more_left: bool,
    pub more_right: bool,
}

/// Works out the visible columns. `offset` is the index of the first
/// scrolling column shown; it's clamped here so you can't scroll past the
/// point where the last column is already visible (or at all, when
/// everything fits).
pub fn view(width: u16, offset: &mut usize) -> View {
    let used = |cols: &[Col]| cols.iter().map(|c| c.width() + SPACING).sum::<u16>();
    let budget = width.saturating_sub(used(&PINNED_LEFT) + used(&PINNED_RIGHT));

    // How many scrolling columns fit, starting at `from`.
    let fit = |from: usize| {
        let mut left = budget;
        SCROLLING[from..]
            .iter()
            .take_while(|c| {
                let w = c.width() + SPACING;
                let ok = w <= left;
                left = left.saturating_sub(w);
                ok
            })
            .count()
            .max(1) // always show at least one; Title shrinks to make room
    };

    // Furthest offset worth scrolling to: the first one where every
    // remaining column fits.
    let max_offset = (0..SCROLLING.len())
        .find(|&o| fit(o) >= SCROLLING.len() - o)
        .unwrap_or(0);
    *offset = (*offset).min(max_offset);

    let shown = fit(*offset);
    let cols = PINNED_LEFT
        .iter()
        .chain(&SCROLLING[*offset..*offset + shown])
        .chain(&PINNED_RIGHT)
        .copied()
        .collect();
    View {
        cols,
        more_left: *offset > 0,
        more_right: *offset + shown < SCROLLING.len(),
    }
}
