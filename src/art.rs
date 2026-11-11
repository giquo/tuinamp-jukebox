//! Album art, shrunk to a handful of pixels and drawn with half blocks:
//! each terminal cell is a `▀` whose foreground is the top pixel and whose
//! background is the bottom one, so `w × h` cells show `w × 2h` pixels.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
};

use lofty::{picture::PictureType, prelude::*};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

/// Art size in cells. Cells are about twice as tall as wide, so 10 × 5
/// cells (10 × 10 pixels) looks square.
pub const COLS: u16 = 10;
pub const ROWS: u16 = 5;

/// Image files looked for next to the track when it has no embedded art.
const FOLDER_NAMES: &[&str] = &["cover", "folder", "front", "album", "albumart"];

/// A cover already shrunk to `COLS × 2·ROWS` RGB pixels, row by row.
pub struct Cover {
    pixels: Vec<[u8; 3]>,
}

impl Cover {
    /// Paint into `area` (clipped to it), top-left aligned.
    pub fn render(&self, area: Rect, buf: &mut Buffer) {
        let w = COLS as usize;
        for row in 0..ROWS.min(area.height) {
            for col in 0..COLS.min(area.width) {
                let top = self.pixels[(row as usize * 2) * w + col as usize];
                let bottom = self.pixels[(row as usize * 2 + 1) * w + col as usize];
                if let Some(cell) = buf.cell_mut((area.x + col, area.y + row)) {
                    cell.set_symbol("▀")
                        .set_fg(rgb(top))
                        .set_bg(rgb(bottom));
                }
            }
        }
    }
}

fn rgb([r, g, b]: [u8; 3]) -> Color {
    Color::Rgb(r, g, b)
}

/// Find and shrink the art for `track` on a background thread (a big JPEG
/// takes a moment to decode). The answer comes back with the track's path,
/// so a stale one can be told apart.
pub fn spawn_load(track: PathBuf) -> Receiver<(PathBuf, Option<Cover>)> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let cover = load(&track);
        let _ = tx.send((track, cover));
    });
    rx
}

fn load(track: &Path) -> Option<Cover> {
    let bytes = embedded(track).or_else(|| from_folder(track))?;
    let img = image::load_from_memory(&bytes).ok()?;
    let small = img
        .thumbnail_exact(COLS as u32, ROWS as u32 * 2)
        .into_rgb8();
    Some(Cover {
        pixels: small.pixels().map(|p| p.0).collect(),
    })
}

/// The front cover from the file's tags, or else the first picture there.
fn embedded(track: &Path) -> Option<Vec<u8>> {
    let file = lofty::read_from_path(track).ok()?;
    let tag = file.primary_tag().or_else(|| file.first_tag())?;
    let pics = tag.pictures();
    pics.iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pics.first())
        .map(|p| p.data().to_vec())
}

/// cover.jpg, Folder.png and so on, in the track's folder.
fn from_folder(track: &Path) -> Option<Vec<u8>> {
    let dir = track.parent()?;
    let mut best: Option<(usize, PathBuf)> = None;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        let (Some(stem), Some(ext)) = (path.file_stem(), path.extension()) else {
            continue;
        };
        let ext = ext.to_string_lossy().to_lowercase();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
            continue;
        }
        let stem = stem.to_string_lossy().to_lowercase();
        // Earlier names in the list win.
        if let Some(rank) = FOLDER_NAMES.iter().position(|n| *n == stem)
            && best.as_ref().is_none_or(|(r, _)| rank < *r)
        {
            best = Some((rank, path));
        }
    }
    fs::read(best?.1).ok()
}

