//! Album art. In kitty (or Ghostty) and in sixel terminals such as foot, as
//! real pixels (see `Graphics`); elsewhere shrunk to a handful of pixels and drawn
//! with half blocks: each terminal cell is a `▀` whose foreground is the
//! top pixel and whose background is the bottom one, so `w × h` cells show
//! `w × 2h` pixels.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

use std::cell::RefCell;
use std::num::NonZeroU16;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Sender, TryRecvError};

use crate::online::{Source, TrackId};
use image::{DynamicImage, RgbImage, imageops::FilterType};
use lofty::{picture::PictureType, prelude::*};
use ratatui::{
    buffer::{Buffer, CellDiffOption},
    layout::{Rect, Size},
    style::Color,
    widgets::Widget,
};
use unicode_width::UnicodeWidthStr;
use ratatui_image::{
    Image, Resize,
    picker::{Picker, ProtocolType, cap_parser::QueryStdioOptions},
    protocol::{Protocol, sixel::Sixel},
};

/// The smallest the art gets, in cells. Cells are about twice as tall as
/// wide, so 10 × 5 cells (10 × 10 pixels) looks square.
pub const ROWS: u16 = 5;

/// Pixels a side the cover is kept at; it's shrunk to the cells it gets.
/// Enough for kitty's real pixels at a large Player.
const SOURCE: u32 = 512;

/// How real pixels get to the terminal; without it, half blocks.
///
/// Images like these are drawn outside ratatui's cells, so while a dialog
/// is open the art is drawn in half blocks instead (see `dialog_open`
/// users in the draw code).
pub enum Graphics {
    /// The terminal's own protocol, kitty's or sixel.
    Terminal(Picker),
    /// Sixel that tmux reads and draws itself, with its cell size in pixels.
    /// Passed through to the terminal instead, as `Picker` does it, an image
    /// lands wherever the cursor is, often another pane, and tmux never
    /// erases it. Kitty's images hang from characters, so they can be passed.
    TmuxSixel { cell: (u16, u16), shown: RefCell<Shown> },
}

/// Where the images in tmux are, in this frame and in the one before.
#[derive(Default)]
pub struct Shown {
    now: Vec<Rect>,
    before: Vec<Rect>,
}

impl Graphics {
    /// The protocol's name, for the settings and the info line.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Terminal(p) if p.protocol_type() == ProtocolType::Kitty => "kitty",
            _ => "sixel",
        }
    }

    /// Whether a view of `n` covers can be drawn with it. In tmux, only a
    /// few: it keeps 9 images (3.5) and drops the oldest. That's the
    /// Player's, and the view's twice, as it changes: what goes and what comes.
    pub fn fits(&self, n: usize) -> bool {
        matches!(self, Self::Terminal(_)) || n <= 4
    }

    /// The cell size in pixels.
    fn cell(&self) -> (u16, u16) {
        match self {
            Self::Terminal(p) => (p.font_size().width, p.font_size().height),
            Self::TmuxSixel { cell, .. } => *cell,
        }
    }

    /// `source` as an image that fits in `size` cells.
    fn protocol(&self, source: &RgbImage, size: Size) -> Option<Protocol> {
        match self {
            Self::Terminal(picker) => picker
                .new_protocol(
                    DynamicImage::ImageRgb8(source.clone()),
                    size,
                    Resize::Scale(Some(FilterType::Triangle)),
                )
                .ok(),
            Self::TmuxSixel { cell: (w, h), .. } => {
                let ((width, height), cells) = fit_sixel(source.dimensions(), size, (*w, *h))?;
                let img = image::imageops::resize(source, width, height, FilterType::Triangle);
                // `false`: not wrapped to be passed through.
                let mut sixel = Sixel::new(DynamicImage::ImageRgb8(img), cells, false).ok()?;
                // It starts by erasing its cells with ECH, which makes tmux
                // drop every image on those rows, beside it too. Spaces only
                // drop the one under them.
                let image = sixel.data.find("\x1bP")?;
                let row = format!("{}\x1b[{}D\x1b[1B", " ".repeat(cells.width.into()), cells.width);
                let blank = row.repeat(cells.height.into()) + &format!("\x1b[{}A", cells.height);
                sixel.data.replace_range(..image, &blank);
                Some(Protocol::Sixel(sixel))
            }
        }
    }

    /// Once the frame is drawn: make tmux drop the images that were there
    /// in the one before and aren't now. Half blocks over an image don't
    /// (tmux would draw it again over them later), but a space does.
    pub fn drop_gone(&self, buf: &mut Buffer) {
        let Self::TmuxSixel { shown, .. } = self else { return };
        let Shown { now, before } = &mut *shown.borrow_mut();
        for gone in before.iter().filter(|r| !now.contains(r)) {
            // Covered by a new image: that one's own spaces do it.
            if let Some(cell) = buf.cell_mut((gone.x, gone.y))
                && cell.diff_option == CellDiffOption::None
            {
                let width = NonZeroU16::new(cell.symbol().width() as u16).unwrap_or(NonZeroU16::MIN);
                let symbol = format!(" \x1b[D{}", cell.symbol());
                cell.set_symbol(&symbol).set_diff_option(CellDiffOption::ForcedWidth(width));
            }
        }
        *before = std::mem::take(now);
    }
}

