//! The PoP2 port's two picture tubes. SDL's renderers take no shaders of
//! ours, so the same beam, mask and scattered light are worked out here, a
//! part of the picture on each processor. It needs no graphics card and
//! comes out the same on every system.
use pop1mac::{preferences::Filter, screen::HEIGHT};
use std::{ops::Range, thread};

/// Distances are in the picture's pixels but for the phosphor, which keeps
/// to the window's own.
pub struct Tube {
    /// The beam's spot, across and down.
    spot: [f32; 2],
    /// How dark it is between two lines.
    lines: f32,
    /// How much the phosphor's colours show.
    mask: f32,
    /// How far bright light spreads in the glass.
    scatter: f32,
    saturation: f32,
    /// Every three rows of phosphor stand one aside of the last.
    staggered: bool,
}

static MACINTOSH: Tube = Tube {
    spot: [0.326, 0.309],
    lines: 0.199,
    mask: 0.063,
    scatter: 0.021,
    saturation: 1.015,
    staggered: false,
};

static ARCADE: Tube = Tube {
    spot: [0.423, 0.290],
    lines: 0.338,
    mask: 0.118,
    scatter: 0.074,
    saturation: 1.085,
    staggered: true,
};

/// The tube a filter shows the picture on, if any.
pub fn of(filter: Filter) -> Option<&'static Tube> {
    match filter {
        Filter::Original | Filter::Sharp => None,
        Filter::Macintosh => Some(&MACINTOSH),
        Filter::Arcade => Some(&ARCADE),
    }
}

/// The tube's light for a level of the signal is its power of this.
const GAMMA: f32 = 1.85;
/// How many rows away the glass still scatters light: one, one, two and four.
const REACH: usize = 8;

/// The first of the four pixels the beam blends, counted from two before
/// the picture, and how much of each.
type Blend = (usize, [f32; 4]);

/// A picture on a tube.
#[derive(Default)]
pub struct Monitor {
    tube: Option<&'static Tube>,
    /// The picture shown, three bytes to a pixel.
    picture: Vec<u8>,
    width: usize,
    across: Vec<Blend>,
    down: Vec<Blend>,
    /// Each colour's light, as wide as the window and as tall as the picture.
    light: [Vec<f32>; 3],
    /// What the window shows: four bytes to a pixel, red first.
    pub pixels: Vec<u8>,
}

impl Monitor {
    /// Show a picture as wide as `rgb` says and as tall as the game's,
    /// `width` by `height` window pixels. Returns the rows of `pixels` that
    /// changed.
    pub fn show(
        &mut self,
        rgb: &[u8],
        tube: &'static Tube,
        (width, height): (usize, usize),
    ) -> Range<usize> {
        let stride = rgb.len() / HEIGHT;
        let units = stride / 3;
        let same = self.tube.is_some_and(|last| std::ptr::eq(last, tube))
            && self.picture.len() == rgb.len()
            && (self.width, self.down.len()) == (width, height);
        let rows = if same {
            let rows = || {
                rgb.chunks_exact(stride)
                    .zip(self.picture.chunks_exact(stride))
            };
            let Some(first) = rows().position(|(new, old)| new != old) else {
                return 0..0;
            };
            let after = rows().rev().position(|(new, old)| new != old);
            first..HEIGHT - after.unwrap_or(0)
        } else {
            self.tube = Some(tube);
            self.width = width;
            self.across = blends(units, width, tube.spot[0]);
            self.down = blends(HEIGHT, height, tube.spot[1]);
            for light in &mut self.light {
                light.resize(width * HEIGHT, 0.0);
            }
            self.pixels.resize(width * height * 4, 0);
            0..HEIGHT
        };
        self.picture.clear();
        self.picture.extend_from_slice(rgb);
        // The rows whose light changes, and those it takes to work them out.
        let around = |reach| rows.start.saturating_sub(reach)..(rows.end + reach).min(HEIGHT);
        let (lit, taken) = (around(REACH), around(2 * REACH));
        let skipped = lit.start - taken.start;
        let source = rgb[taken.start * stride..taken.end * stride]
            .as_chunks::<3>()
            .0;
        let table: [f32; 256] = std::array::from_fn(|v| (v as f32 / 255.0).powf(GAMMA));
        let across = &self.across;
        thread::scope(|scope| {
            for (channel, light) in self.light.iter_mut().enumerate() {
                let out = &mut light[lit.start * width..lit.end * width];
                let table = &table;
                scope.spawn(move || {
                    let light = scattered(source, channel, table, units, tube.scatter);
                    spread(&light[skipped * units..], units, across, out);
                });
            }
        });
        // The beam blends four rows, two of them before its own.
        let touched = |&(first, _): &Blend| first < lit.end + 2 && first + 4 > lit.start + 2;
        let first = self.down.iter().position(touched).unwrap_or(0);
        let last = self.down.iter().rposition(touched).map_or(0, |y| y + 1);
        let count = thread::available_parallelism().map_or(1, usize::from);
        let part = (last - first).div_ceil(count).max(16);
        let out = &mut self.pixels[first * width * 4..last * width * 4];
        let (light, down) = (&self.light, &self.down);
        let pattern = &Pattern::new(tube, (width, height));
        thread::scope(|scope| {
            for (i, out) in out.chunks_mut(part * width * 4).enumerate() {
                scope.spawn(move || scan(out, light, down, first + i * part, pattern, width));
            }
        });
        first..last
    }
}

