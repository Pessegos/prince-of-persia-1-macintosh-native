//! Drawing for the port's own pages, in true colour over the game's picture
//! at its own 640 by 400 size, with optional scenery around the menus.
//! In a window wider than the game, as in the PoP2 port, some pages are drawn
//! wider over a picture as wide as the window.
use crate::{
    overlay::{Layer, Overlay, SMALL, Words},
    scene::{Sheet, resized},
};
use pop1mac::{
    font::Font,
    screen::{HEIGHT, VIEW, WIDTH},
};
use std::sync::{Arc, Mutex, PoisonError};

pub type Rgb = [u8; 3];

const fn hex(value: u32) -> Rgb {
    [(value >> 16) as u8, (value >> 8) as u8, value as u8]
}

pub const ACCENT: Rgb = hex(0xf4d873);
pub const TEXT: Rgb = hex(0xeeeeee);
pub const MUTED: Rgb = hex(0x999999);
pub const EMPTY: Rgb = hex(0x5a5a5a);
pub const MUTED_LIGHT: Rgb = hex(0xb9b9b9);
pub const PANEL: Rgb = hex(0x181818);
pub const PANEL_EDGE: Rgb = hex(0x858585);
pub const RULE: Rgb = hex(0x383838);
pub const ROW: Rgb = hex(0x222222);
pub const ROW_EDGE: Rgb = hex(0x626262);
pub const ROW_EDGE_SOFT: Rgb = hex(0x404040);
pub const ROW_EDGE_LIT: Rgb = hex(0x8a8a8a);
pub const SELECTED: Rgb = hex(0x303030);
pub const LISTENING: Rgb = hex(0x3a3320);
pub const WELL: Rgb = hex(0x121212);
pub const WELL_DARK: Rgb = hex(0x0c0c0c);
pub const ERROR: Rgb = hex(0xff9b9b);
pub const ACTIVE: Rgb = hex(0x77c9dc);
pub const ACTIVE_FILL: Rgb = hex(0x253033);
pub const ACTIVE_FIELD: Rgb = hex(0x202a2d);
pub const BLACK: Rgb = [0; 3];
/// The PoP2 port's yellow for words over the game, such as a toast.
pub const TOAST: Rgb = [253, 255, 168];
pub const WHITE: Rgb = [255; 3];

/// The veil over the game behind a page, black at this opacity.
pub const DIM: u8 = 100;

/// Something a page offers the pointer and the keys, told apart from all
/// the others, so a move from one to the next can be heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    /// The page, and what is open over it, such as a question.
    pub layer: usize,
    pub item: usize,
    pub answers: Answers,
}

/// What does something with a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answers {
    /// Enter, or a click.
    Press,
    /// A click alone, such as one that only chooses a picture.
    Click,
    /// The pointer holding it, or the arrows: a slider.
    Drag,
}

impl Target {
    pub const fn new(layer: usize, item: usize) -> Self {
        Self {
            layer,
            item,
            answers: Answers::Press,
        }
    }
}

/// A rectangle with both corners inside, as the PoP2 port gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// A panel of this size in the middle of the room, above the strip.
    pub const fn centred(width: i32, height: i32) -> Self {
        let left = (WIDTH as i32 - width) / 2;
        let top = (VIEW.bottom as i32 - height) / 2;
        Self::new(left, top, left + width, top + height)
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.left..=self.right).contains(&x) && (self.top..=self.bottom).contains(&y)
    }

    /// Whether the two share a pixel.
    pub fn meets(self, other: Self) -> bool {
        self.left <= other.right
            && self.right >= other.left
            && self.top <= other.bottom
            && self.bottom >= other.top
    }

    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn middle(self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }

    /// The same rectangle `dx` to the right.
    pub const fn moved(self, dx: i32) -> Self {
        Self::new(self.left + dx, self.top, self.right + dx, self.bottom)
    }
}

/// Units past the classic page's 640 from which a window gets the wide
/// pages: the window shape where the PoP2 port's start (136 units past its
/// 510 by 384), about 1.68 to 1.
pub const WIDE_FROM: i32 = 33;
/// How much wider a 16:9 window's page is.
pub const WIDE_SPREAD: i32 = 71;