/// The pixels of the largest sixel image shaped like `source` in `size`
/// cells of `cell` pixels, and the cells it takes up. Sixel goes in bands of six
/// rows, and tmux counts the last one whole: a cell it reaches into is the
/// image's, and writing there would make tmux erase the image.
fn fit_sixel(source: (u32, u32), size: Size, (w, h): (u16, u16)) -> Option<((u32, u32), Size)> {
    const BAND: u32 = 6;
    let (w, h) = (w as u32, h as u32);
    let tall = size.height as u32 * h;
    let (room_w, room_h) = (size.width as u32 * w, tall - tall % BAND);
    // As wide as there's room, or as tall if that's too tall.
    let height = (room_w * source.1 / source.0.max(1)).min(room_h);
    let width = (height * source.0 / source.1.max(1)).min(room_w);
    (width > 0 && height > 0).then(|| {
        let rows = height.next_multiple_of(BAND).div_ceil(h);
        ((width, height), Size::new(width.div_ceil(w) as u16, rows as u16))
    })
}

/// Ask the terminal (once, at startup) whether it draws images, kitty's
/// graphics protocol or sixel, and its cell size in pixels. None elsewhere:
/// half blocks.
///
/// Only asked where the environment says kitty (or Ghostty, which speaks
/// it too) or foot, or any TERM naming sixel. Elsewhere the wait for an
/// answer could hold up the start. Inside tmux, kitty's only with
/// `allow-passthrough` on and kitty attached (see `tmux_shows_kitty`), and
/// sixel only if tmux draws it itself.
pub fn detect_graphics() -> Option<Graphics> {
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    let ask = || {
        let options = QueryStdioOptions { timeout: Duration::from_millis(500), ..Default::default() };
        Picker::from_query_stdio_with_options(options).ok()
    };
    if in_tmux() {
        if tmux_passthrough_on() && tmux_shows_kitty() {
            // No going on to sixel: kitty has none, and after a question
            // without an answer stdin is still being read.
            return ask().filter(|p| p.protocol_type() == ProtocolType::Kitty).map(Graphics::Terminal);
        }
        return if tmux_reads_sixel() { tmux_sixel() } else { None };
    }
    let term = var("TERM");
    let kitty = !var("KITTY_WINDOW_ID").is_empty()
        || term.contains("kitty")
        || var("TERM_PROGRAM").eq_ignore_ascii_case("ghostty");
    // foot's TERM is `foot` or `foot-extra`.
    let sixel = term.starts_with("foot") || term.contains("sixel");
    if !kitty && !sixel {
        return None;
    }
    ask()
        .filter(|p| matches!(p.protocol_type(), ProtocolType::Kitty | ProtocolType::Sixel))
        .map(Graphics::Terminal)
}

/// Whether kitty's question will be answered: it goes through tmux to the
/// terminals attached to this session, so there must be some, all of them
/// kitty or Ghostty. Unanswered, the thread that waits for the answer goes
/// on reading stdin, and the start hangs until a key is pressed.
fn tmux_shows_kitty() -> bool {
    let Ok(pane) = std::env::var("TMUX_PANE") else { return false };
    std::process::Command::new("tmux")
        .args(["list-clients", "-t", &pane, "-F", "#{client_termname} #{client_termtype}"])
        .output()
        .is_ok_and(|o| all_kitty(&String::from_utf8_lossy(&o.stdout)))
}