/// What the beam blends at each of `length` window pixels along `units` of
/// the picture's: a spot of this size, wider by the window's own pixel.
fn blends(units: usize, length: usize, spot: f32) -> Vec<Blend> {
    let step = units as f32 / length as f32;
    let width = spot * spot + step * step / 12.0;
    (0..length)
        .map(|i| {
            let at = (i as f32 + 0.5) * step - 0.5;
            let first = at.floor();
            let weights = [-1.0, 0.0, 1.0, 2.0]
                .map(|x: f32| (-0.5 * (x - (at - first)).powi(2) / width).exp());
            let sum: f32 = weights.iter().sum();
            ((first + 1.0) as usize, weights.map(|weight| weight / sum))
        })
        .collect()
}

/// Half of each pixel's light, and a quarter of each of those `step` pixels
/// to either side, then the same above and below. Past an edge is the edge.
fn soften(light: &[f32], units: usize, step: usize) -> Vec<f32> {
    let blend = |a: f32, b: f32, c: f32| (a + 2.0 * b + c) * 0.25;
    let mut wide = Vec::with_capacity(light.len());
    for row in light.chunks_exact(units) {
        let edge = |x: usize| {
            let (before, after) = (x.saturating_sub(step), (x + step).min(units - 1));
            blend(row[before], row[x], row[after])
        };
        wide.extend((0..step).map(edge));
        let rest = row.iter().zip(&row[step..]).zip(&row[2 * step..]);
        wide.extend(rest.map(|((&a, &b), &c)| blend(a, b, c)));
        wide.extend((units - step..units).map(edge));
    }
    let rows = light.len() / units;
    let row = |y: usize| &wide[y * units..][..units];
    let mut out = Vec::with_capacity(light.len());
    for y in 0..rows {
        let (above, below) = (row(y.saturating_sub(step)), row((y + step).min(rows - 1)));
        let rest = above.iter().zip(row(y)).zip(below);
        out.extend(rest.map(|((&a, &b), &c)| blend(a, b, c)));
    }
    out
}

