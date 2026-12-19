//! Where the picture goes in the window, as in the PoP2 port: as large as
//! fits, or in whole multiples of its own pixels, centred on black.
use pop1mac::screen::HEIGHT;

/// The picture's place in the window, in the window's own pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    /// How wide the picture is in its own pixels. It is always 400 tall.
    units: usize,
}

impl Frame {
    /// A picture `units` wide in a window of this size. `whole` takes the
    /// largest whole multiple that fits; a window smaller than the picture
    /// still shows all of it.
    pub fn new((across, down): (u32, u32), units: usize, whole: bool) -> Self {
        let (across, down) = (across.max(1), down.max(1));
        let (w, h) = (units.max(1) as u32, HEIGHT as u32);
        let times = (across / w).min(down / h);
        let part = |length: u32, of: u32, to: u32| {
            (u64::from(length) * u64::from(of) / u64::from(to)).max(1) as u32
        };
        let (width, height) = if whole && times > 0 {
            (w * times, h * times)
        } else if u64::from(across) * u64::from(h) <= u64::from(down) * u64::from(w) {
            (across, part(across, h, w))
        } else {
            (part(down, w, h), down)
        };
        Self {
            left: (across - width) as i32 / 2,
            top: (down - height) as i32 / 2,
            width,
            height,
            units: units.max(1),
        }
    }

    /// Window pixels to each of the picture's, down a column of it.
    pub fn scale(&self) -> f32 {
        self.height as f32 / HEIGHT as f32
    }

    /// A rectangle of the picture's, its size included, in the window.
    pub fn rect(&self, x: f32, y: f32, width: f32, height: f32) -> (f32, f32, f32, f32) {
        let (across, down) = (self.width as f32 / self.units as f32, self.scale());
        (
            self.left as f32 + x * across,
            self.top as f32 + y * down,
            width * across,
            height * down,
        )
    }

    /// Where a point of the window falls in the picture.
    pub fn point(&self, x: f32, y: f32) -> (i16, i16) {
        let convert = |v: f32, start: i32, length: u32, units: usize| {
            ((v - start as f32) * units as f32 / length as f32).floor() as i16
        };
        (
            convert(x, self.left, self.width, self.units),
            convert(y, self.top, self.height, HEIGHT),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pop1mac::screen::WIDTH;

    fn size(window: (u32, u32), whole: bool) -> (u32, u32) {
        let frame = Frame::new(window, WIDTH, whole);
        (frame.width, frame.height)
    }

    #[test]
    fn integer_scaling_takes_the_largest_whole_multiple_in_the_middle() {
        for (window, times, corner) in [
            ((1280, 800), 2, (0, 0)),
            ((1920, 1080), 2, (320, 140)),
            ((2560, 1440), 3, (320, 120)),
            ((3440, 1440), 3, (760, 120)),
            ((3840, 2160), 5, (320, 80)),
            ((1367, 771), 1, (363, 185)),
            ((640, 400), 1, (0, 0)),
        ] {
            let frame = Frame::new(window, WIDTH, true);
            assert_eq!(size(window, true), (640 * times, 400 * times), "{window:?}");
            assert_eq!((frame.left, frame.top), corner, "{window:?}");
            assert_eq!(frame.scale(), times as f32);
            // The corners of the picture, and just outside them.
            let (left, top) = (corner.0 as f32, corner.1 as f32);
            let (right, bottom) = (left + frame.width as f32, top + frame.height as f32);
            assert_eq!(frame.point(left, top), (0, 0));
            assert_eq!(frame.point(right - 0.5, bottom - 0.5), (639, 399));
            assert_eq!(frame.point(left - 0.5, top - 0.5), (-1, -1));
            assert_eq!(frame.point(right, bottom), (640, 400));
        }
    }

    #[test]
    fn a_window_smaller_than_the_picture_still_shows_all_of_it() {
        for window in [(639, 400), (640, 399), (500, 300), (320, 200), (1, 1)] {
            assert_eq!(
                Frame::new(window, WIDTH, true),
                Frame::new(window, WIDTH, false)
            );
        }
        assert_eq!(size((500, 300), true), (480, 300));
        assert_eq!(size((0, 0), true), (1, 1));
    }

    #[test]
    fn otherwise_the_picture_fills_the_window_one_way() {
        assert_eq!(size((1920, 1080), false), (1728, 1080));
        assert_eq!(size((2560, 1440), false), (2304, 1440));
        assert_eq!(size((3440, 1440), false), (2304, 1440));
        assert_eq!(size((3840, 2160), false), (3456, 2160));
        assert_eq!(size((640, 480), false), (640, 400));
        let frame = Frame::new((1920, 1080), WIDTH, false);
        assert_eq!((frame.left, frame.top), (96, 0));
        // A wide page's picture is as wide as the window's shape allows.
        let wide = Frame::new((3440, 1440), 955, false);
        assert_eq!((wide.left, wide.width, wide.height), (1, 3438, 1440));
    }

    #[test]
    fn the_pointer_and_what_is_drawn_agree_in_every_window() {
        for window in [(1280, 800), (1920, 1080), (1367, 771), (500, 300)] {
            for (units, whole) in [(WIDTH, false), (WIDTH, true), (700, false)] {
                let frame = Frame::new(window, units, whole);
                for (x, y) in [(0, 0), (8, 20), (320, 200), (639, 399)] {
                    let (left, top, width, height) = frame.rect(x as f32, y as f32, 1.0, 1.0);
                    let middle = frame.point(left + width / 2.0, top + height / 2.0);
                    assert_eq!(middle, (x, y), "{window:?} {units} {whole}");
                }
            }
        }
    }
}
