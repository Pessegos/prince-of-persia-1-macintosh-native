//! What the window shows, from the back to the front: the game's picture,
//! a page with a layout of its own over it, and what keeps the window's own
//! sharpness over both. A tube shows the game through its glass, and what
//! lies over the game, at the window's own pixels already, on its phosphor.
//! Screenshots are put together here too, at their own size.
use crate::{
    display::Frame,
    host::enlarged,
    overlay::{Layer, Overlay},
    tube::{self, Monitor, Pattern, Tube, byte},
    ui::{Rect, Rgb},
};
use pop1mac::{
    preferences::Filter,
    screen::{HEIGHT, WIDTH},
};
use std::{ops::Range, sync::Arc, thread};

/// The PoP2 port's ground beside the game's picture under a wide page.
pub const BACKDROP: Rgb = [8; 3];

/// A page drawn by itself, clear where nothing is on it.
#[derive(Clone, Default, PartialEq)]
pub struct Sheet {
    /// How wide it is. It is always as tall as the game's picture.
    pub units: usize,
    /// Three bytes to a pixel, each already as dark as the pixel is clear.
    pub rgb: Vec<u8>,
    /// How solid each pixel is.
    pub cover: Vec<u8>,
}

impl Sheet {
    /// An empty one, this wide.
    pub fn clear(&mut self, units: usize) {
        self.units = units;
        self.rgb.clear();
        self.rgb.resize(units * HEIGHT * 3, 0);
        self.cover.clear();
        self.cover.resize(units * HEIGHT, 0);
    }

    /// Four bytes to a pixel, as a texture takes it.
    pub fn rgba(&self) -> Vec<u8> {
        let pixels = self.rgb.as_chunks::<3>().0.iter().zip(&self.cover);
        pixels.flat_map(|(&[r, g, b], &a)| [r, g, b, a]).collect()
    }
}

#[derive(Clone, Default)]
pub struct Scene {
    /// The game's picture, with the menu on it that takes its size.
    pub game: Vec<u8>,
    /// The page over it that has a layout of its own.
    pub page: Option<Sheet>,
    /// What the window draws sharp over them, placed in the page if there
    /// is one, or in the game's picture.
    pub overlays: Vec<Overlay>,
}

impl Scene {
    /// The game's picture alone.
    pub fn plain(game: Vec<u8>) -> Self {
        Self {
            game,
            ..Self::default()
        }
    }

    pub fn units(&self) -> usize {
        self.page.as_ref().map_or(WIDTH, |page| page.units)
    }

    /// The whole of it, `scale` times its own size, with nothing of the
    /// window's: neither its margins nor the size the game has in it.
    pub fn picture(&self, scale: usize, filter: Filter) -> Vec<u8> {
        let layout = Layout::whole(self.units(), scale);
        let solid = |rgb: &[u8]| -> Vec<u8> {
            let pixels = rgb.as_chunks::<3>().0.iter();
            pixels.flat_map(|&[r, g, b]| [r, g, b, 255]).collect()
        };
        let mut glass = Glass::default();
        let pixels = match tube::of(filter) {
            Some(tube) => glass.show(self, tube, layout).0,
            None => {
                let ground = solid(&enlarged(&self.game, WIDTH, scale));
                glass.pixels = vec![0; layout.size.0 * layout.size.1 * 4];
                let overlays = self.placed(layout);
                Work::new(self, &ground, None, layout, &overlays)
                    .paint(&mut glass.pixels, layout.area());
                &glass.pixels
            }
        };
        let pixels = pixels.as_chunks::<4>().0.iter();
        pixels.flat_map(|&[r, g, b, _]| [r, g, b]).collect()
    }

    /// What lies over it, where it comes out in this layout.
    fn placed(&self, layout: Layout) -> Vec<Placed> {
        let scale = [
            layout.size.0 as f32 / self.units() as f32,
            layout.size.1 as f32 / HEIGHT as f32,
        ];
        // Photos that come up at this size for the first time, such as a row
        // of a list that moves, each on a processor of its own.
        let photos = self.overlays.iter().filter_map(|overlay| {
            let photo = overlay.photo().filter(|photo| photo.mask.is_none())?;
            let area = pixels(overlay.rect, scale);
            let size = (area.width(), area.height());
            (!area.is_empty() && !photo.is_ready(size.0, size.1)).then_some((photo, size))
        });
        let photos: Vec<_> = photos.collect();
        if photos.len() > 1 {
            thread::scope(|scope| {
                for (photo, (width, height)) in photos {
                    scope.spawn(move || photo.shown_kept(width, height));
                }
            });
        }
        let place = |overlay| Placed::new(overlay, scale, layout.area());
        self.overlays.iter().map(place).collect()
    }
}

/// A part of a picture, its right and bottom edges left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    /// All of a picture this large.
    pub fn all((width, height): (usize, usize)) -> Self {
        Self::new(0, 0, width as i32, height as i32)
    }

    pub fn width(self) -> usize {
        (self.right - self.left).max(0) as usize
    }

    pub fn height(self) -> usize {
        (self.bottom - self.top).max(0) as usize
    }

    pub fn is_empty(self) -> bool {
        self.width() == 0 || self.height() == 0
    }

    /// What the two share.
    fn and(self, other: Self) -> Self {
        Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }

    /// The smallest that holds both.
    fn with(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }
}