/// One colour's light, with what the glass scatters of the bright parts.
fn scattered(
    picture: &[[u8; 3]],
    channel: usize,
    table: &[f32; 256],
    units: usize,
    amount: f32,
) -> Vec<f32> {
    let lit = |&v: &u8| table[usize::from(v)];
    let direct: Vec<f32> = picture.iter().map(|pixel| lit(&pixel[channel])).collect();
    let glow: Vec<f32> = picture
        .iter()
        .zip(&direct)
        .map(|(pixel, light)| {
            let brightest = pixel.iter().max().map_or(0.0, lit);
            light * ((brightest - 0.32) / 0.68).max(0.0)
        })
        .collect();
    let near = soften(&soften(&glow, units, 1), units, 1);
    let far = soften(&soften(&near, units, 2), units, 4);
    let glow = near
        .iter()
        .zip(&far)
        .map(|(near, far)| near + (far - near) * 0.31);
    let light = direct.iter().zip(glow);
    light
        .map(|(c, glow)| c + amount * glow * (1.0 - c))
        .collect()
}

/// Every row of the light in `out`, as wide as the window.
fn spread(light: &[f32], units: usize, across: &[Blend], out: &mut [f32]) {
    let mut wide = vec![0.0; units + 4];
    let rows = light
        .chunks_exact(units)
        .zip(out.chunks_exact_mut(across.len()));
    for (row, out) in rows {
        wide[2..units + 2].copy_from_slice(row);
        wide[..2].fill(row[0]);
        wide[units + 2..].fill(row[units - 1]);
        for (out, &(first, [a, b, c, d])) in out.iter_mut().zip(across) {
            let from = &wide[first..first + 4];
            *out = from[0] * a + from[1] * b + from[2] * c + from[3] * d;
        }
    }
}

/// The signal's level for the tube's light, `light` to the power of 1/1.85,
/// closer than a twentieth of one of 255 levels. Fitted to two square roots,
/// which the processor takes several at a time, unlike the power itself.
fn signal(light: f32) -> f32 {
    let half = light.sqrt();
    let x = half.sqrt();
    let curve = 1.003_212_9 + x * (-1.283_150_4 + x * (0.947_582_4 - x * 0.279_921_66));
    half * (0.612_391_9 + x * curve)
}

/// The nearest of 256 levels, 0 to 255: adding 2^23 leaves the whole number
/// in the last bits, which the processor does several at a time.
#[inline(always)]
pub fn byte(level: f32) -> u32 {
    (level.clamp(0.0, 255.0) + 8_388_608.0).to_bits() & 255
}

/// What the tube's face adds at the window's own pixels, counted from the
/// top left of the page: the dark between its lines and the phosphor.
pub struct Pattern {
    tube: &'static Tube,
    /// Half a turn of the beam's brightness to each of the window's rows.
    pitch: f32,
    /// How much each column shows of each colour, on the rows that stand
    /// straight and on those that stand aside.
    grilles: [[Vec<f32>; 3]; 2],
}

/// One of its rows.
pub struct Line<'a> {
    /// How much lighter the beam is here, and the phosphor.
    beam: f32,
    gap: f32,
    saturation: f32,
    pub grille: [&'a [f32]; 3],
}

impl Pattern {
    /// The face of a tube this many window pixels across and down.
    pub fn new(tube: &'static Tube, (width, height): (usize, usize)) -> Self {
        // One colour of the phosphor to each column in turn.
        let grille = |shift: usize, channel: usize| -> Vec<f32> {
            let own = |x: usize| (x + shift) % 3 == channel;
            let part = |x| if own(x) { tube.mask } else { -0.5 * tube.mask };
            (0..width).map(part).collect()
        };
        Self {
            tube,
            pitch: std::f32::consts::PI * HEIGHT as f32 / height as f32,
            grilles: [0, 1].map(|shift| [0, 1, 2].map(|channel| grille(shift, channel))),
        }
    }

    pub fn line(&self, y: usize) -> Line<'_> {
        let depth = self.tube.lines * self.pitch.sin() / self.pitch;
        let (shift, gap) = if self.tube.staggered {
            (y / 3 % 2, if y % 3 == 2 { 0.963 } else { 1.0185 })
        } else {
            (0, 1.0)
        };
        Line {
            beam: -depth * ((y as f32 + 0.5) * 2.0 * self.pitch).cos(),
            gap,
            saturation: self.tube.saturation,
            grille: self.grilles[shift].each_ref().map(Vec::as_slice),
        }
    }
}