/// (spread, shift) of a wide page in a picture `units` wide and 400 tall,
/// as the PoP2 port lays its pages out: (0, 0) keeps the classic page. A
/// window wide enough gets a page `spread` units wider than the classic one,
/// up to `limit`; a wider window centres that page, `shift` units in from
/// each side, instead of stretching it.
pub fn wide_layout(units: i32, limit: i32) -> (i32, i32) {
    let extra = units - WIDTH as i32;
    if extra < WIDE_FROM {
        return (0, 0);
    }
    let spread = extra.min(limit);
    (spread, (extra - spread) / 2)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

/// Black over `colour` at `alpha`, rounded as the PoP2 port's compositing.
pub fn darken(colour: Rgb, alpha: u8) -> Rgb {
    colour.map(|v| ((u32::from(v) * (255 - u32::from(alpha)) + 127) / 255) as u8)
}

/// How solid a pixel is with something at `alpha` over it.
fn over(cover: u8, alpha: u8) -> u8 {
    255 - darken([255 - cover; 3], alpha)[0]
}

/// `colour` moved `amount` of the way to `other`.
pub fn mix(colour: Rgb, other: Rgb, amount: f32) -> Rgb {
    std::array::from_fn(|i| {
        let (a, b) = (f32::from(colour[i]), f32::from(other[i]));
        (a + (b - a) * amount).round() as u8
    })
}

/// A picture kept at its own size, such as a saved game's room or a
/// screenshot, to show smaller than it is.
#[derive(Clone)]
pub struct Photo {
    pub width: usize,
    pub height: usize,
    pub rgb: Arc<[u8]>,
    /// For a cut-out such as the rename quill, which pixels are solid: one
    /// byte each, 255 or 0. A cut-out is shown sampled straight from its
    /// own pixels, as the PoP2 port shows its quill, never averaged.
    pub mask: Option<Arc<[u8]>>,
    /// Copies already made at other sizes.
    copies: Arc<Mutex<Vec<Kept>>>,
}

/// A photo's copy at another size, for the page or for the window.
#[derive(Clone)]
struct Kept {
    size: (usize, usize),
    window: bool,
    rgb: Arc<[u8]>,
}

impl Photo {
    pub fn new(width: usize, height: usize, rgb: Vec<u8>) -> Self {
        debug_assert_eq!(rgb.len(), width * height * 3);
        Self {
            width,
            height,
            rgb: rgb.into(),
            mask: None,
            copies: Arc::default(),
        }
    }

    /// A cut-out of an RGBA picture, as the PoP2 port takes its rename
    /// quill: a pixel at least half solid is solid, any other clear, and
    /// the clear border is left out. None when nothing is solid.
    pub fn cut_out(width: usize, height: usize, rgba: &[u8]) -> Option<Self> {
        debug_assert_eq!(rgba.len(), width * height * 4);
        let solid = |x: usize, y: usize| rgba[(y * width + x) * 4 + 3] >= 128;
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        for y in 0..height {
            for x in 0..width {
                if solid(x, y) {
                    (left, right) = (left.min(x), right.max(x));
                    (top, bottom) = (top.min(y), bottom.max(y));
                }
            }
        }
        if left > right {
            return None;
        }
        let (mut rgb, mut mask) = (Vec::new(), Vec::new());
        for y in top..=bottom {
            for x in left..=right {
                let at = (y * width + x) * 4;
                rgb.extend_from_slice(&rgba[at..at + 3]);
                mask.push(if solid(x, y) { 255 } else { 0 });
            }
        }
        Some(Self {
            width: right - left + 1,
            height: bottom - top + 1,
            rgb: rgb.into(),
            mask: Some(mask.into()),
            copies: Arc::default(),
        })
    }

    /// How tall the picture is at `width`, in its own shape.
    pub fn height_at(&self, width: f32) -> f32 {
        width * self.height as f32 / self.width.max(1) as f32
    }

    /// Which of the picture's pixels falls on pixel x, y of a copy
    /// `width` by `height`: the nearest, as the PoP2 port resizes.
    fn nearest(&self, x: usize, y: usize, width: usize, height: usize) -> usize {
        let sx = ((x as f32 + 0.5) * self.width as f32 / width as f32) as usize;
        let sy = ((y as f32 + 0.5) * self.height as f32 / height as f32) as usize;
        sy.min(self.height - 1) * self.width + sx.min(self.width - 1)
    }

    /// The colour on pixel x, y of a copy `width` by `height`, and how solid.
    pub fn sample(&self, x: usize, y: usize, width: usize, height: usize) -> (Rgb, u8) {
        let at = self.nearest(x, y, width, height);
        let colour = std::array::from_fn(|i| self.rgb[at * 3 + i]);
        (colour, self.mask.as_ref().map_or(255, |mask| mask[at]))
    }

    /// `reduced`, kept for the next time the page is drawn.
    pub fn reduced_kept(&self, width: usize, height: usize) -> Arc<[u8]> {
        self.kept((width, height), false, || self.reduced(width, height))
    }

    /// The picture as a window shows it at this size, kept for the next time.
    pub fn shown_kept(&self, width: usize, height: usize) -> Arc<[u8]> {
        let make = || resized(&self.rgb, (self.width, self.height), (width, height));
        self.kept((width, height), true, make)
    }

    /// Whether that copy is still there.
    pub fn is_ready(&self, width: usize, height: usize) -> bool {
        let copies = self.copies.lock().unwrap_or_else(PoisonError::into_inner);
        let mut copies = copies.iter();
        copies.any(|copy| copy.window && copy.size == (width, height))
    }

    /// A copy made before, or a new one.
    fn kept(
        &self,
        size: (usize, usize),
        window: bool,
        make: impl FnOnce() -> Vec<u8>,
    ) -> Arc<[u8]> {
        let copies = || self.copies.lock().unwrap_or_else(PoisonError::into_inner);
        let same = |copy: &&Kept| (copy.size, copy.window) == (size, window);
        if let Some(copy) = copies().iter().find(same) {
            return copy.rgb.clone();
        }
        let rgb: Arc<[u8]> = make().into();
        let mut copies = copies();
        // One for a list and one for a large view, of each kind.
        if copies.iter().filter(|copy| copy.window == window).count() >= 2
            && let Some(oldest) = copies.iter().position(|copy| copy.window == window)
        {
            copies.remove(oldest);
        }
        let made = rgb.clone();
        copies.push(Kept { size, window, rgb });
        made
    }

    /// The picture at `width` by `height`, each pixel the mean of the part
    /// of the picture it covers.
    pub fn reduced(&self, width: usize, height: usize) -> Vec<u8> {
        let mut out = vec![0; width * height * 3];
        if self.width == 0 || self.height == 0 {
            return out;
        }
        for y in 0..height {
            let (top, bottom) = (
                y * self.height / height,
                ((y + 1) * self.height / height).max(y * self.height / height + 1),
            );
            for x in 0..width {
                let (left, right) = (
                    x * self.width / width,
                    ((x + 1) * self.width / width).max(x * self.width / width + 1),
                );
                let mut sum = [0u32; 3];
                for sy in top..bottom.min(self.height) {
                    for sx in left..right.min(self.width) {
                        let at = (sy * self.width + sx) * 3;
                        for c in 0..3 {
                            sum[c] += u32::from(self.rgb[at + c]);
                        }
                    }
                }
                let count = ((bottom.min(self.height) - top) * (right.min(self.width) - left))
                    .max(1) as u32;
                for c in 0..3 {
                    out[(y * width + x) * 3 + c] = ((sum[c] + count / 2) / count) as u8;
                }
            }
        }
        out
    }
}

pub struct Canvas<'a> {
    pub theme: Option<&'a crate::frames::Theme>,
    pixels: &'a mut [u8],
    /// For a page drawn by itself, to lie over the game: how solid each of
    /// its pixels is. Their colours count only for as much.
    cover: Option<&'a mut [u8]>,
    /// Pixels across the picture: the game's 640, or a wide window's.
    stride: usize,
    /// Where the page's left edge falls in the picture.
    origin: i32,
    /// How wide the page is: the classic 640, or a wide page's.
    width: i32,
    /// What the window draws sharp over the finished page.
    overlays: Vec<Overlay>,
    /// The only part of the page that takes what is drawn, if not all of it.
    clip: Option<Rect>,
    /// The lettering of rows, values and buttons.
    pub font: &'a Font,
    /// The game's own lettering, for titles and headings.
    pub title: &'a Font,
    /// Rows from the top of each strike to the top of its capitals.
    cap: i32,
    title_cap: i32,
}