/// The pixels a rectangle takes at this many to the unit, across and down.
fn pixels(rect: Rect, [across, down]: [f32; 2]) -> Area {
    Area::new(
        (rect.left as f32 * across).round() as i32,
        (rect.top as f32 * down).round() as i32,
        ((rect.right + 1) as f32 * across).round() as i32,
        ((rect.bottom + 1) as f32 * down).round() as i32,
    )
}

/// Where a scene and the game in it go, in the pixels it is shown at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub size: (usize, usize),
    game: Area,
}

impl Layout {
    /// The page here in the window and the game there.
    pub fn new(page: Frame, game: Frame) -> Self {
        let (left, top) = (game.left - page.left, game.top - page.top);
        let (width, height) = (game.width as i32, game.height as i32);
        Self {
            size: (page.width as usize, page.height as usize),
            game: Area::new(left, top, left + width, top + height),
        }
    }

    /// `units` across, this many times larger, the game in the middle.
    fn whole(units: usize, scale: usize) -> Self {
        let left = ((units - WIDTH) / 2 * scale) as i32;
        let (width, height) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);
        Self {
            size: (units * scale, HEIGHT * scale),
            game: Area::new(left, 0, left + width, height),
        }
    }

    fn area(self) -> Area {
        Area::all(self.size)
    }
}

/// Which pixels along a picture each of another size covers, and how much
/// of it each of them is.
struct Cells {
    first: Vec<usize>,
    /// `most` to each, the last of them nothing where fewer do.
    parts: Vec<f32>,
    most: usize,
}

impl Cells {
    fn new(from: usize, to: usize) -> Self {
        let step = from as f64 / to as f64;
        let most = step.ceil() as usize + 1;
        let mut parts = vec![0.0; to * most];
        let first = parts
            .chunks_exact_mut(most)
            .enumerate()
            .map(|(i, parts)| {
                let (start, end) = (i as f64 * step, (i + 1) as f64 * step);
                // Whole sizes end on a whole pixel, give or take the last bit.
                let first = ((start + 1e-6) as usize).min(from - 1);
                for (k, part) in parts.iter_mut().enumerate() {
                    let pixel = (first + k) as f64;
                    let share = (end.min(pixel + 1.0) - start.max(pixel)) / step;
                    *part = if share > 1e-6 { share as f32 } else { 0.0 };
                }
                let sum: f32 = parts.iter().sum();
                parts.iter_mut().for_each(|part| *part /= sum);
                first
            })
            .collect();
        Self { first, parts, most }
    }

    /// The pixels that pixel `i` covers, and how much of it each is.
    fn of(&self, i: usize) -> impl Iterator<Item = (usize, f32)> {
        let parts = self.parts[i * self.most..][..self.most].iter();
        let first = self.first[i];
        let parts = parts.enumerate().filter(|(_, part)| **part > 0.0);
        parts.map(move |(k, &part)| (first + k, part))
    }
}

/// A picture at another size, each pixel the mean of what it covers: it
/// keeps its pixels square when it grows, with only their edges blended.
pub fn resized(rgb: &[u8], from: (usize, usize), to: (usize, usize)) -> Vec<u8> {
    let (across, down) = (Cells::new(from.0, to.0), Cells::new(from.1, to.1));
    let rows = rgb.chunks_exact(from.0 * 3);
    let mut wide: Vec<f32> = Vec::with_capacity(to.0 * from.1 * 3);
    for row in rows {
        let row = row.as_chunks::<3>().0;
        for x in 0..to.0 {
            let mut sum = [0.0; 3];
            for (from, part) in across.of(x) {
                let pixel = row[from];
                for (sum, v) in sum.iter_mut().zip(pixel) {
                    *sum += f32::from(v) * part;
                }
            }
            wide.extend(sum);
        }
    }
    let stride = to.0 * 3;
    let mut out = Vec::with_capacity(stride * to.1);
    let mut sum = vec![0.0; stride];
    for y in 0..to.1 {
        sum.fill(0.0);
        for (from, part) in down.of(y) {
            for (sum, v) in sum.iter_mut().zip(&wide[from * stride..][..stride]) {
                *sum += v * part;
            }
        }
        out.extend(sum.iter().map(|&v| byte(v) as u8));
    }
    out
}

/// Something over the page, in the pixels the scene is shown at.
struct Placed {
    overlay: Overlay,
    /// Where it stands, and the part of that it may reach.
    whole: Area,
    seen: Area,
    ink: Ink,
}

enum Ink {
    /// Three bytes to a pixel.
    Photo(Arc<[u8]>),
    /// How solid each pixel is too: four bytes to each.
    CutOut(Vec<u8>),
    /// How solid each pixel is, of one colour.
    Words(Vec<u8>),
    Shade,
    /// The page itself again.
    Page,
}

