//! Larry, TUInamp's sheep (art by giquo). He stands where the album art
//! goes when there's none (`draw_placeholder` in `ui/widgets.rs`), on Settings →
//! About, and over `tuinamp --version` in a terminal.

/// His rows; the third holds his eyes (see `rows`).
const ART: [&str; 5] = [
    "_╔═══════╗_",
    "\\║\\▀▀▀▀▀/║/",
    "",
    "⠛⣿█  ┬  █⣿⠛",
    "   ▀   ▀   ",
];

pub const WIDTH: u16 = 11;
pub const HEIGHT: u16 = ART.len() as u16;

/// Larry's eyes: open, closed (a blink), happy, and asleep (no music).
pub const EYES_OPEN: &str = "▌ ▐";
pub const EYES_BLINK: &str = "- -";
pub const EYES_HAPPY: &str = "^ ^";
pub const EYES_ASLEEP: &str = "U U";

/// While music plays, Larry goes round this: each look for so many
/// milliseconds. A pause, a blink, a pause, two blinks, a pause, happy.
const LOOP: [(&str, u64); 8] = [
    (EYES_OPEN, 3000),
    (EYES_BLINK, 150),
    (EYES_OPEN, 3000),
    (EYES_BLINK, 150),
    (EYES_OPEN, 150),
    (EYES_BLINK, 150),
    (EYES_OPEN, 3000),
    (EYES_HAPPY, 1500),
];

/// Larry's eyes `ms` into his loop.
pub fn eyes_at(ms: u64) -> &'static str {
    let total: u64 = LOOP.iter().map(|&(_, d)| d).sum();
    let mut at = ms % total;
    for (eyes, d) in LOOP {
        if at < d {
            return eyes;
        }
        at -= d;
    }
    EYES_OPEN
}

/// Larry with `eyes`, row by row, each `WIDTH` columns wide.
pub fn rows(eyes: &str) -> Vec<String> {
    ART.iter()
        .map(|&l| if l.is_empty() { format!("⣤⣿▀ {eyes} ▀⣿⣤") } else { l.to_string() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_all_as_wide() {
        for eyes in [EYES_OPEN, EYES_BLINK, EYES_HAPPY, EYES_ASLEEP] {
            let rows = rows(eyes);
            assert_eq!(rows.len(), HEIGHT as usize);
            assert!(rows.iter().all(|r| r.chars().count() == WIDTH as usize), "{rows:?}");
        }
    }

    #[test]
    fn loop_order() {
        assert_eq!(eyes_at(0), EYES_OPEN);
        assert_eq!(eyes_at(3000), EYES_BLINK);
        assert_eq!(eyes_at(3150 + 3000 + 150), EYES_OPEN);
        assert_eq!(eyes_at(9600), EYES_HAPPY);
        assert_eq!(eyes_at(11100), EYES_OPEN); // round again
    }
}
