//! Album art. In kitty (or Ghostty) and in sixel terminals such as foot, as
//! real pixels (see `graphics_picker`); elsewhere shrunk to a handful of pixels and drawn
//! with half blocks: each terminal cell is a `▀` whose foreground is the
//! top pixel and whose background is the bottom one, so `w × h` cells show
//! `w × 2h` pixels.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Sender, TryRecvError};

use image::{DynamicImage, RgbImage, imageops::FilterType};
use lofty::{picture::PictureType, prelude::*};
use ratatui::{
    buffer::Buffer,
    layout::{Rect, Size},
    style::Color,
    widgets::Widget,
};
use ratatui_image::{
    Image, Resize,
    picker::{Picker, ProtocolType, cap_parser::QueryStdioOptions},
    protocol::Protocol,
};

/// The smallest the art gets, in cells. Cells are about twice as tall as
/// wide, so 10 × 5 cells (10 × 10 pixels) looks square.
pub const ROWS: u16 = 5;

/// Pixels a side the cover is kept at; it's shrunk to the cells it gets.
/// Enough for kitty's real pixels at a large Player.
const SOURCE: u32 = 512;

/// Ask the terminal (once, at startup) whether it draws images, kitty's
/// graphics protocol or sixel, and its cell size in pixels. None elsewhere:
/// half blocks.
///
/// Images like these are drawn outside ratatui's cells, so while a dialog
/// is open the art is drawn in half blocks instead (see `dialog_open`
/// users in the draw code).
///
/// Only asked where the environment says kitty (or Ghostty, which speaks
/// it too) or foot, or any TERM naming sixel, or inside tmux with its
/// `allow-passthrough` on (tmux then passes the images to the terminal
/// it runs in). Elsewhere the wait for an answer could hold up the start.
pub fn graphics_picker() -> Option<Picker> {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let term = var("TERM");
    let kitty = !var("KITTY_WINDOW_ID").is_empty()
        || term.contains("kitty")
        || var("TERM_PROGRAM").eq_ignore_ascii_case("ghostty");
    // foot's TERM is `foot` or `foot-extra`; inside tmux it's tmux's own.
    let sixel = term.starts_with("foot") || term.contains("sixel");
    let tmux = !var("TMUX").is_empty() && tmux_passthrough_on();
    if !kitty && !sixel && !tmux {
        return None;
    }
    let options = QueryStdioOptions { timeout: Duration::from_millis(500), ..Default::default() };
    let picker = Picker::from_query_stdio_with_options(options).ok()?;
    matches!(picker.protocol_type(), ProtocolType::Kitty | ProtocolType::Sixel).then_some(picker)
}

/// Whether tmux, this window's, lets programs pass data through to the
/// terminal (`set -g allow-passthrough on`, or per window). Asked once at
/// startup, inside tmux only.
fn tmux_passthrough_on() -> bool {
    // `-A` gives the value the window inherits from the global setting
    // (a plain `-wv` is empty unless the window sets it); older tmux
    // without `-A` gets the global value.
    let read = |args: &[&str]| {
        std::process::Command::new("tmux")
            .arg("show-options")
            .args(args)
            .arg("allow-passthrough")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };
    let mut value = read(&["-Awv"]);
    if value.is_empty() {
        value = read(&["-gwv"]);
    }
    value == "on"
}

/// The name of the protocol a picker draws with, for the settings and
/// the info line.
pub fn graphics_name(picker: Option<&Picker>) -> &'static str {
    match picker.map(Picker::protocol_type) {
        Some(ProtocolType::Kitty) => "kitty",
        Some(ProtocolType::Sixel) => "sixel",
        _ => "",
    }
}

/// Image files looked for next to the track when it has no embedded art.
const FOLDER_NAMES: &[&str] = &["cover", "folder", "front", "album", "albumart"];

/// A cover shrunk to `SOURCE` pixels a side, and what it was last drawn
/// as (half blocks, or a kitty or sixel image), so it's only resized again
/// when the Player is.
pub struct Cover {
    source: RgbImage,
    fitted: RefCell<Option<RgbImage>>,
    graphics: RefCell<Option<(Size, Protocol)>>,
}

impl Cover {
    /// Paint filling `area`: with `graphics`, as an image; else in half
    /// blocks, `width × 2·height` pixels.
    pub fn render(&self, area: Rect, buf: &mut Buffer, graphics: Option<&Picker>) {
        if let Some(picker) = graphics
            && self.render_graphics(area, buf, picker)
        {
            return;
        }
        self.render_blocks(area, buf);
    }

    /// As an image (kitty or sixel), sent to the terminal once per size.
    /// False if it couldn't be made.
    fn render_graphics(&self, area: Rect, buf: &mut Buffer, picker: &Picker) -> bool {
        let size = area.as_size();
        let mut graphics = self.graphics.borrow_mut();
        if graphics.as_ref().is_none_or(|(s, _)| *s != size) {
            let img = DynamicImage::ImageRgb8(self.source.clone());
            *graphics = picker
                .new_protocol(img, size, Resize::Scale(Some(FilterType::Triangle)))
                .ok()
                .map(|p| (size, p));
        }
        match graphics.as_ref() {
            Some((_, protocol)) => {
                Image::new(protocol).render(area, buf);
                true
            }
            None => false,
        }
    }