impl Placed {
    fn new(overlay: &Overlay, scale: [f32; 2], bounds: Area) -> Self {
        let mut whole = pixels(overlay.rect, scale);
        let ink = match &overlay.layer {
            Layer::Photo(photo) if photo.mask.is_some() => {
                // Each of its pixels the nearest of its own, as the PoP2
                // port resizes its quill.
                let across = (overlay.rect.width() + 1) as f32 * scale[1];
                let height = photo.height_at(across).round().max(1.0) as usize;
                let width = across.round().max(1.0) as usize;
                whole.right = whole.left + width as i32;
                whole.bottom = whole.top + height as i32;
                let points = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
                let colours = points.flat_map(|(x, y)| {
                    let ([r, g, b], solid) = photo.sample(x, y, width, height);
                    [r, g, b, solid]
                });
                Ink::CutOut(colours.collect())
            }
            Layer::Photo(_) if whole.is_empty() => Ink::Page,
            Layer::Photo(photo) => Ink::Photo(photo.shown_kept(whole.width(), whole.height())),
            Layer::Lifted(_) => Ink::Page,
            Layer::Words(words) => match words.raster(scale[1]) {
                Some(raster) => {
                    let (right, bottom) = (raster.width as i32, raster.height as i32);
                    let (left, top) = (raster.x, raster.y);
                    whole = Area::new(left, top, left + right, top + bottom);
                    Ink::Words(raster.alpha)
                }
                None => {
                    whole = Area::default();
                    Ink::Page
                }
            },
            Layer::Shade(_) => Ink::Shade,
        };
        let clip = overlay.clip.map_or(bounds, |clip| {
            let [across, down] = scale;
            Area::new(
                (clip.left as f32 * across).floor() as i32,
                (clip.top as f32 * down).floor() as i32,
                ((clip.right + 1) as f32 * across).ceil() as i32,
                ((clip.bottom + 1) as f32 * down).ceil() as i32,
            )
        });
        Self {
            overlay: overlay.clone(),
            whole,
            seen: whole.and(clip).and(bounds),
            ink,
        }
    }

    /// Whether it looks just as `other` did.
    fn same(&self, other: &Self) -> bool {
        self.overlay.same(&other.overlay)
    }
}

/// A row of the scene while it is put together: what is finished, of 255,
/// and what goes on the phosphor yet, of 1.
struct Row {
    done: [Vec<f32>; 3],
    ink: [Vec<f32>; 3],
    /// How much of the game the page leaves in sight.
    clear: Vec<f32>,
}

impl Row {
    fn new(width: usize) -> Self {
        Self {
            done: std::array::from_fn(|_| vec![0.0; width]),
            ink: std::array::from_fn(|_| vec![0.0; width]),
            clear: vec![0.0; width],
        }
    }
}

/// A scene to be put together.
struct Work<'a> {
    layout: Layout,
    /// The game as it is shown, four bytes to a pixel.
    ground: &'a [u8],
    page: Option<(&'a Sheet, Cells, Cells)>,
    overlays: &'a [Placed],
    pattern: Option<Pattern>,
}

