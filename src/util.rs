//! Small helpers with no UI: text fitting, times, file names.

use std::time::Duration;

use crate::library::scan::ScanReport;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    text::Span,
};

/// `filter`'s words (accents and case aside), each of which a row must
/// contain to show.
pub(crate) fn filter_words(filter: &str) -> Vec<String> {
    crate::library::normalize(filter).split_whitespace().map(String::from).collect()
}

pub(crate) fn matches_words(words: &[String], text: &str) -> bool {
    let text = crate::library::normalize(text);
    words.iter().all(|w| text.contains(w.as_str()))
}

/// `text` in `width` columns: as it is if it fits. If not, cut with `…`;
/// or, on the selected row of the focused list (`scroll`: since when it's
/// been selected), sliding back and forth like the Player's track line.
/// The second value: it slides (so the screen has to keep being drawn).
pub(crate) fn fit(text: &str, width: usize, scroll: Option<Duration>) -> (String, bool) {
    let full = Span::raw(text).width();
    if full <= width {
        return (text.to_string(), false);
    }
    if width == 0 {
        return (String::new(), false);
    }
    match scroll {
        Some(since) => (cols_slice(text, marquee_offset(full - width, since) as usize, width), true),
        None => (format!("{}…", cols_slice(text, 0, width - 1)), false),
    }
}

/// The part of `text` from column `skip`, `width` columns wide. A wide
/// letter (CJK) cut in two by either edge shows as a space.
pub(crate) fn cols_slice(text: &str, skip: usize, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let (mut out, mut col, mut used) = (String::new(), 0, 0);
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if col < skip {
            col += w;
            if col > skip {
                out.push_str(&" ".repeat(col - skip));
                used += col - skip;
            }
            continue;
        }
        if used + w > width {
            break;
        }
        out.push(c);
        used += w;
    }
    // Sliding: a wide letter that didn't fit at the end leaves a space,
    // so the text doesn't jiggle.
    if skip > 0 && used < width {
        out.push_str(&" ".repeat(width - used));
    }
    out
}

/// How wide a `Table`'s columns come out in `width` columns, so their
/// text can be fitted first (`fit`). `symbol`: the highlight symbol's
/// width, if the table has one.
pub(crate) fn table_widths(width: u16, cols: &[Constraint], spacing: u16, symbol: u16) -> Vec<usize> {
    Layout::horizontal(cols.to_vec())
        .spacing(spacing)
        .split(Rect::new(0, 0, width.saturating_sub(symbol), 1))
        .iter()
        .map(|r| r.width as usize)
        .collect()
}

/// How far to side-scroll text that's `overflow` columns too wide, `since`
/// it came up: rest at the start, slide to the end, rest, slide back.
pub(crate) fn marquee_offset(overflow: usize, since: Duration) -> u16 {
    const STEP_MS: u128 = 250;
    const REST: usize = 8; // steps, i.e. 2 s
    if overflow == 0 {
        return 0;
    }
    let cycle = 2 * (overflow + REST);
    let t = (since.as_millis() / STEP_MS) as usize % cycle;
    let offset = if t < REST {
        0
    } else if t < REST + overflow {
        t - REST
    } else if t < 2 * REST + overflow {
        overflow
    } else {
        cycle - t
    };
    offset as u16
}

pub(crate) fn mmss(secs: f64) -> String {
    let s = secs.max(0.0) as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// How wide a column of `mmss` times has to be for the longest of `secs`:
/// 5 ("59:59"), and more for a mix of 100 minutes or more ("108:21"), so
/// it isn't cut short.
pub(crate) fn mmss_width(secs: impl IntoIterator<Item = f64>) -> u16 {
    let longest = secs.into_iter().fold(0.0, f64::max);
    mmss(longest).chars().count().max(5) as u16
}

/// "1:23", "01:23.5", "1:02:03" or plain seconds ("83") → seconds.
pub(crate) fn parse_time(text: &str) -> Option<f64> {
    let mut secs = 0.0;
    for part in text.trim().split(':') {
        let n: f64 = part.trim().parse().ok().filter(|n: &f64| *n >= 0.0)?;
        secs = secs * 60.0 + n;
    }
    Some(secs)
}

pub(crate) fn hmmss(s: u32) -> String {
    format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

/// "4:05", or "1:04:05" past an hour.
pub(crate) fn clock(s: u64) -> String {
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// A file's modification time (seconds) and size, to tell when a cached
/// waveform is out of date.
pub(crate) fn fingerprint(p: &std::path::Path) -> Option<(i64, i64)> {
    let m = std::fs::metadata(p).ok()?;
    let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    Some((mtime, m.len() as i64))
}

pub(crate) fn file_name(p: &std::path::Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// "Library: 8,091 tracks · 12 read · 8,079 unchanged · 352 WMA skipped · 1.2 s"
pub(crate) fn report_line(r: &ScanReport, total: usize) -> String {
    let mut s = t!(
        "Library: {total} tracks · {read} read · {unchanged} unchanged",
        total = total,
        read = r.read,
        unchanged = r.unchanged
    );
    if r.removed > 0 {
        s += &t!(" · {n} removed", n = r.removed);
    }
    if r.unreadable > 0 {
        s += &t!(" · {n} unreadable", n = r.unreadable);
    }
    if r.unsupported > 0 {
        s += &t!(" · {n} WMA skipped", n = r.unsupported);
    }
    s + &format!(" · {:.1} s", r.elapsed.as_secs_f64())
}

/// "0.1.0 (linux-x86_64)": the version from Cargo.toml, which cargo hands
/// to the compiler, and the platform as `build.sh` names the binaries.
pub(crate) fn version() -> String {
    use std::env::consts::{ARCH, OS};
    format!("{} ({OS}-{ARCH})", env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn time_columns_fit_long_mixes() {
        assert_eq!(mmss_width([]), 5);
        assert_eq!(mmss_width([215.0, 5999.0]), 5, "99:59");
        assert_eq!(mmss_width([215.0, 6501.0]), 6, "108:21");
        assert_eq!(mmss_width([60000.0]), 7, "1000:00");
    }

    #[test]
    fn times_parse() {
        assert_eq!(parse_time("83"), Some(83.0));
        assert_eq!(parse_time("1:23"), Some(83.0));
        assert_eq!(parse_time(" 01:23.5 "), Some(83.5));
        assert_eq!(parse_time("1:02:03"), Some(3723.0));
        assert_eq!(parse_time("1:x"), None);
        assert_eq!(parse_time(""), None);
        assert_eq!(parse_time("-3"), None);
    }

    #[test]
    fn youtube_filter_words() {
        let words = filter_words("  Café  JAZZ ");
        assert_eq!(words, ["cafe", "jazz"]);
        assert!(matches_words(&words, "Late night jazz at the Café"));
        assert!(!matches_words(&words, "Jazz classics"));
        assert!(matches_words(&filter_words(""), "anything"));
    }

    #[test]
    fn fit_cuts_or_slides() {
        assert_eq!(fit("short", 10, None), ("short".into(), false));
        assert_eq!(fit("a long playlist name", 10, None), ("a long pl…".into(), false));
        // Selected: at the start for the first 2 s, then sliding.
        assert_eq!(fit("a long playlist name", 10, Some(Duration::ZERO)), ("a long pla".into(), true));
        assert_eq!(fit("a long playlist name", 10, Some(Duration::from_millis(2250))), (" long play".into(), true));
        // Wide letters count as two columns.
        assert_eq!(fit("한국어노래", 6, None), ("한국…".into(), false));
        assert_eq!(cols_slice("한국어", 1, 4), " 국 ".to_string());
    }
}
