//! What the window draws over a finished page at its own resolution: photos
//! at their own sharpness, small lettering, and parts of the page brought
//! over them. The page itself is 400 units tall, too few for the small
//! print the PoP2 port writes at 70% in its own pages.
use crate::{
    host::enlarged,
    ui::{Align, Photo, Rect, Rgb, darken},
};
use pop1mac::screen::HEIGHT;

/// The size of the small print on the saves, screenshots and cutscenes
/// pages, as in the PoP2 port.
pub const SMALL: f32 = 0.7;

/// Something the window draws over the page, in the order given.
#[derive(Clone)]
pub struct Overlay {
    /// Where it goes, in the picture's units; words say it themselves.
    pub rect: Rect,
    pub layer: Layer,
    /// How much of its light is left under the veils drawn over it, of 255.
    pub light: u8,
    /// The only part of the picture it may reach, if not all of it.
    pub clip: Option<Rect>,
}

#[derive(Clone)]
pub enum Layer {
    /// A photo or a cut-out, filling its rectangle.
    Photo(Photo),
    /// A part of the page itself, over what lies below it: made afresh each
    /// time the page is drawn.
    Lifted(Photo),
    Words(Words),
    /// Black over what lies below, at this opacity.
    Shade(u8),
}

impl Overlay {
    pub fn new(rect: Rect, layer: Layer) -> Self {
        Self {
            rect,
            layer,
            light: 255,
            clip: None,
        }
    }

    /// A veil at `alpha` goes over it.
    pub fn dim(&mut self, alpha: u8) {
        self.light = darken([self.light; 3], alpha)[0];
    }