impl<'a> Work<'a> {
    fn new(
        scene: &'a Scene,
        ground: &'a [u8],
        tube: Option<&'static Tube>,
        layout: Layout,
        overlays: &'a [Placed],
    ) -> Self {
        let cells = |page: &'a Sheet| {
            let across = Cells::new(page.units, layout.size.0);
            (page, across, Cells::new(HEIGHT, layout.size.1))
        };
        Self {
            layout,
            ground,
            page: scene.page.as_ref().map(cells),
            overlays,
            pattern: tube.map(|tube| Pattern::new(tube, layout.size)),
        }
    }

    /// Put `area` of it together in a picture of the whole.
    fn paint(&self, out: &mut [u8], area: Area) {
        if area.is_empty() {
            return;
        }
        let stride = self.layout.size.0 * 4;
        let (top, bottom) = (area.top as usize, area.bottom as usize);
        let count = thread::available_parallelism().map_or(1, usize::from);
        let part = area.height().div_ceil(count).max(16);
        let out = &mut out[top * stride..bottom * stride];
        thread::scope(|scope| {
            for (i, out) in out.chunks_mut(part * stride).enumerate() {
                scope.spawn(move || self.rows(out, top + i * part, area));
            }
        });
    }

    /// The rows from `top` on, as wide as `area`.
    fn rows(&self, out: &mut [u8], top: usize, area: Area) {
        let width = area.width();
        let (mut row, mut spare) = (Row::new(width), Row::new(width));
        let mut kept = Vec::new();
        for (i, out) in out.chunks_exact_mut(self.layout.size.0 * 4).enumerate() {
            let y = top + i;
            self.under(y, area, &mut row, &mut kept);
            for placed in self.overlays {
                let seen = placed.seen.and(area);
                if !(seen.top..seen.bottom).contains(&(y as i32)) || seen.is_empty() {
                    continue;
                }
                let span = (seen.left - area.left) as usize..(seen.right - area.left) as usize;
                if matches!(placed.ink, Ink::Page) {
                    self.under(y, area, &mut spare, &mut kept);
                    for channel in 0..3 {
                        let (done, ink) = (&spare.done[channel], &spare.ink[channel]);
                        row.done[channel][span.clone()].copy_from_slice(&done[span.clone()]);
                        row.ink[channel][span.clone()].copy_from_slice(&ink[span.clone()]);
                    }
                } else {
                    placed.paint(y as i32, seen.left, span, &mut row);
                }
            }
            let out = &mut out.as_chunks_mut::<4>().0[area.left as usize..][..width];
            self.finish(y, area.left as usize, &row, out);
        }
    }

    /// The game and the page over it.
    fn under(&self, y: usize, area: Area, row: &mut Row, kept: &mut Vec<Scaled>) {
        let game = self.layout.game;
        for (channel, done) in row.done.iter_mut().enumerate() {
            done.fill(f32::from(BACKDROP[channel]));
        }
        if (game.top..game.bottom).contains(&(y as i32)) {
            let (left, right) = (area.left.max(game.left), area.right.min(game.right));
            if left < right {
                let at =
                    (y as i32 - game.top) as usize * game.width() + (left - game.left) as usize;
                let from = &self.ground.as_chunks::<4>().0[at..][..(right - left) as usize];
                let span = (left - area.left) as usize..(right - area.left) as usize;
                for (channel, done) in row.done.iter_mut().enumerate() {
                    for (done, pixel) in done[span.clone()].iter_mut().zip(from) {
                        *done = f32::from(pixel[channel]);
                    }
                }
            }
        }
        for ink in &mut row.ink {
            ink.fill(0.0);
        }
        let Some((page, across, down)) = &self.page else {
            return;
        };
        row.clear.fill(0.0);
        for (from, part) in down.of(y) {
            let at = kept.iter().position(|scaled| scaled.row == from);
            let at = at.unwrap_or_else(|| {
                if kept.len() > down.most {
                    kept.remove(0);
                }
                kept.push(Scaled::new(page, across, from, area));
                kept.len() - 1
            });
            let [r, g, b, clear] = &kept[at].planes;
            for (ink, from) in row.ink.iter_mut().zip([r, g, b]) {
                add(ink, from, part);
            }
            add(&mut row.clear, clear, part);
        }
        for done in &mut row.done {
            for (done, clear) in done.iter_mut().zip(&row.clear) {
                *done *= clear;
            }
        }
    }

    /// A row as the window takes it, `left` pixels into the scene.
    fn finish(&self, y: usize, left: usize, row: &Row, out: &mut [[u8; 4]]) {
        let width = out.len();
        let [dr, dg, db] = row.done.each_ref().map(|done| &done[..width]);
        let [r, g, b] = row.ink.each_ref().map(|ink| &ink[..width]);
        let pack = |[r, g, b]: [f32; 3]| {
            (byte(r) | byte(g) << 8 | byte(b) << 16 | 255 << 24).to_le_bytes()
        };
        let Some(pattern) = &self.pattern else {
            for x in 0..width {
                let ink = [r[x], g[x], b[x]].map(|v| v * 255.0);
                out[x] = pack([dr[x] + ink[0], dg[x] + ink[1], db[x] + ink[2]]);
            }
            return;
        };
        let line = pattern.line(y);
        let [gr, gg, gb] = line.grille.map(|part| &part[left..left + width]);
        for x in 0..width {
            let ink = line.show([r[x], g[x], b[x]], [gr[x], gg[x], gb[x]]);
            out[x] = pack([dr[x] + ink[0], dg[x] + ink[1], db[x] + ink[2]]);
        }
    }
}

fn add(to: &mut [f32], from: &[f32], part: f32) {
    for (to, v) in to.iter_mut().zip(from) {
        *to += v * part;
    }
}

/// A row of a page as wide as the scene shows it, each colour of 1, and how
/// much of the game it leaves in sight.
struct Scaled {
    row: usize,
    planes: [Vec<f32>; 4],
}

impl Scaled {
    fn new(page: &Sheet, across: &Cells, row: usize, area: Area) -> Self {
        let rgb = &page.rgb.as_chunks::<3>().0[row * page.units..][..page.units];
        let cover = &page.cover[row * page.units..][..page.units];
        let columns = area.left as usize..area.right as usize;
        let plane = |level: &dyn Fn(usize) -> u8| -> Vec<f32> {
            let of = |x| across.of(x).map(|(at, part)| f32::from(level(at)) * part);
            let level = |x| of(x).sum::<f32>() * (1.0 / 255.0);
            columns.clone().map(level).collect()
        };
        let [r, g, b] = [0, 1, 2].map(|channel| plane(&|at| rgb[at][channel]));
        let planes = [r, g, b, plane(&|at| 255 - cover[at])];
        Self { row, planes }
    }
}