impl Line<'_> {
    /// A pixel's levels, 0 to 1, as they show on the face, of 255. `grille`
    /// is its column's.
    #[inline(always)]
    pub fn show(&self, [r, g, b]: [f32; 3], grille: [f32; 3]) -> [f32; 3] {
        let luma = 0.23 * r + 0.69 * g + 0.08 * b;
        let bright = luma * luma;
        let shown = (1.0 + self.beam * (1.0 - 0.66 * bright)) * self.gap * 255.0;
        let mask = 1.0 - 0.56 * bright;
        let one = |level: f32, grille: f32| {
            let level = luma + (level - luma) * self.saturation;
            level * shown * (1.0 + grille * mask)
        };
        [one(r, grille[0]), one(g, grille[1]), one(b, grille[2])]
    }
}

/// The window's rows from `top` on.
fn scan(
    out: &mut [u8],
    light: &[Vec<f32>; 3],
    down: &[Blend],
    top: usize,
    pattern: &Pattern,
    width: usize,
) {
    let mut levels: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0.0; width]);
    for (i, out) in out.chunks_exact_mut(width * 4).enumerate() {
        let y = top + i;
        let (first, [wa, wb, wc, wd]) = down[y];
        for (levels, light) in levels.iter_mut().zip(light) {
            let [a, b, c, d] = [0, 1, 2, 3].map(|row| {
                let y = (first + row).saturating_sub(2).min(HEIGHT - 1);
                &light[y * width..][..width]
            });
            let levels = &mut levels[..width];
            for x in 0..width {
                levels[x] = signal(a[x] * wa + b[x] * wb + c[x] * wc + d[x] * wd);
            }
        }
        let line = pattern.line(y);
        let [r, g, b] = levels.each_ref().map(|level| &level[..width]);
        let [gr, gg, gb] = line.grille.map(|part| &part[..width]);
        let out = &mut out.as_chunks_mut::<4>().0[..width];
        for x in 0..width {
            let [r, g, b] = line
                .show([r[x], g[x], b[x]], [gr[x], gg[x], gb[x]])
                .map(byte);
            out[x] = (r | g << 8 | b << 16 | 255 << 24).to_le_bytes();
        }
    }
}

