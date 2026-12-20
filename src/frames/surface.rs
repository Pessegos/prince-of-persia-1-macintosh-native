//! The background is stationary across the panel and its rows. Only the
//! bevel depends on the individual button, even when the selection moves.
use super::{GameData, Palette, Rect, Rgb, Setting, Sprite, sprite};
use pop1mac::screen::{HEIGHT, WIDTH};

enum Pattern {
    Stone { chips: Vec<u8>, wall: Sprite },
    Diamonds([u8; 256]),
}

pub(super) struct Surface {
    pattern: Pattern,
    tones: [[Rgb; 256]; 3],
}

impl Surface {
    pub(super) fn load(data: &GameData, setting: Setting, palette: &Palette) -> Option<Self> {
        let pattern = match setting {
            Setting::Palace => {
                let arch = sprite(data, 2200, 3, 16, 22)?;
                let diamonds = std::array::from_fn(|i| {
                    let x = (i + 8) % 16;
                    let y = (i / 16 + 6) % 16;
                    let index = arch.pixels[(6 + y) * arch.width + x];
                    // Let the arch's gold scrollwork show through at a quarter strength.
                    match palette[index as usize][0] {
                        0..=115 => 100,
                        116..=160 => 78,
                        161..=213 => 24,
                        _ => 0,
                    }
                });
                Pattern::Diamonds(diamonds)
            }
            Setting::Dungeon(_) => {
                let wall = sprite(data, 1360, 10, 64, 42)?;
                let post = sprite(data, 1200, 95, 23, 100)?;
                let floor = sprite(data, 1200, 37, 59, 111)?;
                Pattern::Stone {
                    chips: chips(wall, post, floor),
                    wall: wall.clone(),
                }
            }
        };
        Some(Self::new(pattern, setting, palette))
    }

    fn new(pattern: Pattern, setting: Setting, palette: &Palette) -> Self {
        let colours = setting.colours();
        let tones = std::array::from_fn(|role| {
            let base = colours[role];
            std::array::from_fn(|index| {
                std::array::from_fn(|k| {
                    let value = i32::from(base[k]);
                    match pattern {
                        Pattern::Diamonds(_) => {
                            let weight = index.min(100) as i32;
                            let ink = i32::from(colours[0][k] / 6);
                            ((value * (400 - weight) + ink * weight + 200) / 400) as u8
                        }
                        Pattern::Stone { .. } => {
                            // The flat face of the stone is colour 56. Preserve
                            // the original highlights and pits at 12% relief.
                            let index = if index == 255 { 2 } else { index };
                            let delta = i32::from(palette[index][k]) - i32::from(palette[56][k]);
                            ((value * 100 + delta.max(-2 * value) * 12 + 50) / 100).clamp(0, 255)
                                as u8
                        }
                    }
                })
            })
        });
        Self { pattern, tones }
    }
    pub(super) fn fill(&self, role: usize) -> Fill<'_> {
        Fill {
            pattern: &self.pattern,
            tones: &self.tones[role],
            raised: role != 0,
        }
    }
}
pub struct Fill<'a> {
    pattern: &'a Pattern,
    tones: &'a [Rgb; 256],
    raised: bool,
}
impl Fill<'_> {
    pub fn at(&self, r: Rect, x: i32, y: i32) -> Rgb {
        let index = match self.pattern {
            Pattern::Diamonds(tile) => tile[((y & 15) * 16 + (x & 15)) as usize],
            Pattern::Stone { chips, wall } => {
                let i = y as usize * WIDTH + x.rem_euclid(WIDTH as i32) as usize;
                if self.raised && r.width() > 10 {
                    bevel(wall, r, x, y).unwrap_or(chips[i])
                } else {
                    chips[i]
                }
            }
        };
        self.tones[index as usize]
    }
}

// Read the edges at half size. r is the area inside the one-pixel outline.
fn bevel(wall: &Sprite, r: Rect, x: i32, y: i32) -> Option<u8> {
    let (left, right, top, bottom) = (
        2 * (x - r.left),
        2 * (r.right - x),
        2 * (y - r.top),
        2 * (r.bottom - y),
    );
    let side = if left < 4 {
        Some(left + 1)
    } else if right < 5 {
        Some(62 - right)
    } else {
        None
    };
    let u = side.unwrap_or(7 + (left + (r.top - 1) * 5).rem_euclid(47));
    let v = if top < 2 {
        1 + top
    } else if bottom < 3 {
        41 - bottom
    } else if side.is_some() {
        5 + (top + (r.top - 1) / 3).rem_euclid(30)
    } else {
        return None;
    };
    Some(wall.pixels[v as usize * wall.width + u as usize])
}