/// Rows from the top of a strike to the top of its capitals.
fn cap_top(font: &Font) -> i32 {
    let mut cap = i32::MAX;
    font.ink("H", |_, y| cap = cap.min(y));
    if cap == i32::MAX { 0 } else { cap }
}

impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u8], font: &'a Font, title: &'a Font) -> Self {
        Self::wide(pixels, WIDTH, 0, WIDTH as i32, font, title)
    }

    /// A page `width` wide with its left edge `origin` pixels into a
    /// picture `stride` pixels across.
    pub fn wide(
        pixels: &'a mut [u8],
        stride: usize,
        origin: i32,
        width: i32,
        font: &'a Font,
        title: &'a Font,
    ) -> Self {
        debug_assert_eq!(pixels.len(), stride * HEIGHT * 3);
        Self {
            pixels,
            theme: None,
            cover: None,
            stride,
            origin,
            width,
            overlays: Vec::new(),
            clip: None,
            font,
            title,
            cap: cap_top(font),
            title_cap: cap_top(title),
        }
    }

    /// The same page on a sheet of its own, which lies over the game.
    pub fn over(
        sheet: &'a mut Sheet,
        origin: i32,
        width: i32,
        font: &'a Font,
        title: &'a Font,
    ) -> Self {
        let Sheet { units, rgb, cover } = sheet;
        Self {
            cover: Some(cover),
            ..Self::wide(rgb, *units, origin, width, font, title)
        }
    }

    /// How much wider than the classic page this one is.
    pub fn spread(&self) -> i32 {
        self.width - WIDTH as i32
    }

    /// Keep what is drawn next inside `clip`, such as a list's own room.
    pub fn clip(&mut self, clip: Option<Rect>) {
        self.clip = clip;
    }

    /// Draw `layer` sharp over the page, as far as the clip lets it.
    fn lay(&mut self, rect: Rect, layer: Layer) {
        if self.clip.is_none_or(|clip| clip.meets(rect)) {
            self.overlays.push(Overlay {
                clip: self.clip,
                ..Overlay::new(rect, layer)
            });
        }
    }

    /// The offset of pixel x, y of the page in the picture, if it is in it.
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        if self.clip.is_some_and(|clip| !clip.contains(x, y)) {
            return None;
        }
        let x = x + self.origin;
        ((0..self.stride as i32).contains(&x) && (0..HEIGHT as i32).contains(&y))
            .then(|| (y as usize * self.stride + x as usize) * 3)
    }

    /// Show `photo` inside `rect`: reduced on the page itself, and sharp
    /// over it in the window unless something covers it later.
    pub fn photo(&mut self, rect: Rect, photo: &Photo) {
        // Both corners are inside the rectangle.
        let width = (rect.right - rect.left + 1).max(1) as usize;
        let height = (rect.bottom - rect.top + 1).max(1) as usize;
        let small = photo.reduced_kept(width, height);
        self.picture(rect.left, rect.top, width, &small);
        self.lay(rect, Layer::Photo(photo.clone()));
    }

    /// The same for a photo that keeps its own pixels whatever filter the
    /// page is shown with.
    pub fn plain_photo(&mut self, rect: Rect, photo: &Photo) {
        let before = self.overlays.len();
        self.photo(rect, photo);
        for overlay in &mut self.overlays[before..] {
            overlay.plain = true;
        }
    }

    /// Show a cut-out `width` wide in its own shape with its top left at
    /// x, y: sampled on the page, and sharp over it in the window.
    pub fn cut_out(&mut self, x: i32, y: i32, width: i32, photo: &Photo) {
        if photo.mask.is_none() {
            return;
        }
        let w = width.max(1) as usize;
        let h = (photo.height_at(w as f32).round() as usize).max(1);
        for row in 0..h {
            for column in 0..w {
                let (colour, solid) = photo.sample(column, row, w, h);
                if solid != 0 {
                    self.point(x + column as i32, y + row as i32, colour);
                }
            }
        }
        let rect = Rect::new(x, y, x + w as i32 - 1, y + h as i32 - 1);
        self.lay(rect, Layer::Photo(photo.clone()));
    }

    /// Bring what the page shows in `rect` over the photos and small print
    /// already on it, so a tip or a dialog drawn over them stays in sight.
    pub fn lift(&mut self, rect: Rect) {
        let rect = Rect::new(
            rect.left.max(-self.origin),
            rect.top.max(0),
            rect.right.min(self.stride as i32 - self.origin - 1),
            rect.bottom.min(HEIGHT as i32 - 1),
        );
        let covered = self.overlays.iter().any(|o| o.rect.meets(rect));
        if !covered || rect.left > rect.right || rect.top > rect.bottom {
            return;
        }
        let width = (rect.right - rect.left + 1) as usize;
        let mut rgb = Vec::with_capacity(width * (rect.bottom - rect.top + 1) as usize * 3);
        for y in rect.top..=rect.bottom {
            let at = (y as usize * self.stride + (rect.left + self.origin) as usize) * 3;
            rgb.extend_from_slice(&self.pixels[at..at + width * 3]);
        }
        let height = rgb.len() / (width * 3);
        self.lay(rect, Layer::Lifted(Photo::new(width, height, rgb)));
    }

    /// Black at `alpha` over everything drawn so far in `rect`.
    pub fn shade(&mut self, rect: Rect, alpha: u8) {
        self.lay(rect, Layer::Shade(alpha));
    }

    /// Rows from the top of a strike of the menu lettering to the top of
    /// its capitals, where `text` places them.
    pub fn cap(&self) -> i32 {
        self.cap
    }

    /// The picture's left edge in the page's units: 0, or less where a wide
    /// page stands in the middle of a wider window.
    pub fn left(&self) -> i32 {
        -self.origin
    }

    /// What to draw sharp over the page, placed in the picture.
    pub fn take_overlays(&mut self) -> Vec<Overlay> {
        let mut overlays = std::mem::take(&mut self.overlays);
        for overlay in &mut overlays {
            overlay.rect = overlay.rect.moved(self.origin);
            overlay.clip = overlay.clip.map(|clip| clip.moved(self.origin));
            if let Layer::Words(words) = &mut overlay.layer {
                words.x += self.origin as f32;
            }
        }
        overlays
    }

    /// A veil over the whole page. Whatever is drawn over it next must be
    /// lifted over the photos and small print under it.
    pub fn dim(&mut self, alpha: u8) {
        for overlay in &mut self.overlays {
            overlay.dim(alpha);
        }
        for pixel in self.pixels.as_chunks_mut::<3>().0 {
            *pixel = darken(*pixel, alpha);
        }
        for cover in self.cover.iter_mut().flat_map(|cover| cover.iter_mut()) {
            *cover = over(*cover, alpha);
        }
    }

    pub fn point(&mut self, x: i32, y: i32, colour: Rgb) {
        if let Some(at) = self.at(x, y) {
            self.pixels[at..at + 3].copy_from_slice(&colour);
            if let Some(cover) = &mut self.cover {
                cover[at / 3] = 255;
            }
        }
    }

    /// Blend `colour` into a pixel at `alpha` out of 255.
    pub fn blend(&mut self, x: i32, y: i32, colour: Rgb, alpha: u8) {
        if let Some(at) = self.at(x, y) {
            let was = [self.pixels[at], self.pixels[at + 1], self.pixels[at + 2]];
            let mixed = mix(was, colour, f32::from(alpha) / 255.0);
            self.pixels[at..at + 3].copy_from_slice(&mixed);
            if let Some(cover) = &mut self.cover {
                cover[at / 3] = over(cover[at / 3], alpha);
            }
        }
    }

    /// Copy an RGB picture `width` pixels wide with its top left at x, y.
    pub fn picture(&mut self, x: i32, y: i32, width: usize, rgb: &[u8]) {
        for (row, line) in rgb.chunks_exact(width * 3).enumerate() {
            for (column, pixel) in line.as_chunks::<3>().0.iter().enumerate() {
                self.point(x + column as i32, y + row as i32, *pixel);
            }
        }
    }

    pub fn fill(&mut self, rect: Rect, colour: Rgb) {
        let bounds = rect;
        let fill = self.theme.and_then(|t| t.fill(colour));
        let colour = self.theme.map_or(colour, |t| t.edge(colour));
        let rect = match self.clip {
            Some(clip) => Rect::new(
                rect.left.max(clip.left),
                rect.top.max(clip.top),
                rect.right.min(clip.right),
                rect.bottom.min(clip.bottom),
            ),
            None => rect,
        };
        let left = (rect.left + self.origin).max(0);
        let right = (rect.right + self.origin).min(self.stride as i32 - 1);
        for y in rect.top.max(0)..=rect.bottom.min(HEIGHT as i32 - 1) {
            for x in left..=right {
                let at = y as usize * self.stride + x as usize;
                let rgb = fill
                    .as_ref()
                    .map_or(colour, |f| f.at(bounds, x - self.origin, y));
                self.pixels[at * 3..at * 3 + 3].copy_from_slice(&rgb);
                if let Some(cover) = &mut self.cover {
                    cover[at] = 255;
                }
            }
        }
    }

    pub fn line(&mut self, (x0, y0): (i32, i32), (x1, y1): (i32, i32), colour: Rgb) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = ((x1 - x0).signum(), (y1 - y0).signum());
        let (mut x, mut y, mut error) = (x0, y0, dx + dy);
        loop {
            self.point(x, y, colour);
            if x == x1 && y == y1 {
                break;
            }
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                x += sx;
            }
            if twice <= dx {
                error += dx;
                y += sy;
            }
        }
    }

    /// A filled rectangle with a one-pixel outline on its edge.
    pub fn rectangle(&mut self, rect: Rect, fill: Rgb, outline: Rgb) {
        self.fill(rect, outline);
        if rect.right - rect.left > 1 && rect.bottom - rect.top > 1 {
            let inner = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
            self.fill(inner, fill);
        }
    }

    /// A filled polygon, pixel centres inside by the even-odd rule, with an
    /// optional outline along its sides.
    pub fn polygon(&mut self, points: &[(i32, i32)], fill: Rgb, outline: Option<Rgb>) {
        let (Some(top), Some(bottom)) = (
            points.iter().map(|p| p.1).min(),
            points.iter().map(|p| p.1).max(),
        ) else {
            return;
        };
        let left = points.iter().map(|p| p.0).min().unwrap_or(0);
        let right = points.iter().map(|p| p.0).max().unwrap_or(0);
        for y in top..=bottom {
            for x in left..=right {
                let (px, py) = (x as f32, y as f32);
                let mut inside = false;
                let mut j = points.len() - 1;
                for i in 0..points.len() {
                    let (xi, yi) = (points[i].0 as f32, points[i].1 as f32);
                    let (xj, yj) = (points[j].0 as f32, points[j].1 as f32);
                    if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
                        inside = !inside;
                    }
                    j = i;
                }
                if inside {
                    self.point(x, y, fill);
                }
            }
        }
        if let Some(outline) = outline {
            for i in 0..points.len() {
                self.line(points[i], points[(i + 1) % points.len()], outline);
            }
        } else {
            for i in 0..points.len() {
                self.line(points[i], points[(i + 1) % points.len()], fill);
            }
        }
    }

    pub fn text_width(&self, text: &str) -> i32 {
        i32::from(self.font.width(text))
    }

    /// Lettering with the top of its capitals at `y`, squeezed to
    /// `max_width` when it is wider. Returns where it ends on the right.
    pub fn text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        colour: Rgb,
        align: Align,
        max_width: Option<i32>,
    ) -> i32 {
        self.letters(false, text, x, y, colour, align, max_width)
    }

    /// A title or heading in the game's own lettering.
    pub fn heading(&mut self, text: &str, x: i32, y: i32, colour: Rgb, align: Align) -> i32 {
        self.letters(true, text, x, y, colour, align, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn letters(
        &mut self,
        title: bool,
        text: &str,
        x: i32,
        y: i32,
        colour: Rgb,
        align: Align,
        max_width: Option<i32>,
    ) -> i32 {
        let (font, cap) = if title {
            (self.title, self.title_cap)
        } else {
            (self.font, self.cap)
        };
        // Pixel lettering is never squeezed: a line too long for its room
        // ends in "..." instead.
        let fitted;
        let text = match max_width {
            Some(most) if i32::from(font.width(text)) > most => {
                fitted = fit(font, text, most, Cut::End);
                fitted.as_str()
            }
            _ => text,
        };
        let width = i32::from(font.width(text)).max(1);
        let mut ink = Vec::new();
        font.ink(text, |gx, gy| ink.push((gx, gy)));
        // Placed by the strokes, not by the blank columns some letters
        // carry: as left-aligned lettering starts on `x`, right-aligned
        // lettering ends on it, and centred lettering has as much room on
        // either side.
        let (first, last) = ink
            .iter()
            .fold((width, 0), |(a, b), &(gx, _)| (a.min(gx), b.max(gx)));
        let (first, last) = if first > last {
            (0, width - 1)
        } else {
            (first, last)
        };
        let left = match align {
            Align::Left => x,
            Align::Centre => x - (first + last) / 2,
            Align::Right => x - last,
        };
        let top = y - cap;
        for (gx, gy) in ink {
            self.point(left + gx, top + gy, colour);
        }
        left + width
    }

    /// Lettering the window draws at its own resolution, `scale` units to
    /// each of the font's pixels, with the top of its capitals at `y`.
    #[allow(clippy::too_many_arguments)]
    pub fn words(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        colour: Rgb,
        align: Align,
        scale: f32,
        room: f32,
    ) {
        let mut ink = Vec::new();
        self.font.ink(text, |gx, gy| ink.push((gx, gy)));
        let (Some(left), Some(right)) = (
            ink.iter().map(|&(gx, _)| gx).min(),
            ink.iter().map(|&(gx, _)| gx).max(),
        ) else {
            return;
        };
        // Roughly where they are, for what is drawn over them.
        let start = match align {
            Align::Left => x,
            Align::Centre => x - (left + right) as f32 * scale / 2.0,
            Align::Right => x - right as f32 * scale,
        };
        let height = f32::from(self.font.height());
        let rect = Rect::new(
            (start + left as f32 * scale).floor() as i32,
            (y - self.cap as f32 * scale).floor() as i32,
            (start + right as f32 * scale).ceil() as i32,
            (y + (height - self.cap as f32) * scale).ceil() as i32,
        );
        let words = Words {
            ink,
            cap: self.cap,
            x,
            y,
            align,
            colour,
            scale,
            room,
        };
        self.lay(rect, Layer::Words(words));
    }

    /// How wide `text` is in the small print.
    pub fn small_width(&self, text: &str) -> i32 {
        (self.text_width(text) as f32 * SMALL).ceil() as i32
    }

    /// `text` as it fits in `room` units of the small print.
    pub fn small_fit(&self, text: &str, room: i32, cut: Cut) -> String {
        fit(self.font, text, (room as f32 / SMALL) as i32, cut)
    }

    /// Small print with the top of its capitals at `y`, its end cut when it
    /// is wider than `room`.
    pub fn small(
        &mut self,
        text: &str,
        (x, y): (i32, i32),
        colour: Rgb,
        align: Align,
        room: Option<i32>,
    ) {
        let text = match room {
            Some(room) => self.small_fit(text, room, Cut::End),
            None => text.to_string(),
        };
        let room = room.map_or(f32::INFINITY, |room| room as f32);
        self.words(&text, x as f32, y as f32, colour, align, SMALL, room);
    }

    /// Small print from `x` with a line under it, as a link in a page.
    pub fn small_underlined(&mut self, text: &str, at: (i32, i32), colour: Rgb, room: i32) {
        let before = self.overlays.len();
        self.small(text, at, colour, Align::Left, Some(room));
        if let Some(overlay) = self.overlays.get_mut(before)
            && let Layer::Words(words) = &mut overlay.layer
        {
            let last = words.ink.iter().map(|&(gx, _)| gx).max().unwrap_or(0);
            let row = words.cap + 14;
            // Clear of the tails of letters such as g, and in one piece.
            words.ink.retain(|&(_, gy)| gy != row);
            words.ink.extend((0..=last).map(|gx| (gx, row)));
        }
    }

    /// Small print whose capitals are centred on x, y.
    pub fn small_middle(&mut self, text: &str, (x, y): (i32, i32), colour: Rgb, room: i32) {
        let mut bottom = self.cap;
        self.font.ink("H", |_, gy| bottom = bottom.max(gy));
        let caps = (bottom + 1 - self.cap) as f32 * SMALL;
        let text = self.small_fit(text, room, Cut::End);
        let top = y as f32 + 0.5 - caps / 2.0;
        self.words(
            &text,
            x as f32,
            top,
            colour,
            Align::Centre,
            SMALL,
            room as f32,
        );
    }

    /// Lettering whose capitals are centred on `y`.
    pub fn text_middle(&mut self, text: &str, x: i32, y: i32, colour: Rgb, max_width: i32) {
        let mut bottom = i32::MIN;
        self.font.ink("H", |_, gy| bottom = bottom.max(gy));
        if bottom == i32::MIN {
            return;
        }
        let caps = y - (bottom - self.cap) / 2;
        self.text(text, x, caps, colour, Align::Centre, Some(max_width));
    }

    /// One opaque span of the cached frame, in page coordinates.
    pub fn panel_row(&mut self, x: i32, y: i32, row: &[u8]) {
        let clip = self
            .clip
            .unwrap_or(Rect::new(0, 0, self.width - 1, HEIGHT as i32 - 1));
        if y < clip.top || y > clip.bottom || !(0..HEIGHT as i32).contains(&y) {
            return;
        }
        let first = x.max(clip.left).max(-self.origin);
        let past = (x + (row.len() / 3) as i32)
            .min(clip.right + 1)
            .min(self.stride as i32 - self.origin);
        if first >= past {
            return;
        }
        let start = (y as usize * self.stride) + (first + self.origin) as usize;
        let n = (past - first) as usize;
        let offset = (first - x) as usize * 3;
        self.pixels[start * 3..(start + n) * 3].copy_from_slice(&row[offset..offset + 3 * n]);
        if let Some(cover) = &mut self.cover {
            cover[start..start + n].fill(255);
        }
    }

    /// Return the outer bounds so a dialog can cover photos up to its frame.
    pub fn panel(&mut self, rect: Rect) -> Rect {
        if let Some(theme) = self.theme {
            theme.panel(self, rect)
        } else {
            self.rectangle(rect, PANEL, PANEL_EDGE);
            rect
        }
    }

    /// A button, gold-edged while chosen.
    pub fn button(&mut self, rect: Rect, label: &str, selected: bool) {
        self.rectangle(
            rect,
            if selected { SELECTED } else { ROW },
            if selected { ACCENT } else { ROW_EDGE },
        );
        let (x, y) = rect.middle();
        self.text_middle(label, x, y, TEXT, rect.width() - 12);
    }

    /// A button with its label in the small print, muted while it has
    /// nothing to act on.
    pub fn small_button(&mut self, rect: Rect, label: &str, selected: bool, usable: bool) {
        let (fill, edge) = match (usable, selected) {
            (false, _) => (ROW, ROW_EDGE_SOFT),
            (true, true) => (SELECTED, ACCENT),
            (true, false) => (ROW, ROW_EDGE),
        };
        self.rectangle(rect, fill, edge);
        let colour = if usable { TEXT } else { MUTED };
        self.small_middle(label, rect.middle(), colour, rect.width() - 8);
    }

    /// A 6 by 11 arrow pointing left (-1) or right (1) from its tip at `x`.
    pub fn arrow(&mut self, x: i32, y: i32, direction: i32, colour: Rgb) {
        let back = x - 5 * direction;
        self.polygon(
            &[(back, y), (back, y + 10), (x, y + 5)],
            colour,
            Some(WELL_DARK),
        );
        self.polygon(
            &[
                (back + direction, y + 2),
                (back + direction, y + 5),
                (x - direction, y + 5),
            ],
            mix(colour, TEXT, 0.45),
            None,
        );
    }

    /// A small triangle pointing down, beside a choice that opens a list.
    pub fn chevron(&mut self, right: i32, y: i32, colour: Rgb) {
        self.polygon(
            &[(right - 9, y + 3), (right + 1, y + 3), (right - 4, y + 9)],
            colour,
            Some(WELL_DARK),
        );
    }

    /// A check box, ticked in gold.
    pub fn check(&mut self, x: i32, y: i32, checked: bool) {
        self.rectangle(Rect::new(x, y, x + 10, y + 10), WELL, MUTED);
        if checked {
            for offset in 0..2 {
                self.line((x + 2, y + 5 + offset), (x + 4, y + 8 + offset), ACCENT);
                self.line((x + 4, y + 8 + offset), (x + 8, y + 2 + offset), ACCENT);
            }
        }
    }
}

/// Where a line too long for its room gives up letters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    /// Keep both ends, as of a path or a file name.
    Middle,
    End,
}