/// A finished picture `across` pixels wide, four bytes to a pixel, on the
/// face of a tube: the beam draws the game's 400 lines in `height` of its
/// rows.
pub fn cover(pixels: &mut [u8], across: usize, tube: &'static Tube, height: usize) {
    let pattern = &Pattern::new(tube, (across, height));
    let rows = pixels.len() / (across * 4);
    let count = thread::available_parallelism().map_or(1, usize::from);
    let part = rows.div_ceil(count).max(16);
    thread::scope(|scope| {
        for (i, rows) in pixels.chunks_mut(part * across * 4).enumerate() {
            scope.spawn(move || {
                for (j, row) in rows.chunks_exact_mut(across * 4).enumerate() {
                    let line = pattern.line(i * part + j);
                    let [gr, gg, gb] = line.grille.map(|part| &part[..across]);
                    let row = &mut row.as_chunks_mut::<4>().0[..across];
                    for x in 0..across {
                        let [r, g, b, _] = row[x].map(|v| f32::from(v) / 255.0);
                        let [r, g, b] = line.show([r, g, b], [gr[x], gg[x], gb[x]]).map(byte);
                        row[x] = (r | g << 8 | b << 16 | 255 << 24).to_le_bytes();
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 640;

    /// Lines, bright and dark areas and a few single pixels.
    fn picture() -> Vec<u8> {
        (0..WIDTH * HEIGHT)
            .flat_map(|i| {
                let (x, y) = (i % WIDTH, i / WIDTH);
                match (x / 80 + y / 50) % 4 {
                    0 => [255, 255, 255],
                    1 => [(x * 2 % 256) as u8, (y * 3 % 256) as u8, 40],
                    2 if (x + y) % 7 == 0 => [255, 180, 60],
                    2 => [0, 0, 0],
                    _ => [160 * (x % 2) as u8, 90, 200 * (y % 2) as u8],
                }
            })
            .collect()
    }

    /// One pixel of the tube straight from its formula, as the PoP2 port's
    /// shader has it, with none of the shortcuts.
    struct Slow {
        light: Vec<[f64; 3]>,
    }

    impl Slow {
        fn new(rgb: &[u8], tube: &Tube) -> Self {
            let lit = |v: u8| (f64::from(v) / 255.0).powf(1.85);
            let direct: Vec<[f64; 3]> = rgb
                .as_chunks::<3>()
                .0
                .iter()
                .map(|c| [lit(c[0]), lit(c[1]), lit(c[2])])
                .collect();
            let glow = direct.iter().map(|c| {
                let bright = c.iter().fold(0.0, |a: f64, &b| a.max(b));
                c.map(|v| v * ((bright - 0.32) / 0.68).max(0.0))
            });
            let soft = |from: &[[f64; 3]], step: isize| -> Vec<[f64; 3]> {
                (0..from.len())
                    .map(|i| {
                        let (x, y) = ((i % WIDTH) as isize, (i / WIDTH) as isize);
                        let mut sum = [0.0; 3];
                        for (dy, wy) in [(-step, 0.25), (0, 0.5), (step, 0.25)] {
                            for (dx, wx) in [(-step, 0.25), (0, 0.5), (step, 0.25)] {
                                let x = (x + dx).clamp(0, WIDTH as isize - 1) as usize;
                                let y = (y + dy).clamp(0, HEIGHT as isize - 1) as usize;
                                for (sum, v) in sum.iter_mut().zip(from[y * WIDTH + x]) {
                                    *sum += v * wx * wy;
                                }
                            }
                        }
                        sum
                    })
                    .collect()
            };
            let near = soft(&soft(&glow.collect::<Vec<_>>(), 1), 1);
            let far = soft(&soft(&near, 2), 4);
            let light = direct.iter().zip(near.iter().zip(&far));
            let light = light.map(|(c, (near, far))| {
                std::array::from_fn(|i| {
                    let glow = near[i] + (far[i] - near[i]) * 0.31;
                    c[i] + f64::from(tube.scatter) * glow * (1.0 - c[i])
                })
            });
            Self {
                light: light.collect(),
            }
        }

        fn pixel(&self, tube: &Tube, (x, y): (usize, usize), size: (usize, usize)) -> [f64; 3] {
            let step = [WIDTH as f64 / size.0 as f64, HEIGHT as f64 / size.1 as f64];
            let at = [
                (x as f64 + 0.5) * step[0] - 0.5,
                (y as f64 + 0.5) * step[1] - 0.5,
            ];
            let mut sum = [0.0; 3];
            let mut total = 0.0;
            for row in -1..3 {
                for column in -1..3 {
                    let from = [at[0].floor() + column as f64, at[1].floor() + row as f64];
                    let part = |axis: usize| {
                        let width = f64::from(tube.spot[axis]).powi(2) + step[axis].powi(2) / 12.0;
                        (-0.5 * (from[axis] - at[axis]).powi(2) / width).exp()
                    };
                    let weight = part(0) * part(1);
                    let px = from[0].clamp(0.0, WIDTH as f64 - 1.0) as usize;
                    let py = from[1].clamp(0.0, HEIGHT as f64 - 1.0) as usize;
                    for (sum, v) in sum.iter_mut().zip(self.light[py * WIDTH + px]) {
                        *sum += v * weight;
                    }
                    total += weight;
                }
            }
            let level = sum.map(|v| (v / total).powf(1.0 / 1.85));
            let luma = 0.23 * level[0] + 0.69 * level[1] + 0.08 * level[2];
            let pitch = std::f64::consts::PI * step[1];
            let depth = f64::from(tube.lines) * pitch.sin() / pitch;
            let line =
                1.0 - depth * ((y as f64 + 0.5) * 2.0 * pitch).cos() * (1.0 - 0.66 * luma * luma);
            let shift = if tube.staggered { y / 3 % 2 } else { 0 };
            let gap = match (tube.staggered, y % 3) {
                (false, _) => 1.0,
                (true, 2) => 0.963,
                (true, _) => 1.0185,
            };
            std::array::from_fn(|i| {
                let own = (x + shift) % 3 == i;
                let mask = f64::from(tube.mask) * if own { 1.0 } else { -0.5 };
                let level = luma + (level[i] - luma) * f64::from(tube.saturation);
                let mask = 1.0 + mask * (1.0 - 0.56 * luma * luma);
                (level * line * gap * mask).clamp(0.0, 1.0) * 255.0
            })
        }
    }

    #[test]
    fn a_tube_shows_what_its_formula_says() {
        let rgb = picture();
        for tube in [&MACINTOSH, &ARCADE] {
            let slow = Slow::new(&rgb, tube);
            // Whole, uneven and smaller than the picture.
            for size in [(1280, 800), (1728, 1080), (500, 312)] {
                let mut monitor = Monitor::default();
                assert_eq!(monitor.show(&rgb, tube, size), 0..size.1);
                assert_eq!(monitor.pixels.len(), size.0 * size.1 * 4);
                let edges = [0, 1, size.0 - 1].into_iter();
                let points = edges.flat_map(|x| [(x, 0), (x, size.1 - 1)]);
                for (x, y) in points.chain((0..6000).map(|i| (i * 37 % size.0, i * 53 % size.1))) {
                    let shown = &monitor.pixels[(y * size.0 + x) * 4..][..4];
                    assert_eq!(shown[3], 255);
                    for (&shown, level) in shown.iter().zip(slow.pixel(tube, (x, y), size)) {
                        let difference = (f64::from(shown) - level).abs();
                        assert!(
                            difference < 1.0,
                            "{shown} for {level} at {x},{y} of {size:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_change_shows_as_a_whole_new_picture_would() {
        let size = (864, 540);
        let mut rgb = picture();
        let mut monitor = Monitor::default();
        monitor.show(&rgb, &ARCADE, size);
        assert_eq!(monitor.show(&rgb, &ARCADE, size), 0..0);
        // The top, the middle and the foot of the picture, then most of it.
        for rows in [0..1, 180..196, 399..400, 3..390] {
            let before = monitor.pixels.clone();
            for value in &mut rgb[rows.start * WIDTH * 3..rows.end * WIDTH * 3] {
                *value = 255 - *value;
            }
            let changed = monitor.show(&rgb, &ARCADE, size);
            let mut fresh = Monitor::default();
            fresh.show(&rgb, &ARCADE, size);
            assert!(monitor.pixels == fresh.pixels, "{rows:?}");
            // Nothing outside the rows it names has changed.
            let stride = size.0 * 4;
            assert!(before[..changed.start * stride] == fresh.pixels[..changed.start * stride]);
            assert!(before[changed.end * stride..] == fresh.pixels[changed.end * stride..]);
            assert!(changed.len() < size.1 || rows.len() > 300, "{rows:?}");
        }
        // Another tube, size or width of page starts afresh.
        assert_eq!(monitor.show(&rgb, &MACINTOSH, size), 0..540);
        assert_eq!(monitor.show(&rgb, &MACINTOSH, (640, 400)), 0..400);
        let wide = vec![90; 712 * HEIGHT * 3];
        assert_eq!(monitor.show(&wide, &MACINTOSH, (712, 400)), 0..400);
    }

    #[test]
    fn only_the_crt_filters_have_a_tube() {
        assert_eq!(
            Filter::ALL.map(|filter| of(filter).is_some()),
            [false, false, true, true]
        );
    }
}