    pub fn photo(&self) -> Option<&Photo> {
        match &self.layer {
            Layer::Photo(photo) => Some(photo),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn lifted(&self) -> bool {
        matches!(self.layer, Layer::Lifted(_))
    }

    /// `colour` as the veils over this leave it.
    pub fn lit(&self, colour: Rgb) -> Rgb {
        darken(colour, 255 - self.light)
    }
}

/// A line of lettering, drawn from its font's own pixels.
#[derive(Clone)]
pub struct Words {
    /// The strokes, from the top left of the font's strike.
    pub ink: Vec<(i32, i32)>,
    /// Rows from the top of the strike to the top of its capitals.
    pub cap: i32,
    /// Where they stand, and the top of their capitals.
    pub x: f32,
    pub y: f32,
    pub align: Align,
    pub colour: Rgb,
    /// Units to each of the font's pixels.
    pub scale: f32,
    /// The widest they may come out, in units.
    pub room: f32,
}

/// Lettering as the window's own pixels: how solid each one is.
pub struct Raster {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
    pub alpha: Vec<u8>,
}

impl Words {
    /// The first and last columns with ink, and the first and last rows.
    fn bounds(&self) -> Option<(i32, i32, i32, i32)> {
        self.ink.iter().fold(None, |bounds, &(x, y)| {
            let (l, r, t, b) = bounds.unwrap_or((x, x, y, y));
            Some((l.min(x), r.max(x), t.min(y), b.max(y)))
        })
    }

    /// Window pixels to each of the font's, `window` to the unit: a whole
    /// number when one is near, as in the PoP2 port, so every stroke comes
    /// out even, unless that would be wider than the words' room.
    fn factor(&self, window: f32, columns: i32) -> f32 {
        let factor = self.scale * window;
        let whole = factor.round();
        let fits = whole <= factor || columns as f32 * whole <= self.room * window;
        if whole >= 1.0 && (factor - whole).abs() <= 0.25 && fits {
            whole
        } else {
            factor
        }
    }

    /// The words at `window` pixels to the unit. Between whole sizes each of
    /// the font's pixels keeps its size and only its edges blend, as the
    /// window shows the rest of the page.
    pub fn raster(&self, window: f32) -> Option<Raster> {
        let (first, last, top, bottom) = self.bounds()?;
        let factor = self.factor(window, last + 1);
        // Placed by the strokes, on whole pixels of the window.
        let strike = match self.align {
            Align::Left => (self.x * window).round(),
            Align::Centre => {
                ((self.x + 0.5) * window - (first + last + 1) as f32 * factor / 2.0).round()
            }
            Align::Right => ((self.x + 1.0) * window - (last + 1) as f32 * factor).round(),
        };
        let caps = (self.y * window).round();
        let left = (strike + first as f32 * factor).floor();
        let above = (caps + (top - self.cap) as f32 * factor).floor();
        let width = (strike + (last + 1) as f32 * factor).ceil() - left;
        let height = (caps + (bottom + 1 - self.cap) as f32 * factor).ceil() - above;
        let (width, height) = (width as usize, height as usize);
        let mut cover = vec![0.0f32; width * height];
        // The output pixels from `from` a font pixel long, and how much of
        // each it covers.
        let span = |from: f32, most: usize| {
            let to = from + factor;
            (from.max(0.0) as usize..(to.ceil().max(0.0) as usize).min(most))
                .map(move |i| (i, (to.min(i as f32 + 1.0) - from.max(i as f32)).max(0.0)))
        };
        for &(x, y) in &self.ink {
            let (x, y) = (
                strike + x as f32 * factor - left,
                caps + (y - self.cap) as f32 * factor - above,
            );
            for (row, down) in span(y, height) {
                for (column, across) in span(x, width) {
                    cover[row * width + column] += down * across;
                }
            }
        }
        Some(Raster {
            x: left as i32,
            y: above as i32,
            width,
            height,
            alpha: cover
                .iter()
                .map(|c| (c.min(1.0) * 255.0).round() as u8)
                .collect(),
        })
    }
}

/// The page, `width` pixels across, `scale` times larger with everything
/// over it as a window of that size shows it.
pub fn compose(page: &[u8], width: usize, overlays: &[Overlay], scale: usize) -> Vec<u8> {
    let scale = scale.max(1);
    let mut out = enlarged(page, width, scale);
    let (across, down) = ((width * scale) as i32, (HEIGHT * scale) as i32);
    let at = |x: i32, y: i32| {
        ((0..across).contains(&x) && (0..down).contains(&y))
            .then(|| ((y * across + x) * 3) as usize)
    };
    for overlay in overlays {
        let (rect, size) = (overlay.rect, scale as i32);
        let (left, top) = (rect.left * size, rect.top * size);
        let (w, h) = (
            (rect.right - rect.left + 1).max(1) * size,
            (rect.bottom - rect.top + 1).max(1) * size,
        );
        let clip = overlay.clip;
        let within = |x: i32, y: i32| clip.is_none_or(|clip| clip.contains(x / size, y / size));
        let mut put = |x: i32, y: i32, colour: Rgb, alpha: u8| {
            if let Some(at) = at(x, y).filter(|_| within(x, y)) {
                for (was, new) in out[at..at + 3].iter_mut().zip(overlay.lit(colour)) {
                    let (a, b) = (u32::from(*was), u32::from(new));
                    let alpha = u32::from(alpha);
                    *was = ((a * (255 - alpha) + b * alpha + 127) / 255) as u8;
                }
            }
        };
        match &overlay.layer {
            Layer::Photo(photo) if photo.mask.is_some() => {
                let h = (photo.height_at(w as f32).round() as i32).max(1);
                for y in 0..h {
                    for x in 0..w {
                        let (colour, alpha) =
                            photo.sample(x as usize, y as usize, w as usize, h as usize);
                        put(left + x, top + y, colour, alpha);
                    }
                }
            }
            Layer::Photo(photo) | Layer::Lifted(photo) => {
                let rgb = photo.reduced(w as usize, h as usize);
                for (i, &colour) in rgb.as_chunks::<3>().0.iter().enumerate() {
                    put(left + i as i32 % w, top + i as i32 / w, colour, 255);
                }
            }
            Layer::Words(words) => {
                if let Some(raster) = words.raster(scale as f32) {
                    for (i, &alpha) in raster.alpha.iter().enumerate() {
                        let (x, y) = ((i % raster.width) as i32, (i / raster.width) as i32);
                        put(raster.x + x, raster.y + y, words.colour, alpha);
                    }
                }
            }
            Layer::Shade(alpha) => {
                for y in top..top + h {
                    for x in left..left + w {
                        put(x, y, [0; 3], *alpha);
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pop1mac::screen::WIDTH;

    /// A capital-like bar three pixels wide and ten tall, two columns in.
    fn bar(align: Align, room: f32) -> Words {
        Words {
            ink: (2..5).flat_map(|x| (1..11).map(move |y| (x, y))).collect(),
            cap: 1,
            x: 100.0,
            y: 50.0,
            align,
            colour: [200, 100, 50],
            scale: SMALL,
            room,
        }
    }

    #[test]
    fn small_words_take_a_whole_size_when_one_is_near_and_fits() {
        let words = bar(Align::Left, 100.0);
        // A 1080-line screen has 2.7 pixels to the unit: 1.89 becomes 2.
        let raster = words.raster(2.7).unwrap();
        assert_eq!((raster.width, raster.height), (6, 20));
        assert!(raster.alpha.iter().all(|&a| a == 255));
        assert_eq!((raster.x, raster.y), (270 + 4, 135));
        // At twice the size 1.4 stays, and only the edges blend.
        let raster = words.raster(2.0).unwrap();
        assert_eq!((raster.y, raster.height), (100, 14));
        let row = &raster.alpha[..raster.width];
        assert_eq!(row.iter().filter(|&&a| a == 255).count(), 4);
        let ink: f32 = row.iter().map(|&a| f32::from(a) / 255.0).sum();
        assert!((ink - 3.0 * 1.4).abs() < 0.02, "{ink}");
        // No room for the larger size: the words keep their own.
        let tight = bar(Align::Left, 3.6).raster(2.7).unwrap();
        assert!(tight.height == 19, "{}", tight.height);
    }

    #[test]
    fn words_stand_by_their_strokes_on_either_side_and_in_the_middle() {
        let right = bar(Align::Right, 100.0).raster(3.0).unwrap();
        assert_eq!(right.x + right.width as i32, 101 * 3);
        let centre = bar(Align::Centre, 100.0).raster(3.0).unwrap();
        let middle = centre.x as f32 + centre.width as f32 / 2.0;
        assert!((middle - 100.5 * 3.0).abs() <= 0.5);
    }

    #[test]
    fn a_larger_picture_shows_what_the_window_does() {
        let page = vec![100; WIDTH * HEIGHT * 3];
        let photo = Photo::new(4, 1, [[250; 3], [0; 3], [250; 3], [0; 3]].concat());
        let mut overlays = vec![
            Overlay::new(Rect::new(10, 10, 11, 10), Layer::Photo(photo)),
            Overlay::new(Rect::new(0, 0, 0, 0), Layer::Words(bar(Align::Left, 99.0))),
        ];
        overlays[1].dim(100);
        overlays.push(Overlay::new(Rect::new(20, 20, 29, 29), Layer::Shade(128)));
        let big = compose(&page, WIDTH, &overlays, 3);
        assert_eq!(big.len(), WIDTH * HEIGHT * 27);
        let at = |x: usize, y: usize| &big[(y * WIDTH * 3 + x) * 3..][..3];
        // The photo keeps more detail than the page has.
        assert_ne!(at(30, 30), at(32, 30));
        // Words under a veil are as dark as the page under it.
        assert_eq!(at(305, 155), darken([200, 100, 50], 100));
        assert_eq!((at(60, 60)[0], at(59, 60)[0]), (50, 100));
    }
}