impl Placed {
    /// Its part of row `y` of the scene, from `left` on, over `span` of the
    /// row as it stands.
    fn paint(&self, y: i32, left: i32, span: Range<usize>, row: &mut Row) {
        let width = self.whole.width();
        let at = (y - self.whole.top) as usize * width + (left - self.whole.left) as usize;
        let light = f32::from(self.overlay.light) / 255.0;
        // Each colour and how solid it is, over what is there.
        let mut put = |i: usize, colour: [f32; 3], solid: f32| {
            let x = span.start + i;
            for (channel, colour) in colour.into_iter().enumerate() {
                let (done, ink) = (&mut row.done[channel][x], &mut row.ink[channel][x]);
                *done *= 1.0 - solid;
                *ink = *ink * (1.0 - solid) + colour * light * solid / 255.0;
            }
        };
        match &self.ink {
            Ink::Photo(rgb) => {
                let from = &rgb.as_chunks::<3>().0[at..][..span.len()];
                for channel in 0..3 {
                    let done = &mut row.done[channel][span.clone()];
                    let ink = &mut row.ink[channel][span.clone()];
                    // One that stays plain is finished as it is.
                    let (to, none, light) = if self.overlay.plain {
                        (done, ink, light)
                    } else {
                        (ink, done, light / 255.0)
                    };
                    none.fill(0.0);
                    for (to, pixel) in to.iter_mut().zip(from) {
                        *to = f32::from(pixel[channel]) * light;
                    }
                }
            }
            Ink::CutOut(rgba) => {
                let from = &rgba.as_chunks::<4>().0[at..][..span.len()];
                for (i, &[r, g, b, solid]) in from.iter().enumerate().filter(|(_, p)| p[3] > 0) {
                    put(i, [r, g, b].map(f32::from), f32::from(solid) / 255.0);
                }
            }
            Ink::Words(alpha) => {
                let Layer::Words(words) = &self.overlay.layer else {
                    return;
                };
                let colour = words.colour.map(f32::from);
                let from = &alpha[at..][..span.len()];
                for (i, &solid) in from.iter().enumerate().filter(|(_, solid)| **solid > 0) {
                    put(i, colour, f32::from(solid) / 255.0);
                }
            }
            Ink::Shade => {
                let Layer::Shade(alpha) = self.overlay.layer else {
                    return;
                };
                let left = 1.0 - f32::from(alpha) / 255.0;
                for plane in row.done.iter_mut().chain(&mut row.ink) {
                    plane[span.clone()].iter_mut().for_each(|v| *v *= left);
                }
            }
            Ink::Page => (),
        }
    }
}

/// A scene on a tube, kept from one picture to the next so that only what
/// changes is put together again.
#[derive(Default)]
pub struct Glass {
    /// The game's picture.
    monitor: Monitor,
    /// What was put together last, if anything lay over the game.
    last: Option<Last>,
    pixels: Vec<u8>,
}

struct Last {
    tube: &'static Tube,
    layout: Layout,
    page: Option<Sheet>,
    overlays: Vec<Placed>,
}

impl Glass {
    /// The scene in this layout, four bytes to a pixel, and the part of it
    /// that differs from the last one.
    pub fn show(&mut self, scene: &Scene, tube: &'static Tube, layout: Layout) -> (&[u8], Area) {
        let game = layout.game;
        let size = (game.width(), game.height());
        let rows = self.monitor.show(&scene.game, tube, size);
        let moved = Area::new(
            game.left,
            game.top + rows.start as i32,
            game.right,
            game.top + rows.end as i32,
        );
        if scene.page.is_none() && scene.overlays.is_empty() {
            let all = self.last.take().is_some();
            let changed = if all { layout.area() } else { moved };
            return (&self.monitor.pixels, changed);
        }
        let overlays = scene.placed(layout);
        let last = self.last.take().filter(|last| {
            let units = |page: &Option<Sheet>| page.as_ref().map(|page| page.units);
            std::ptr::eq(last.tube, tube)
                && last.layout == layout
                && units(&last.page) == units(&scene.page)
        });
        let changed = match &last {
            Some(last) => {
                let page = last.page.as_ref().zip(scene.page.as_ref());
                let page = page.map_or(Area::default(), |(old, new)| redrawn(old, new, layout));
                let rows = if rows.is_empty() {
                    Area::default()
                } else {
                    moved
                };
                let over = rearranged(&last.overlays, &overlays);
                rows.with(page).with(over).and(layout.area())
            }
            None => layout.area(),
        };
        self.pixels.resize(layout.size.0 * layout.size.1 * 4, 0);
        let ground = &self.monitor.pixels;
        Work::new(scene, ground, Some(tube), layout, &overlays).paint(&mut self.pixels, changed);
        self.last = Some(Last {
            tube,
            layout,
            page: scene.page.clone(),
            overlays,
        });
        (&self.pixels, changed)
    }
}

/// The part of the scene where the page is not as it was.
fn redrawn(old: &Sheet, new: &Sheet, layout: Layout) -> Area {
    let units = new.units;
    let mut part: Option<(usize, usize, usize, usize)> = None;
    for y in 0..HEIGHT {
        let cover = y * units..(y + 1) * units;
        let rgb = cover.start * 3..cover.end * 3;
        let ((was, now), (hid, hides)) = (
            (&old.rgb[rgb.clone()], &new.rgb[rgb]),
            (&old.cover[cover.clone()], &new.cover[cover]),
        );
        if was == now && hid == hides {
            continue;
        }
        let differs =
            |x: &usize| was[x * 3..x * 3 + 3] != now[x * 3..x * 3 + 3] || hid[*x] != hides[*x];
        let first = (0..units).find(differs).unwrap_or(0);
        let last = (0..units).rfind(differs).unwrap_or(units - 1);
        let (left, top, right, _) = part.unwrap_or((first, y, last, y));
        part = Some((left.min(first), top, right.max(last), y));
    }
    let Some((left, top, right, bottom)) = part else {
        return Area::default();
    };
    let (across, down) = (
        layout.size.0 as f32 / units as f32,
        layout.size.1 as f32 / HEIGHT as f32,
    );
    // Every pixel that has any of them in it.
    Area::new(
        (left as f32 * across).floor() as i32 - 1,
        (top as f32 * down).floor() as i32 - 1,
        ((right + 1) as f32 * across).ceil() as i32 + 1,
        ((bottom + 1) as f32 * down).ceil() as i32 + 1,
    )
}