const DOTS: &str = "...";

/// `text`, or as much of it as fits in `room` pixels with "..." where
/// letters were left out. Pixel lettering is cut, never squeezed.
pub fn fit(font: &Font, text: &str, room: i32, cut: Cut) -> String {
    let width = |s: &str| i32::from(font.width(s));
    if width(text) <= room {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let part = |range: std::ops::Range<usize>| chars[range].iter().collect::<String>();
    let n = chars.len();
    for kept in (1..n).rev() {
        let candidate = match cut {
            Cut::End => format!("{}{DOTS}", part(0..kept).trim_end()),
            Cut::Middle => {
                let head = kept.div_ceil(2);
                format!(
                    "{}{DOTS}{}",
                    part(0..head).trim_end(),
                    part(n - (kept - head)..n).trim_start()
                )
            }
        };
        if width(&candidate) <= room {
            return candidate;
        }
    }
    if width(DOTS) <= room {
        DOTS.to_string()
    } else {
        String::new()
    }
}

/// The author's peach beside the About credit: the owner's own pixel art,
/// as in the PoP2 port, at half opacity.
const PEACH: [&str; 17] = [
    ".LLLLLLS.........",
    "..LLLdLSS........",
    "..LLLLLLS........",
    "...LLLLLPPPPP....",
    "..rrrrrPPPPPPP...",
    ".RRRrrPPPPPPPPP..",
    ".RRRrPPPPPPPPPP..",
    "RRRRrPPPPPPPPPPP.",
    "RRRRrPPPPPPPPPPP.",
    "RRRRrPPPPPPPPPPP.",
    "RRRRrPPPPPPPPPPP.",
    "RRRRrPPPPPPPPPPP.",
    ".RRRrPPPPPPPPPPP.",
    ".RRRRPPPPPPPPPP..",
    "..RRRrPPPPPPPP...",
    "...RRRPPPPPPP....",
    ".....RRPPPPP.....",
];

pub fn peach(canvas: &mut Canvas<'_>, left: i32, top: i32) {
    for (y, line) in PEACH.iter().enumerate() {
        for (x, key) in line.bytes().enumerate() {
            let colour = match key {
                b'L' => [76, 176, 80],
                b'd' => [72, 166, 75],
                b'S' => [121, 85, 71],
                b'R' => [255, 83, 83],
                b'r' => [229, 57, 53],
                b'P' => [255, 158, 129],
                _ => continue,
            };
            canvas.blend(left + x as i32, top + y as i32, colour, 128);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_page_grows_as_the_pop2_ports_then_stands_in_the_middle() {
        assert_eq!(wide_layout(640, WIDE_SPREAD), (0, 0));
        assert_eq!(wide_layout(672, WIDE_SPREAD), (0, 0));
        assert_eq!(wide_layout(673, WIDE_SPREAD), (WIDE_FROM, 0));
        assert_eq!(wide_layout(711, WIDE_SPREAD), (71, 0));
        assert_eq!(wide_layout(955, WIDE_SPREAD), (71, 122));
        // The page draws at its own place in the window's picture, and its
        // photos are placed there too.
        let font = pop1mac::lettering::ours();
        let mut pixels = vec![0; 700 * HEIGHT * 3];
        let mut canvas = Canvas::wide(&mut pixels, 700, 30, 640, &font, &font);
        assert_eq!(canvas.spread(), 0);
        canvas.point(0, 1, WHITE);
        canvas.fill(Rect::new(-40, 2, 700, 2), ACCENT);
        canvas.photo(Rect::new(10, 10, 19, 19), &Photo::new(1, 1, vec![1; 3]));
        assert_eq!(canvas.take_overlays()[0].rect, Rect::new(40, 10, 49, 19));
        drop(canvas);
        assert_eq!(&pixels[(700 + 30) * 3..][..3], &WHITE);
        // Filling clips at the picture's edges.
        assert_eq!(&pixels[2 * 700 * 3..][..3], &ACCENT);
        assert_eq!(&pixels[(3 * 700 - 1) * 3..][..3], &ACCENT);
    }

    #[test]
    fn panels_sit_in_the_middle_of_the_room() {
        let panel = Rect::centred(432, 270);
        assert_eq!(panel, Rect::new(104, 57, 536, 327));
        assert!(panel.contains(104, 327) && !panel.contains(103, 200));
    }

    #[test]
    fn long_lines_are_cut_with_dots_and_never_squeezed() {
        let font = pop1mac::lettering::ours();
        let width = |s: &str| i32::from(font.width(s));
        let name = "Prince of Persia 12.png";
        assert_eq!(fit(&font, name, width(name), Cut::End), name);
        let room = width(name) - 10;
        let end = fit(&font, name, room, Cut::End);
        let middle = fit(&font, name, room, Cut::Middle);
        for cut in [&end, &middle] {
            assert!(width(cut) <= room && cut.contains("..."), "{cut}");
        }
        assert!(end.starts_with("Prince of Persia"));
        assert!(middle.starts_with("Prince") && middle.ends_with(".png"));
        assert_eq!(fit(&font, name, width("..."), Cut::End), "...");
        assert_eq!(fit(&font, name, 1, Cut::End), "");
        // Drawn in a box too narrow for it, the line keeps its letters' own
        // widths: it ends where the cut line does.
        let mut pixels = vec![0; WIDTH * HEIGHT * 3];
        let mut canvas = Canvas::new(&mut pixels, &font, &font);
        let end_x = canvas.text(name, 10, 20, TEXT, Align::Left, Some(room));
        assert_eq!(end_x, 10 + width(&end));
    }

    #[test]
    fn a_cut_out_keeps_its_solid_pixels_and_a_lifted_part_goes_over_photos() {
        // A 2 by 2 square in a clear picture; one pixel only half solid.
        let mut rgba = vec![0; 4 * 3 * 4];
        for (x, y, a) in [(1, 1, 255), (2, 1, 128), (1, 2, 255), (2, 2, 127)] {
            let at = (y * 4 + x) * 4;
            rgba[at..at + 4].copy_from_slice(&[200, 100, 50, a]);
        }
        let cut = Photo::cut_out(4, 3, &rgba).unwrap();
        assert_eq!((cut.width, cut.height), (2, 2));
        assert_eq!(cut.mask.as_deref(), Some(&[255, 255, 255, 0][..]));
        assert!(Photo::cut_out(1, 1, &[9, 9, 9, 127]).is_none());
        let font = pop1mac::lettering::ours();
        let mut pixels = vec![0; WIDTH * HEIGHT * 3];
        let mut canvas = Canvas::new(&mut pixels, &font, &font);
        // Nothing to go over yet.
        canvas.lift(Rect::new(0, 0, 9, 9));
        canvas.cut_out(10, 20, 4, &cut);
        canvas.lift(Rect::new(12, 22, 30, 30));
        canvas.lift(Rect::new(100, 100, 110, 110));
        let overlays = canvas.take_overlays();
        assert_eq!(overlays.len(), 2);
        assert_eq!(overlays[0].rect, Rect::new(10, 20, 13, 23));
        assert!(overlays[0].photo().is_some() && overlays[1].lifted());
        assert_eq!(overlays[1].rect, Rect::new(12, 22, 30, 30));
        drop(canvas);
        let at = |x: usize, y: usize| &pixels[(y * WIDTH + x) * 3..][..3];
        assert_eq!(at(10, 20), [200, 100, 50]);
        // The clear corner leaves the page as it was.
        assert_eq!(at(13, 23), [0, 0, 0]);
    }

    #[test]
    fn a_dialogs_veil_dims_what_the_window_draws_and_lifting_covers_it() {
        let font = pop1mac::lettering::ours();
        let mut pixels = vec![0; WIDTH * HEIGHT * 3];
        let mut canvas = Canvas::new(&mut pixels, &font, &font);
        canvas.small("Level 3", (100, 50), TEXT, Align::Left, None);
        canvas.small("...", (100, 200), TEXT, Align::Left, None);
        canvas.dim(140);
        // Small print spreads no further than its own size.
        canvas.lift(Rect::new(0, 62, 639, 190));
        canvas.lift(Rect::new(90, 40, 110, 60));
        let overlays = canvas.take_overlays();
        assert_eq!(overlays.len(), 3);
        assert_eq!(overlays[0].light, 115);
        assert!(overlays[0].rect.right <= 100 + canvas.small_width("Level 3"));
        assert!(overlays[2].lifted() && overlays[2].light == 255);
    }

    #[test]
    fn the_veil_darkens_as_the_pop2_port_composites() {
        assert_eq!(darken([255, 128, 0], 100), [155, 78, 0]);
        assert_eq!(mix([0, 0, 0], [255, 255, 255], 0.5), [128, 128, 128]);
    }
}