/// `tmux_shows_kitty`, given a line for each terminal.
fn all_kitty(clients: &str) -> bool {
    let kitty = |line: &str| {
        let line = line.to_ascii_lowercase();
        line.contains("kitty") || line.contains("ghostty")
    };
    !clients.trim().is_empty() && clients.lines().all(kitty)
}

/// Look again at the terminals attached to tmux, after a resize: the
/// session may be on another one now (the phone, say), without sixel or
/// with other cell sizes. Outside tmux, or with kitty, nothing changes.
pub fn refresh_graphics(graphics: &mut Option<Graphics>) {
    if in_tmux() && !matches!(graphics, Some(Graphics::Terminal(_))) && tmux_reads_sixel() {
        let new = tmux_sixel();
        // The same as it was: keep it, with the images it has on screen.
        if new.as_ref().map(Graphics::cell) != graphics.as_ref().map(Graphics::cell) {
            *graphics = new;
        }
    }
}

fn in_tmux() -> bool {
    std::env::var_os("TMUX").is_some_and(|v| !v.is_empty())
}

/// Sixel through tmux, if every terminal attached to this session draws it:
/// tmux shows the others a box of text in the image's place.
fn tmux_sixel() -> Option<Graphics> {
    let pane = std::env::var("TMUX_PANE").ok()?;
    let out = std::process::Command::new("tmux")
        .args(["display-message", "-p", "-t", &pane, "#{window_cell_width} #{window_cell_height}", ";"])
        .args(["list-clients", "-t", &pane, "-F", "#{client_termfeatures}"])
        .output()
        .ok()?;
    parse_tmux_sixel(&String::from_utf8_lossy(&out.stdout))
}

/// The cell size on the first line, then each terminal's features.
fn parse_tmux_sixel(answer: &str) -> Option<Graphics> {
    let mut lines = answer.lines();
    let (w, h) = lines.next()?.split_once(' ')?;
    let cell = (w.parse().ok()?, h.parse().ok()?);
    let mut clients = lines.peekable();
    clients.peek()?;
    let all = clients.all(|f| f.split(',').any(|f| f == "sixel"));
    (all && cell.0 > 0 && cell.1 > 0).then(|| Graphics::TmuxSixel { cell, shown: RefCell::default() })
}

/// Whether this tmux was built with sixel (3.4 or newer, and not always).
/// Asked once, the first time: at startup, before any key is read, as the
/// answer comes in on stdin.
fn tmux_reads_sixel() -> bool {
    static ANSWER: OnceLock<bool> = OnceLock::new();
    *ANSWER.get_or_init(|| names_sixel(&device_attributes()))
}

/// A terminal's answer to "what are you?", `ESC [ ? 1 ; 2 ; 4 c`: 4 is sixel.
fn names_sixel(answer: &str) -> bool {
    answer
        .rsplit_once("\x1b[?")
        .and_then(|(_, rest)| rest.split_once('c'))
        .is_some_and(|(attributes, _)| attributes.split(';').skip(1).any(|a| a == "4"))
}

/// Ask tmux (not the terminal it's in) for its device attributes. Raw mode
/// must be on.
#[cfg(unix)]
fn device_attributes() -> String {
    use std::io::Write;
    let mut out = std::io::stdout();
    if out.write_all(b"\x1b[c").and_then(|()| out.flush()).is_err() {
        return String::new();
    }
    let end = std::time::Instant::now() + Duration::from_millis(500);
    let mut answer = Vec::new();
    while !answer.ends_with(b"c") {
        let left = end.saturating_duration_since(std::time::Instant::now()).as_millis() as i32;
        let mut fd = libc::pollfd { fd: libc::STDIN_FILENO, events: libc::POLLIN, revents: 0 };
        let mut byte = 0u8;
        // Safety: one valid pollfd, and one byte of room to read into.
        // Read straight from the descriptor: std's stdin would buffer keys
        // typed meanwhile, out of crossterm's reach.
        let got = unsafe {
            left > 0
                && libc::poll(&mut fd, 1, left) > 0
                && libc::read(libc::STDIN_FILENO, (&raw mut byte).cast(), 1) == 1
        };
        if !got {
            break;
        }
        answer.push(byte);
    }
    String::from_utf8_lossy(&answer).into_owned()
}