    fn render_blocks(&self, area: Rect, buf: &mut Buffer) {
        let (w, h) = (area.width as u32, area.height as u32 * 2);
        if w == 0 || h == 0 {
            return;
        }
        let mut fitted = self.fitted.borrow_mut();
        if fitted.as_ref().is_none_or(|f| f.dimensions() != (w, h)) {
            *fitted = Some(image::imageops::resize(&self.source, w, h, FilterType::Triangle));
        }
        let img = fitted.as_ref().expect("just fitted");
        for row in 0..area.height {
            for col in 0..area.width {
                let top = img.get_pixel(col as u32, row as u32 * 2).0;
                let bottom = img.get_pixel(col as u32, row as u32 * 2 + 1).0;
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
    load_at(track, SOURCE)
}

/// The art shrunk to `size` pixels a side.
fn load_at(track: &Path, size: u32) -> Option<Cover> {
    let bytes = embedded(track).or_else(|| from_folder(track))?;
    let img = image::load_from_memory(&bytes).ok()?;
    Some(Cover {
        source: img.thumbnail_exact(size, size).into_rgb8(),
        fitted: RefCell::new(None),
        graphics: RefCell::new(None),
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

/// Pixels a side of an album view cover: small, as many show at once.
const ALBUM_SOURCE: u32 = 128;

/// Album view covers kept; past it, the ones off screen go.
const ALBUM_KEEP: usize = 120;

/// An album, as the album view tells them apart: album artist and title.
pub type AlbumKey = (std::sync::Arc<str>, std::sync::Arc<str>);

/// The album view's covers: read one at a time on a thread of their own,
/// only for the albums on screen, and only so many kept.
pub struct AlbumArt {
    covers: HashMap<AlbumKey, Option<Cover>>,
    /// Asked for and not in yet.
    pending: HashSet<AlbumKey>,
    tx: Sender<(AlbumKey, PathBuf)>,
    rx: Receiver<(AlbumKey, Option<Cover>)>,
}

impl AlbumArt {
    pub fn new() -> Self {
        let (tx, jobs) = mpsc::channel::<(AlbumKey, PathBuf)>();
        let (done, rx) = mpsc::channel();
        thread::spawn(move || {
            // The latest asked for first: after scrolling past many, the
            // ones on screen don't wait for those gone by.
            let mut waiting = Vec::new();
            while let Some((key, track)) = waiting.pop().or_else(|| jobs.recv().ok()) {
                if done.send((key, load_at(&track, ALBUM_SOURCE))).is_err() {
                    break;
                }
                waiting.extend(jobs.try_iter());
            }
        });
        Self { covers: HashMap::new(), pending: HashSet::new(), tx, rx }
    }

    /// The album's cover: `None` while it's being read, `Some(None)` if it
    /// has none. The first time, it's asked for, from `track`.
    pub fn get(&mut self, key: &AlbumKey, track: &Path) -> Option<Option<&Cover>> {
        if !self.covers.contains_key(key) {
            if self.pending.insert(key.clone()) {
                let _ = self.tx.send((key.clone(), track.to_path_buf()));
            }
            return None;
        }
        self.covers.get(key).map(Option::as_ref)
    }

    /// Take in covers that are ready. Returns whether any were.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        loop {
            match self.rx.try_recv() {
                Ok((key, cover)) => {
                    self.pending.remove(&key);
                    self.covers.insert(key, cover);
                    any = true;
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return any,
            }
        }
    }

    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Past `ALBUM_KEEP`, let go of the covers not on screen.
    pub fn keep_only(&mut self, shown: &HashSet<AlbumKey>) {
        if self.covers.len() > ALBUM_KEEP {
            self.covers.retain(|k, _| shown.contains(k));
        }
    }

    /// Forget them all (tags were edited, a rescan).
    pub fn clear(&mut self) {
        self.covers.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cover() -> Cover {
        let img = RgbImage::from_fn(SOURCE, SOURCE, |x, y| image::Rgb([x as u8, y as u8, 128]));
        Cover { source: img, fitted: RefCell::new(None), graphics: RefCell::new(None) }
    }

    #[test]
    fn kitty_draws_placeholders_and_blocks_otherwise() {
        let area = Rect::new(0, 0, 14, 7);
        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ProtocolType::Kitty);
        let mut buf = Buffer::empty(area);
        cover().render(area, &mut buf, Some(&picker));
        // Kitty's placeholder character, U+10EEEE, in the art's cells.
        assert!(buf.content.iter().any(|c| c.symbol().starts_with('\u{10EEEE}')));

        let mut buf = Buffer::empty(area);
        cover().render(area, &mut buf, None);
        assert!(buf.content.iter().all(|c| c.symbol() == "▀"));
    }

    #[test]
    fn sixel_draws_one_image_over_the_area() {
        let area = Rect::new(0, 0, 14, 7);
        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ProtocolType::Sixel);
        let mut buf = Buffer::empty(area);
        cover().render(area, &mut buf, Some(&picker));
        // The sixel data sits in the first cell; the rest of the area is
        // skipped by the diff, so nothing else is written over it.
        let first = buf.cell((0, 0)).expect("cell").symbol().to_string();
        assert!(first.contains("\x1bP"), "sixel data, got {first:?}");
        assert!(!buf.content.iter().skip(1).any(|c| c.symbol() == "▀"));
        assert_eq!(graphics_name(Some(&picker)), "sixel");
        assert_eq!(graphics_name(None), "");
    }
}