// Clusters of chipped stone on the wall, gatepost and floor. Only the
// coordinates are fixed. Read each mark from the imported scenery.
fn chips(wall: &Sprite, post: &Sprite, floor: &Sprite) -> Vec<u8> {
    let mut result = vec![56; WIDTH * HEIGHT];
    let mut stamp = |(source, sx, sy, w, h): (&Sprite, i32, i32, i32, i32), x: i32, y: i32| {
        let (ww, hh) = ((w + 1) / 2, (h + 1) / 2);
        let (x, y) = (x + (w - ww) / 2, y + (h - hh) / 2);
        for j in 0..hh {
            for i in 0..ww {
                // Carry the deepest pit or brightest nick in each footprint.
                // Keep the Mac palette and avoid smoothing the one-pixel cuts.
                let mut val = 56u8;
                for v in j * h / hh..(j + 1) * h / hh {
                    for u in i * w / ww..(i + 1) * w / ww {
                        let s = source.pixels[(sy + v) as usize * source.width + (sx + u) as usize];
                        if (52..=59).contains(&s) && s.abs_diff(56) > val.abs_diff(56) {
                            val = s;
                        }
                    }
                }
                if (0..WIDTH as i32).contains(&(x + i))
                    && (0..HEIGHT as i32).contains(&(y + j))
                    && val != 56
                {
                    result[(j + y) as usize * WIDTH + (i + x) as usize] = val;
                }
            }
        }
    };
    let large = [
        (wall, 10, 10, 15, 12),
        (wall, 36, 8, 16, 15),
        (wall, 14, 25, 9, 6),
        (wall, 5, 29, 8, 8),
        (wall, 18, 5, 12, 4),
        (post, 4, 53, 8, 9),
        (post, 5, 64, 8, 10),
        (wall, 29, 15, 18, 13),
        (wall, 19, 29, 10, 7),
        (wall, 39, 9, 12, 6),
        (wall, 10, 11, 8, 6),
        (post, 4, 94, 8, 6),
    ];
    let small = [
        (wall, 30, 17, 6, 5),
        (wall, 29, 9, 7, 2),
        (wall, 31, 33, 6, 4),
        (wall, 48, 15, 5, 4),
        (wall, 26, 9, 5, 3),
        (wall, 13, 5, 4, 5),
        (post, 7, 49, 6, 4),
        (floor, 31, 96, 10, 4),
        (floor, 51, 101, 8, 4),
        (floor, 18, 106, 5, 5),
        (wall, 15, 26, 7, 5),
        (wall, 47, 19, 7, 6),
    ];
    let mut seed = 64126u32;
    let mut pick = |max: i32| {
        let old = seed;
        seed = ((old ^ 0x569a).wrapping_add(old >> 16) & 65535) * 0x6a59;
        (((seed.wrapping_add(old) & 65535) * max as u32) >> 16) as i32
    };
    // Use a local copy of the scenery generator so opening a menu
    // never takes a random number from the game.
    // The chips themselves are half size and their centres 75% as far apart.
    let spacing = 75;
    for row in -1..=1 + (HEIGHT as i32 * 100 / (17 * spacing)) {
        let mut x = pick(30) - 32;
        let mut prev = large.len();
        while x < WIDTH as i32 {
            let y = (row * 17 + pick(7)) * spacing / 100;
            let mut k = pick(large.len() as i32) as usize;
            if k == prev {
                k = (k + 5) % large.len();
            }
            prev = k;
            let cut = large[k];
            stamp(cut, x, y);
            let gap = 11 + pick(19);
            for i in 0..1 + pick(3) {
                let chip = small[pick(small.len() as i32) as usize];
                stamp(chip, x + cut.3 + pick(gap - 6), y + pick(9) + i * 4 - 2);
            }
            x += (cut.3 + gap) * spacing / 100;
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_size_relief_stays_put_as_focus_moves() {
        let setting = Setting::Dungeon(1);
        let mut palette = [[0; 3]; 256];
        palette[57] = [100; 3];
        let mut wall = Sprite {
            width: 64,
            height: 42,
            x: 0,
            y: 0,
            pixels: vec![56; 64 * 42],
        };
        wall.pixels[64 + 3] = 57;
        let surface = Surface::new(
            Pattern::Stone {
                chips: vec![56; WIDTH * HEIGHT],
                wall,
            },
            setting,
            &palette,
        );
        let row = Rect::new(11, 10, 30, 22);
        for role in [1, 2] {
            let base = setting.colours()[role];
            let fill = surface.fill(role);
            assert_eq!(fill.at(row, 11, 10), base);
            assert_eq!(fill.at(row, 12, 10), base.map(|v| v + 12));
            assert_eq!(fill.at(row, 12, 12), base);
        }
    }

    #[test]
    fn the_diamonds_repeat_at_quarter_strength_across_rows() {
        let mut tile = [0; 256];
        tile[0] = 100;
        let surface = Surface::new(Pattern::Diamonds(tile), Setting::Palace, &[[0; 3]; 256]);
        let fill = surface.fill(1);
        let row = Rect::new(10, 10, 90, 30);
        assert_eq!(fill.at(row, 16, 16), [13, 28, 62]);
        assert_eq!(fill.at(row, 32, 16), fill.at(row, 16, 16));
        assert_eq!(fill.at(row, 33, 16), Setting::Palace.colours()[1]);
    }
}