#[cfg(not(unix))]
fn device_attributes() -> String {
    String::new()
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

/// Image files looked for next to the track when it has no embedded art.
const FOLDER_NAMES: &[&str] = &["cover", "folder", "front", "album", "albumart"];

/// A cover shrunk to `SOURCE` pixels a side, and what it was last drawn
/// as (half blocks, or a kitty or sixel image), so it's only resized again
/// when the Player is.
pub struct Cover {
    source: RgbImage,
    fitted: RefCell<Option<RgbImage>>,
    graphics: RefCell<Option<Drawn>>,
}

/// An image made for this many cells, of this many pixels each.
type Drawn = (Size, (u16, u16), Protocol);

impl Cover {
    fn new(source: RgbImage) -> Self {
        Self { source, fitted: RefCell::new(None), graphics: RefCell::new(None) }
    }

    /// The cells it takes in its own shape, `rows` tall or less if that'd
    /// be over `max_cols` wide.
    pub fn cells(&self, rows: u16, max_cols: u16) -> Size {
        shape_cells(self.source.dimensions(), rows, max_cols)
    }

    /// Paint filling `area`: with `graphics`, as an image; else in half
    /// blocks, `width × 2·height` pixels.
    pub fn render(&self, area: Rect, buf: &mut Buffer, graphics: Option<&Graphics>) {
        if let Some(graphics) = graphics
            && self.render_graphics(area, buf, graphics)
        {
            return;
        }
        self.render_blocks(area, buf);
    }

    /// As an image (kitty or sixel), sent to the terminal once per size.
    /// False if it couldn't be made.
    fn render_graphics(&self, area: Rect, buf: &mut Buffer, graphics: &Graphics) -> bool {
        let (size, cell) = (area.as_size(), graphics.cell());
        let mut drawn = self.graphics.borrow_mut();
        if drawn.as_ref().is_none_or(|(s, c, _)| (*s, *c) != (size, cell)) {
            *drawn = graphics.protocol(&self.source, size).map(|p| (size, cell, p));
        }
        match drawn.as_ref() {
            Some((_, _, protocol)) => {
                Image::new(protocol).render(area, buf);
                if let Graphics::TmuxSixel { shown, .. } = graphics {
                    let Size { width, height } = protocol.size();
                    shown.borrow_mut().now.push(Rect { width, height, ..area });
                }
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

/// The cells, twice as tall as wide, a `w × h` picture takes: `rows` tall,
/// or less if that'd be over `max_cols` wide.
pub fn shape_cells((w, h): (u32, u32), rows: u16, max_cols: u16) -> Size {
    let (w, h) = (w.max(1), h.max(1));
    let cols = (rows as u32 * 2 * w).div_ceil(h);
    if cols <= max_cols as u32 {
        return Size::new(cols as u16, rows);
    }
    Size::new(max_cols, (max_cols as u32 * h / (2 * w)).min(rows as u32) as u16)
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
    if let Some(track) = crate::online::track_of(track) {
        let img = online_picture(&track)?;
        // The middle square: music videos often have the album's cover there.
        let side = img.width().min(img.height());
        let img = img.crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
        return Some(Cover::new(img.thumbnail_exact(size, size).into_rgb8()));
    }
    let bytes = embedded(track).or_else(|| from_folder(track))?;
    let img = image::load_from_memory(&bytes).ok()?;
    Some(Cover::new(img.thumbnail_exact(size, size).into_rgb8()))
}

/// A YouTube thumbnail or a SoundCloud artwork, fetched if need be.
fn online_picture(track: &TrackId) -> Option<DynamicImage> {
    let img = image::load_from_memory(&crate::online::thumb::load(track)?).ok()?;
    // YouTube's smaller ones are 4:3, a wide picture between black bars.
    let (w, h) = (img.width(), img.height());
    if track.source == Source::Youtube && w * 3 == h * 4 {
        let wide = w * 9 / 16;
        return Some(img.crop_imm(0, (h - wide) / 2, w, wide));
    }
    Some(img)
}

/// Pixels an online picture is kept at, whole: it goes in a panel.
const THUMB_SOURCE: (u32, u32) = (512, 288);

/// Online pictures kept; past it, all but the one showing go (they're on
/// disk).
const THUMB_KEEP: usize = 8;

/// How long the selection rests on a song before its picture is fetched,
/// so moving down a list doesn't fetch them all.
const THUMB_AFTER: Duration = Duration::from_millis(250);

/// Fetched at once, at most.
const THUMB_JOBS: usize = 3;

/// One that couldn't be had is asked for again after this long.
const THUMB_RETRY: Duration = Duration::from_secs(60);

/// The pictures of the online songs selected, whole (the Player's are
/// square), fetched in the background.
pub struct Thumbs {
    /// Each with when it came in (or failed to).
    covers: HashMap<TrackId, (Option<Cover>, Instant)>,
    pending: HashSet<TrackId>,
    /// The one showing, and since when.
    wanted: Option<(TrackId, Instant)>,
    tx: Sender<(TrackId, Option<Cover>)>,
    rx: Receiver<(TrackId, Option<Cover>)>,
}

impl Thumbs {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { covers: HashMap::new(), pending: HashSet::new(), wanted: None, tx, rx }
    }

    /// The picture of `track`, now showing: `None` while it isn't in,
    /// `Some(None)` if there's none. `poll` gets it.
    pub fn get(&mut self, track: &TrackId) -> Option<Option<&Cover>> {
        if self.wanted.as_ref().is_none_or(|(t, _)| t != track) {
            self.wanted = Some((track.clone(), Instant::now()));
            if self.covers.get(track).is_some_and(|(c, at)| c.is_none() && at.elapsed() > THUMB_RETRY) {
                self.covers.remove(track);
            }
        }
        self.covers.get(track).map(|(c, _)| c.as_ref())
    }

    /// Every tick: take in what's ready, and start on the one showing if
    /// the selection has rested on it. Returns whether any came in.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok((track, cover)) = self.rx.try_recv() {
            self.pending.remove(&track);
            if self.covers.len() >= THUMB_KEEP {
                let shown = self.wanted.as_ref().map(|(t, _)| t);
                self.covers.retain(|t, _| Some(t) == shown);
            }
            self.covers.insert(track, (cover, Instant::now()));
            any = true;
        }
        if let Some((track, since)) = &self.wanted
            && !self.covers.contains_key(track)
            && !self.pending.contains(track)
            && self.pending.len() < THUMB_JOBS
            && (since.elapsed() >= THUMB_AFTER || crate::online::thumb::is_cached(track))
        {
            self.pending.insert(track.clone());
            let (track, tx) = (track.clone(), self.tx.clone());
            thread::spawn(move || {
                let (w, h) = THUMB_SOURCE;
                let cover = online_picture(&track).map(|img| Cover::new(img.thumbnail(w, h).into_rgb8()));
                let _ = tx.send((track, cover));
            });
        }
        any
    }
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

    #[test]
    fn asks_about_kitty_only_where_it_is() {
        assert!(all_kitty("xterm-kitty kitty(0.32.2)\n"));
        assert!(all_kitty("xterm-256color ghostty 1.1.0\nxterm-kitty \n"));
        assert!(!all_kitty(""), "nobody to answer");
        assert!(!all_kitty("xterm-kitty kitty(0.32.2)\nfoot foot(1.16)\n"));
    }

    fn cover() -> Cover {
        let img = RgbImage::from_fn(SOURCE, SOURCE, |x, y| image::Rgb([x as u8, y as u8, 128]));
        Cover::new(img)
    }

    #[test]
    fn kitty_draws_placeholders_and_blocks_otherwise() {
        let area = Rect::new(0, 0, 14, 7);
        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ProtocolType::Kitty);
        let mut buf = Buffer::empty(area);
        cover().render(area, &mut buf, Some(&Graphics::Terminal(picker)));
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
        cover().render(area, &mut buf, Some(&Graphics::Terminal(picker)));
        // The sixel data sits in the first cell; the rest of the area is
        // skipped by the diff, so nothing else is written over it.
        let first = buf.cell((0, 0)).expect("cell").symbol().to_string();
        assert!(first.contains("\x1bP"), "sixel data, got {first:?}");
        assert!(!buf.content.iter().skip(1).any(|c| c.symbol() == "▀"));
    }

    #[test]
    fn in_tmux_sixel_is_not_passed_through() {
        let area = Rect::new(0, 0, 14, 7);
        let graphics = Graphics::TmuxSixel { cell: (7, 16), shown: RefCell::default() };
        let mut buf = Buffer::empty(area);
        cover().render(area, &mut buf, Some(&graphics));
        let first = buf.cell((0, 0)).expect("cell").symbol();
        assert!(first.contains("\x1bP"), "sixel data, got {first:?}");
        assert!(!first.contains("\x1bPtmux;"));
        assert!(!first.contains("X"), "erased with spaces, not ECH, which drops the images beside it");
        graphics.drop_gone(&mut buf);
        // The next frame, without it: its first cell starts with a space.
        let mut buf = Buffer::empty(area);
        cover().render(area, &mut buf, None);
        graphics.drop_gone(&mut buf);
        assert_eq!(buf.cell((0, 0)).expect("cell").symbol(), " \x1b[D▀");
        // And from then on it's a cell like any other.
        let mut buf = Buffer::empty(area);
        cover().render(area, &mut buf, None);
        graphics.drop_gone(&mut buf);
        assert_eq!(buf.cell((0, 0)).expect("cell").symbol(), "▀");
        assert_eq!(graphics.name(), "sixel");
        assert!(graphics.fits(1) && !graphics.fits(5));
    }

    #[test]
    fn sixel_bands_stay_in_the_cells_taken() {
        // 112 pixels are 7 rows of 16, but 19 bands, 114 pixels, reach an eighth.
        assert_eq!(fit_sixel((1, 1), Size::new(16, 8), (7, 16)), Some(((112, 112), Size::new(16, 8))));
        assert_eq!(fit_sixel((1, 1), Size::new(16, 7), (7, 16)), Some(((108, 108), Size::new(16, 7))));
        assert_eq!(fit_sixel((1, 1), Size::new(0, 7), (7, 16)), None);
        for (cols, rows) in (1..60).flat_map(|c| (1..30).map(move |r| (c, r))) {
            for (w, h) in [(7, 16), (8, 17), (10, 20), (13, 29)] {
                for shape in [(512, 512), (512, 288)] {
                    let ((_, height), cells) = fit_sixel(shape, Size::new(cols, rows), (w, h)).expect("fits");
                    assert!(cells.width <= cols && cells.height <= rows);
                    assert!(height.next_multiple_of(6) <= cells.height as u32 * h as u32);
                }
            }
        }
    }

    #[test]
    fn pictures_keep_their_shape() {
        assert_eq!(shape_cells((512, 288), 9, 80), Size::new(32, 9));
        assert_eq!(shape_cells((288, 288), 6, 80), Size::new(12, 6));
        // Narrow: less tall instead.
        assert_eq!(shape_cells((512, 288), 6, 16), Size::new(16, 4));
        assert_eq!(fit_sixel((512, 288), Size::new(32, 9), (8, 16)), Some(((256, 144), Size::new(32, 9))));
    }

    #[test]
    fn sixel_in_tmux_needs_every_terminal_to_draw_it() {
        let cell = |answer| parse_tmux_sixel(answer).map(|g| g.cell());
        assert_eq!(cell("7 16\nbpaste,RGB,sixel,title\n"), Some((7, 16)));
        assert_eq!(cell("7 16\nsixel,title\nbpaste,title\n"), None);
        assert_eq!(cell("7 16\n"), None, "nobody attached");
        assert_eq!(cell("0 0\nsixel\n"), None);
        assert_eq!(cell(""), None);
    }

    #[test]
    fn device_attributes_name_sixel() {
        assert!(names_sixel("\x1b[?1;2;4c"));
        assert!(!names_sixel("\x1b[?1;2c"));
        assert!(!names_sixel("\x1b[?4c"));
        assert!(!names_sixel(""));
    }
}