/// The part of the scene where what lies over the page is not as it was.
fn rearranged(old: &[Placed], new: &[Placed]) -> Area {
    let before = old.iter().zip(new).take_while(|(a, b)| a.same(b)).count();
    let (old, new) = (&old[before..], &new[before..]);
    let pairs = old.iter().rev().zip(new.iter().rev());
    let after = pairs.take_while(|(a, b)| a.same(b)).count();
    // As many as before: each in its own place may have changed or not.
    let (old, new) = (&old[..old.len() - after], &new[..new.len() - after]);
    let whole = |placed: &[Placed]| {
        let areas = placed.iter().map(|placed| placed.seen);
        areas.fold(Area::default(), Area::with)
    };
    if old.len() == new.len() {
        let pairs = old.iter().zip(new).filter(|(a, b)| !a.same(b));
        return pairs.fold(Area::default(), |area, (a, b)| {
            area.with(a.seen).with(b.seen)
        });
    }
    whole(old).with(whole(new))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        overlay::{SMALL, Words},
        ui::{self, Align, Canvas, Photo, darken},
    };
    use std::sync::LazyLock;

    /// A picture with something of every size in it.
    fn game() -> Vec<u8> {
        let level = |i: usize| (i / 3 * 7 % 251 + i / (WIDTH * 3) / 9 * 31 % 97) as u8;
        (0..WIDTH * HEIGHT * 3).map(level).collect()
    }

    fn noise(width: usize, height: usize) -> Photo {
        let level = |i: usize| (i * i % 253) as u8;
        Photo::new(width, height, (0..width * height * 3).map(level).collect())
    }

    /// A page 711 units wide with a panel, a photo on it as a screenshot has
    /// and as a saved game has, small print over both, and a dialog.
    fn scene(scroll: i32, veiled: bool) -> Scene {
        // Kept from one picture to the next, as the pages keep theirs.
        static PHOTOS: LazyLock<[Photo; 2]> = LazyLock::new(|| [noise(640, 400), noise(160, 100)]);
        let font = pop1mac::lettering::ours();
        let mut sheet = Sheet::default();
        sheet.clear(711);
        let mut canvas = Canvas::over(&mut sheet, 0, 711, &font, &font);
        canvas.dim(ui::DIM);
        canvas.panel(Rect::new(16, 8, 600, 375));
        canvas.clip(Some(Rect::new(30, 60, 160, 300)));
        for (i, photo) in PHOTOS.iter().enumerate() {
            let top = 70 + i as i32 * 80 - scroll;
            canvas.plain_photo(Rect::new(40, top, 135, top + 59), photo);
            canvas.small("17 Dec", (40, top + 64), ui::MUTED, Align::Left, None);
        }
        canvas.clip(None);
        canvas.photo(Rect::new(200, 70, 543, 284), &PHOTOS[0]);
        canvas.small("Level 3", (210, 80), ui::TEXT, Align::Left, None);
        if veiled {
            canvas.dim(140);
            canvas.panel(Rect::new(120, 90, 420, 200));
            canvas.lift(Rect::new(120, 90, 420, 200));
        }
        let overlays = canvas.take_overlays();
        drop(canvas);
        Scene {
            game: game(),
            page: Some(sheet),
            overlays,
        }
    }

    const MACINTOSH: Filter = Filter::Macintosh;

    fn tube(filter: Filter) -> &'static Tube {
        tube::of(filter).unwrap()
    }

    /// The window's layout for a page this wide over the game.
    fn layout(window: (u32, u32), units: usize, whole: bool) -> Layout {
        let game = Frame::new(window, WIDTH, whole);
        Layout::new(Frame::new(window, units, false), game)
    }

    #[test]
    fn a_larger_picture_shows_what_the_window_does() {
        let words = Words {
            ink: (2..5).flat_map(|x| (1..11).map(move |y| (x, y))).collect(),
            cap: 1,
            x: 100.0,
            y: 50.0,
            align: Align::Left,
            colour: [200, 100, 50],
            scale: SMALL,
            room: 99.0,
        };
        let photo = Photo::new(4, 1, [[250; 3], [0; 3], [250; 3], [0; 3]].concat());
        let mut overlays = vec![
            Overlay::new(Rect::new(10, 10, 11, 10), Layer::Photo(photo)),
            Overlay::new(Rect::new(0, 0, 0, 0), Layer::Words(words)),
        ];
        overlays[1].dim(100);
        overlays.push(Overlay::new(Rect::new(20, 20, 29, 29), Layer::Shade(128)));
        let mut scene = Scene::plain(vec![100; WIDTH * HEIGHT * 3]);
        scene.overlays = overlays;
        let big = scene.picture(3, Filter::Original);
        assert_eq!(big.len(), WIDTH * HEIGHT * 27);
        assert!(big == scene.picture(3, Filter::Sharp));
        let at = |x: usize, y: usize| &big[(y * WIDTH * 3 + x) * 3..][..3];
        // The photo keeps more detail than the page has.
        assert_ne!(at(30, 30), at(32, 30));
        // Words under a veil are as dark as the page under it.
        assert_eq!(at(305, 155), darken([200, 100, 50], 100));
        assert_eq!((at(60, 60)[0], at(59, 60)[0]), (50, 100));
    }

    #[test]
    fn a_plain_picture_is_the_page_over_the_game_pixel_for_pixel() {
        let rgb = game();
        assert!(Scene::plain(rgb.clone()).picture(1, Filter::Original) == rgb);
        let larger = enlarged(&rgb, WIDTH, 3);
        assert!(Scene::plain(rgb.clone()).picture(3, Filter::Sharp) == larger);
        // Drawn on a sheet over the game or on the game itself, a page of the
        // game's size comes out the same.
        let font = pop1mac::lettering::ours();
        let draw = |canvas: &mut Canvas<'_>| {
            canvas.dim(ui::DIM);
            canvas.panel(Rect::new(100, 60, 400, 200));
            canvas.text("Saved Games", 120, 80, ui::TEXT, Align::Left, None);
            ui::peach(canvas, 300, 100);
            canvas.small("17 Dec", (120, 120), ui::MUTED, Align::Left, None);
            canvas.take_overlays()
        };
        let mut scene = Scene::plain(rgb.clone());
        let mut sheet = Sheet::default();
        sheet.clear(WIDTH);
        let mut canvas = Canvas::over(&mut sheet, 0, WIDTH as i32, &font, &font);
        scene.overlays = draw(&mut canvas);
        drop(canvas);
        scene.page = Some(sheet);
        let mut merged = Scene::plain(rgb);
        let mut canvas = Canvas::new(&mut merged.game, &font, &font);
        merged.overlays = draw(&mut canvas);
        drop(canvas);
        for scale in [1, 2] {
            let [apart, merged] = [&scene, &merged].map(|s| s.picture(scale, Filter::Original));
            let most = apart.iter().zip(&merged).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(most <= Some(1), "{most:?}");
        }
    }

    #[test]
    fn the_game_under_a_page_keeps_its_tube_and_takes_no_second_one() {
        for (window, whole) in [
            ((1920, 1080), false),
            ((1920, 1080), true),
            ((700, 500), true),
        ] {
            let units = if window.0 == 1920 { 711 } else { WIDTH };
            let layout = layout(window, units, whole);
            let mut scene = Scene::plain(game());
            let mut sheet = Sheet::default();
            sheet.clear(units);
            let font = pop1mac::lettering::ours();
            Canvas::over(&mut sheet, 0, units as i32, &font, &font).dim(ui::DIM);
            scene.page = Some(sheet);
            let mut glass = Glass::default();
            let (shown, changed) = glass.show(&scene, tube(MACINTOSH), layout);
            assert_eq!(changed, layout.area());
            let mut monitor = Monitor::default();
            let game = layout.game;
            monitor.show(&scene.game, tube(MACINTOSH), (game.width(), game.height()));
            for (i, pixel) in shown.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = ((i % layout.size.0) as i32, (i / layout.size.0) as i32);
                let inside = x >= game.left && x < game.right && y >= game.top && y < game.bottom;
                let from = if inside {
                    let at = (y - game.top) as usize * game.width() + (x - game.left) as usize;
                    let [r, g, b, _] = monitor.pixels.as_chunks::<4>().0[at];
                    [r, g, b]
                } else {
                    BACKDROP
                };
                // Only the usual veil is over it.
                for (shown, level) in pixel.iter().zip(darken(from, ui::DIM)) {
                    assert!(shown.abs_diff(level) <= 1, "{shown} for {level} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn only_screenshots_on_their_page_go_without_the_filter() {
        for filter in [Filter::Macintosh, Filter::Arcade] {
            let scene = scene(0, false);
            let layout = layout((1920, 1080), 711, false);
            let mut glass = Glass::default();
            let shown = glass.show(&scene, tube(filter), layout).0;
            let shown = shown.as_chunks::<4>().0;
            let scale = [1919.0 / 711.0, 2.7];
            let photos: Vec<_> = scene
                .overlays
                .iter()
                .filter(|o| o.photo().is_some())
                .collect();
            assert_eq!(photos.iter().filter(|o| o.plain).count(), 2);
            for overlay in photos {
                let area = pixels(overlay.rect, scale);
                let photo = overlay
                    .photo()
                    .unwrap()
                    .shown_kept(area.width(), area.height());
                let differ = |(i, pixel): (usize, &[u8; 3])| {
                    let (x, y) = (i % area.width(), i / area.width());
                    let at = (area.top as usize + y) * 1919 + area.left as usize + x;
                    shown[at][..3] != pixel[..]
                };
                let pixels = photo.as_chunks::<3>().0;
                let differ = pixels.iter().enumerate().filter(|&p| differ(p)).count();
                if overlay.plain {
                    assert_eq!(differ, 0, "{:?}", overlay.rect);
                } else {
                    assert!(differ > pixels.len() / 2, "{differ} of {}", pixels.len());
                }
            }
            // A row of the panel is on the phosphor: PANEL through its pattern.
            let pattern = Pattern::new(tube(filter), layout.size);
            let y = 1000;
            let line = pattern.line(y);
            let level = ui::PANEL.map(|v| f32::from(v) / 255.0);
            for x in 60..100 {
                let grille = [0, 1, 2].map(|channel| line.grille[channel][x]);
                let wanted = line.show(level, grille).map(|v| byte(v) as u8);
                assert_eq!(shown[y * 1919 + x][..3], wanted, "{x}");
            }
        }
    }

    #[test]
    fn a_change_shows_as_the_whole_scene_drawn_again_would() {
        let mut steps = vec![scene(0, false), scene(0, false), scene(3, false)];
        steps.push(scene(47, false));
        steps.push(scene(47, true));
        steps.push(scene(47, false));
        let mut other = scene(47, false);
        other.game[WIDTH * 3 * 200..WIDTH * 3 * 210].fill(90);
        steps.push(other);
        let mut fewer = scene(47, false);
        fewer.overlays.remove(1);
        steps.push(fewer);
        // The page closes, and a notice comes and goes over the game alone.
        steps.push(Scene::plain(game()));
        let mut notice = Scene::plain(game());
        let plate = Rect::new(4, 360, 200, 380);
        notice.overlays = vec![Overlay::new(plate, Layer::Shade(128))];
        steps.push(notice);
        steps.push(Scene::plain(game()));
        for (window, whole) in [((1280, 720), false), ((1000, 562), true)] {
            let mut glass = Glass::default();
            let mut before = Vec::new();
            for (i, scene) in steps.iter().enumerate() {
                let layout = layout(window, scene.units(), whole);
                let (shown, changed) = glass.show(scene, tube(Filter::Arcade), layout);
                let mut fresh = Glass::default();
                let (wanted, _) = fresh.show(scene, tube(Filter::Arcade), layout);
                assert!(shown == wanted, "step {i}");
                // Nothing outside the part it names has changed.
                if before.len() == shown.len() {
                    let before: &Vec<u8> = &before;
                    let [now, was] = [shown, before].map(|pixels| pixels.as_chunks::<4>().0);
                    let pixels = now.iter().zip(was);
                    for (at, (now, was)) in pixels.enumerate() {
                        let (x, y) = ((at % layout.size.0) as i32, (at / layout.size.0) as i32);
                        let inside = (changed.left..changed.right).contains(&x)
                            && (changed.top..changed.bottom).contains(&y);
                        assert!(inside || now == was, "step {i}: {x},{y}");
                    }
                }
                before = shown.to_vec();
                match i {
                    1 => assert!(changed.is_empty(), "{changed:?}"),
                    // A list that moves leaves the rest of the page alone.
                    2 | 3 => assert!(changed.width() < layout.size.0 / 4, "{changed:?}"),
                    _ => (),
                }
            }
        }
    }

    #[test]
    fn a_picture_taken_of_a_tube_has_neither_margins_nor_the_windows_size() {
        let scene = scene(0, false);
        for scale in 1..=4 {
            let picture = scene.picture(scale, MACINTOSH);
            assert_eq!(picture.len(), 711 * 400 * 3 * scale * scale);
        }
        // The game alone is what a monitor of that size shows.
        let mut monitor = Monitor::default();
        monitor.show(&scene.game, tube(MACINTOSH), (1280, 800));
        let shown = monitor.pixels.as_chunks::<4>().0.iter();
        let shown: Vec<u8> = shown.flat_map(|&[r, g, b, _]| [r, g, b]).collect();
        assert!(Scene::plain(game()).picture(2, MACINTOSH) == shown);
    }

    #[test]
    fn a_resized_picture_has_the_mean_of_what_each_pixel_covers() {
        let grey = |levels: &[u8]| levels.iter().flat_map(|&v| [v; 3]).collect::<Vec<_>>();
        let two = grey(&[0, 200]);
        // Whole sizes keep every pixel square; others blend only the edge.
        assert_eq!(resized(&two, (2, 1), (4, 1)), grey(&[0, 0, 200, 200]));
        assert_eq!(resized(&two, (2, 1), (3, 1)), grey(&[0, 100, 200]));
        assert_eq!(resized(&two, (2, 1), (1, 1)), grey(&[100]));
        let four = grey(&[0, 90, 180, 30]);
        assert_eq!(resized(&four, (4, 1), (2, 1)), grey(&[45, 105]));
        assert_eq!(resized(&four, (4, 1), (4, 1)), four);
        let photo = noise(64, 40);
        assert!(resized(&photo.rgb, (64, 40), (192, 120)) == enlarged(&photo.rgb, 64, 3));
    }
}
