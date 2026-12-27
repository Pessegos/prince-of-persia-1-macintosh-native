//! The lintel of the exit door and the arch in the princess's palace.
//! The shortest margins belong to Controls and the three wide pages.
use super::{Canvas, GameData, PANEL, Palette, Rect, Setting, Sprite, sprite};
use pop1mac::graphics::TRANSPARENT;

const DUNGEON_SILL: &[usize] = &[2, 57, 56, 55, 53, 2, 58, 56, 56, 55, 54, 53, 2];

pub(super) enum Trim {
    Dungeon {
        post: Sprite,
        pillar: Sprite,
        left: Sprite,
        right: Sprite,
    },
    Palace {
        column: Sprite,
        arch: Sprite,
    },
}

impl Trim {
    pub(super) fn load(data: &GameData, setting: Setting) -> Option<Self> {
        Some(match setting {
            Setting::Dungeon(_) => {
                let mut post = sprite(data, 1200, 37, 29, 20)?.clone();
                // Soften the brightest face of the gateposts next to the text.
                for pixel in &mut post.pixels {
                    *pixel = match *pixel {
                        7 => 59,
                        58 | 59 => 57,
                        55 => 54,
                        other => other,
                    };
                }
                Self::Dungeon {
                    post,
                    pillar: sprite(data, 1200, 95, 40, 80)?.clone(),
                    left: sprite(data, 1200, 38, 70, 33)?.clone(),
                    right: sprite(data, 1200, 40, 26, 23)?.clone(),
                }
            }
            Setting::Palace => Self::Palace {
                column: sprite(data, 2200, 1, 44, 28)?.clone(),
                arch: sprite(data, 2200, 3, 16, 22)?.clone(),
            },
        })
    }

    pub(super) fn draw(&self, c: &mut Canvas, p: &Palette, r: Rect) {
        let mut art = Art { c, p };
        match self {
            Self::Dungeon {
                post,
                pillar,
                left,
                right,
            } => art.dungeon(r, post, pillar, left, right),
            Self::Palace { column, arch } => art.palace(r, column, arch),
        }
    }
}

struct Art<'a, 'b> {
    c: &'a mut Canvas<'b>,
    p: &'a Palette,
}

// Keep the chips and joints in place as the page is redrawn.
fn grain(x: i32, y: i32) -> i32 {
    let mut v = (x as u32).wrapping_mul(796541891) ^ (y as u32).wrapping_mul(1609587929);
    v = (v ^ (v >> 16)).wrapping_mul(0x7feb352d);
    v = (v ^ (v >> 15)).wrapping_mul(0x846ca68b);
    ((v ^ (v >> 16)) & 255) as i32
}
impl Art<'_, '_> {
    fn dot(&mut self, x: i32, y: i32, i: usize) {
        self.c.point(x, y, self.p[i])
    }
    fn h(&mut self, x: i32, m: i32, y: i32, i: usize) {
        self.c.fill(Rect::new(x, y, m, y), self.p[i])
    }
    fn v(&mut self, x: i32, y: i32, m: i32, i: usize) {
        self.c.fill(Rect::new(x, y, x, m), self.p[i])
    }
    fn block(&mut self, x: i32, y: i32, m: i32, n: i32, i: usize) {
        self.c.fill(Rect::new(x, y, m, n), self.p[i])
    }
    fn pit(&mut self, x: i32, y: i32) {
        let shade = 56;
        self.dot(x, y, shade - 1);
        self.dot(x + 1, y, shade - 2);
        self.dot(x, y + 1, shade - 2);
        self.dot(x + 1, y + 1, shade + 2);
        self.dot(x - 1, y + 1, shade - 1);
        self.dot(x, y + 2, shade + 1);
    }
    fn stone(&mut self, x: i32, y: i32, w: i32) {
        let h = 9;
        let face = 56;

        for j in 0..h {
            for i in 0..w {
                let (a, b) = (w - i - 1, h - j - 1);
                let (u, v) = (i.min(a), j.min(b));
                let k = grain(x + i, y + j);
                let worn = grain((x + i) / 4, (y + j) / 3);
                let round = 1;
                if u + v < round || (u + v == round && k < 55) {
                    continue;
                }
                let light = i.min(j);
                let dark = a.min(b);
                let mut s = if dark == 0 {
                    if k < 150 { 52 } else { 53 }
                } else if light == 0 {
                    if worn < 39 {
                        56
                    } else if k < 54 {
                        57
                    } else if i < 2 || k > 176 {
                        59
                    } else {
                        58
                    }
                } else if dark == 1 {
                    if worn < 75 || k < 96 { 53 } else { 54 }
                } else if dark == 2 && (worn < 125 || k < 60) {
                    55
                } else if light == 1 && (worn > 80 || k > 180) {
                    if k > 210 { 58 } else { 57 }
                } else if light == 2 && worn > 185 && k < 140 {
                    57
                } else if k < 8 {
                    face - 1
                } else if k > 247 {
                    face + 1
                } else {
                    face
                };
                if u + v == round {
                    s = if a < b && a > 0 { 55 } else { 53 }
                }
                self.dot(x + i, y + j, s)
            }
        }
    }
    fn part(&mut self, s: &Sprite, x: i32, y: i32, (sx, sy, w, h): (i32, i32, i32, i32)) {
        for j in 0..h {
            for i in 0..w {
                let value = s.pixels[(sy + j) as usize * s.width + (sx + i) as usize];
                if value != TRANSPARENT {
                    self.dot(x + i, y + j, value as usize);
                }
            }
        }
    }
    fn mould(&mut self, l: i32, a: i32, y: i32, colours: &[usize]) {
        for (j, &shade) in colours.iter().enumerate() {
            let yy = y + j as i32;
            self.h(l, a, yy, shade);
            if shade != 2 && shade > 52 && shade <= 59 {
                self.dot(l + 1, yy, (shade + 1).min(59));
                self.dot(a - 1, yy, (shade - 1).max(52));
                self.dot(a - 2, yy, (shade - 1).max(52));
            }
            self.dot(l, yy, 2);
            self.dot(a, yy, 2)
        }
    }
    fn embroidery(&mut self, door: &Sprite, band: &Sprite, cx: i32, y: i32) {
        let l = cx - 32;
        self.block(l - 2, y, l + 65, y + 7, 2);
        self.part(door, l, y, (32, 15, 38, 8));
        self.part(band, l + 38, y, (0, 15, 26, 8));
        for (x, c) in [(l - 3, 53), (l - 2, 52), (l + 65, 52), (l + 66, 57)] {
            self.v(x, y, y + 6, c);
        }
    }
    fn beads(&mut self, door: &Sprite, centre: i32, y: i32, count: i32) {
        let w = count * 5;
        let x = centre - w / 2;
        self.block(x - 1, y, x + w, y + 5, 2);
        for i in 0..count {
            self.part(door, x + i * 5, y + 1, (33, 11, 5, 4));
        }
        self.v(x - 2, y, y + 5, 53);
        self.v(x + w + 1, y, y + 5, 57);
    }
    // The doorway includes a black margin around the jaw. Where the
    // lintel passes behind it, keep just one pixel of the inner outline.
    fn skull(&mut self, door: &Sprite, x: i32, y: i32, lintel: i32, left: bool) {
        for row in 0..33 {
            let mut start = 0;
            let mut end = 31;
            if (lintel..lintel + 14).contains(&(y + row)) {
                let at = row as usize * door.width;
                let pixels = &door.pixels[at..at + 31];
                let stone = |&p: &u8| !matches!(p, 2 | TRANSPARENT);
                if left {
                    if let Some(i) = pixels.iter().rposition(stone) {
                        end = (i as i32 + 2).min(31);
                    }
                } else if let Some(i) = pixels.iter().position(stone) {
                    start = i.saturating_sub(1) as i32;
                }
            }
            self.part(door, x + start, y + row, (start, row, end - start, 1));
        }
    }

    // Fit the first two 40 x 40 stones of a room pillar to the tall pages.
    // The shaded face turns inwards on each side of the panel.
    fn jamb(&mut self, pillar: &Sprite, x: i32, right: bool) {
        self.v(x - 1, 16, 367, 2);
        self.v(x + 14, 16, 367, 2);
        for course in 0..22 {
            // Shift the sample by one pixel on alternate pairs of stones.
            let phase = (course / 2 + i32::from(right)) % 2;
            for row in 0..16 {
                // Preserve the joint, its highlight and the shadow at the foot.
                let sy = (course % 2) * 40
                    + match row {
                        0 => 0,
                        1 => 1 + phase,
                        15 => 38,
                        _ => row * 40 / 16 + phase,
                    };
                for col in 0..14 {
                    let sx = (col * 40 / 14 + 1 + phase).min(38);
                    let shade = match pillar.pixels[sy as usize * pillar.width + sx as usize] {
                        2 | TRANSPARENT => 52,
                        7 => 57,
                        i => i.saturating_sub(1).clamp(52, 57),
                    };
                    let dx = if right { 13 - col } else { col };
                    self.dot(x + dx, 16 + course * 16 + row, shade as usize);
                }
            }
        }
        let (l, r) = (x - 4, x + 17);
        self.block(l, 0, r, 8, 2);
        self.stone(l + 1, 1, 20);
        self.mould(l, r, 9, &[57, 55, 2]);
        self.mould(l + 2, r - 2, 12, &[56, 54, 53, 2]);
        self.mould(l + 2, r - 2, 368, &[2, 56, 54]);
        self.mould(l, r, 371, DUNGEON_SILL);
        self.pit(x + 5, 378);
    }

    fn dungeon(&mut self, r: Rect, post: &Sprite, pillar: &Sprite, door: &Sprite, band: &Sprite) {
        let wide = r.left == 16;
        let m = (r.left + r.right) / 2;
        let y = (r.top - 10).max(0);
        let tight = r.top < 12;
        let foot = if wide {
            371
        } else if tight {
            376
        } else {
            r.bottom - 5
        };
        let inset = if tight { -2 } else { 7 };
        let (l, a) = (r.left + inset, r.right - inset);
        if !tight {
            self.c
                .fill(Rect::new(l - 4, y + 11, a + 5, foot + 1), PANEL);
            for d in 0..3 {
                self.v(l + d, y + 9, foot, [2, 54, 52][d as usize]);
                self.v(a - d, y + 9, foot, [2, 54, 52][d as usize]);
            }
        }
        // Continue the lintel behind the rounded edges of both skulls.
        let overlap = if tight { 0 } else { 10 };
        self.mould(
            l - overlap,
            a + overlap,
            y,
            if tight {
                &[2, 58, 56, 56, 55, 54, 53, 52, 2, 57, 55, 2]
            } else {
                &[2, 58, 56, 56, 55, 54, 53, 52, 2, 57, 56, 55, 53, 2]
            },
        );
        self.mould(
            l,
            a,
            foot,
            if wide {
                DUNGEON_SILL
            } else if tight {
                &[2, 58, 56, 56, 55, 54, 53, 2]
            } else {
                &[2, 57, 56, 55, 53, 2, 58, 56, 56, 55, 54, 53, 52, 2]
            },
        );
        let seam = foot + if tight && !wide { 1 } else { 6 };
        for j in -9i32..=9 {
            let bx = m + j * 60;
            if bx < l + 5 || bx > a - 5 {
                continue;
            }
            for q in 0..6 {
                let sx = bx + if j % 2 == 0 { q / 4 } else { -q / 4 };
                self.dot(sx, y + 1 + q, 52);
                self.dot(sx + 1, y + 1 + q, 57);
                self.dot(bx + q / 4, seam + q, 52);
                self.dot(bx + q / 4 + 1, seam + q, 57);
            }
            let dx = bx + 12 + grain(j, 6) % 22;
            if dx <= a + 1 {
                self.pit(dx, y + 2)
            }
            let dx = bx + 14 + grain(j, 1) % 22;
            if dx < a - 3 {
                self.pit(dx, seam + 1)
            }
        }
        self.embroidery(door, band, m, y + 2);
        // End the last row of beads before the capstone on either side.
        let clearance = if tight { 13 } else { 0 };
        for side in [-1, 1] {
            let w = (if side < 0 { m - l } else { a - m }) - clearance;
            self.beads(door, m + side * 47, y + 3, 3);
            let mut d = 60;
            while d < w - 12 {
                let end = (d + 60).min(w);
                let count = (end - d - 8) / 5;
                if count > 0 {
                    self.beads(door, m + side * ((end + d) / 2), y + 3, count)
                }
                d += 60;
            }
        }
        if tight {
            self.jamb(pillar, l - 6, false);
            self.jamb(pillar, a - 7, true);
            return;
        }
        let base = foot + 16;
        for o in [l - 26, a + 1] {
            let skull = (r.top - 28).max(0);
            let cap = skull + 33;
            let end = base - 24;
            self.block(o, skull + 29, o + 25, end, 2);
            self.skull(door, o - 3, skull, y, o < m);
            self.block(o - 3, cap, o + 28, cap + 8, 2);
            self.stone(o - 3, cap, 31);
            let mut pos = cap + 9;
            while pos < end {
                self.part(post, o, pos, (3, 4, 26, (end - pos).min(16)));
                pos += 16;
            }
            self.v(o, cap + 9, end - 1, 52);
            self.v(o + 25, cap + 9, end - 1, 52);
            self.mould(o - 1, o + 26, end, &[2, 57, 55, 53, 52]);
            self.mould(o - 3, o + 28, end + 5, &[2, 58, 56, 55, 53, 52, 2]);
            self.block(o - 3, end + 12, o + 28, base - 3, 2);
            self.stone(o - 2, end + 12, 30);
            self.mould(o - 5, o + 30, base - 5, &[2, 57, 56, 54, 52, 2]);
        }
    }
    fn jewel(&mut self, cx: i32, cy: i32, s: i32) {
        for y in -s..=s {
            for x in -s..=s {
                let d = x.abs() + y.abs();
                if d > s {
                    continue;
                }
                let light = y + x / 2 < 0;
                let i = if d == s {
                    60
                } else if d == s - 1 {
                    if light { 34 } else { 31 }
                } else if d == s - 2 {
                    if light { 64 } else { 32 }
                } else if d == s - 3 {
                    139
                } else if (x, y) == (-1, -1) {
                    7
                } else if light {
                    40
                } else {
                    140
                };
                self.dot(cx + x, cy + y, i);
            }
        }
    }
    fn star(&mut self, cx: i32, cy: i32, r: i32) {
        for y in -r..=r {
            for x in -r..=r {
                let (u, v) = (x.abs(), y.abs());
                let d = (u + v).min(u.max(v) + r / 3);
                if d > r {
                    continue;
                }
                let s = if d >= r {
                    60
                } else if d == r - 1 {
                    if x + y < 0 { 34 } else { 64 }
                } else if d == r - 2 {
                    31
                } else if d >= r - 4 {
                    70
                } else if u == v {
                    64
                } else {
                    186
                };
                self.dot(cx + x, cy + y, s)
            }
        }
        self.jewel(cx, cy, r - 4);
    }

    fn radiance(&mut self, x: i32, y: i32, h: i32) {
        let sh = [60, 31, 32, 64, 33, 33, 34, 7, 34, 33, 64, 32, 31, 30, 60];
        for (i, c) in sh.into_iter().enumerate() {
            self.v(x - 7 + i as i32, y, h, c)
        }
    }
    fn capital(&mut self, x: i32, y: i32, d: i32) {
        for (j, w) in [
            15i32, 15, 15, 15, 15, 14, 14, 14, 13, 12, 10, 9, 9, 9, 9, 8, 7, 7, 7, 9, 9, 9, 9, 8, 7,
        ]
        .into_iter()
        .enumerate()
        {
            let pos = y + j as i32 * d;
            for i in -w..=w {
                let c = if i.abs() == w || matches!(j, 0 | 4 | 10 | 14 | 19 | 23) {
                    60
                } else if matches!(j, 1 | 11 | 20) {
                    34
                } else if matches!(j, 3 | 9 | 13 | 22) {
                    31
                } else if j == 2 {
                    64
                } else {
                    [31, 32, 64, 33, 33, 34, 7, 34, 33, 64, 32, 31, 30]
                        [((i + w) * 13 / (2 * w + 1)) as usize]
                };
                self.dot(x + i, pos, c)
            }
        }
    }
    fn palace(&mut self, r: Rect, column: &Sprite, arch: &Sprite) {
        let wide = r.left == 16;
        let tight = r.top < 12;
        let high = r.top >= 46;
        let mid = (r.left + r.right) / 2;
        let (left, right) = if wide {
            (r.left, r.right)
        } else {
            (r.left - 5, r.right + 5)
        };
        let offset = if high {
            r.top - 46
        } else {
            (r.top - 16).max(0)
        };
        let bottom = if wide {
            371
        } else if tight {
            376
        } else {
            r.bottom - 3
        };
        let join = offset + if high { 48 } else { 9 };
        self.c.fill(Rect::new(left, join, right, bottom), PANEL);

        // A tall arch on the main menu, a shallow one above long lists.
        let (outside, inside): (&[usize], &[usize]) = if high {
            (&[60, 34, 33, 64, 30], &[60, 30, 32, 64, 33, 34, 31])
        } else {
            (&[60, 34, 32], &[60, 32, 34])
        };
        let sill: &[usize] = if tight && !wide {
            &[60, 34, 33, 64, 34, 32, 30, 60]
        } else {
            &[60, 34, 33, 31, 33, 64, 33, 34, 64, 32, 30, 60]
        };
        for x in left..=right {
            let u = (mid - x).abs();
            let (top, inner) = if high {
                let dome = |radius: f64, height: f64| {
                    let v = (1.0 - f64::from(u) / radius).max(0.0);
                    (height * v * v).round() as i32
                };
                let edge = ((f64::from(u) / 206.).powi(8) * 9.).round() as i32;
                (26 - dome(87., 21.), 47 - dome(96., 19.) + edge)
            } else {
                let (rise, width, limit) = if tight { (4, 12, 13) } else { (10, 18, 22) };
                let top = rise - rise * (74 - u).max(0).pow(2) / (74 * 74);
                (top, (width + top).min(limit))
            };
            if offset + inner < join {
                self.c
                    .fill(Rect::new(x, offset + inner + 1, x, join), PANEL);
            }
            for y in top..=inner {
                let colour = if let Some(&v) = outside.get((y - top) as usize) {
                    v
                } else if let Some(&v) = inside.get((inner - y) as usize) {
                    v
                } else {
                    let row = (y - if high { 21 } else { 1 }).rem_euclid(16) + 6;
                    arch.pixels[row as usize * arch.width + ((u + 8) % 16) as usize] as usize
                };
                self.dot(x, y + offset, colour);
            }
            for (i, &shade) in sill.iter().enumerate() {
                self.dot(x, bottom + i as i32, shade)
            }
        }
        let base = if tight { 370 } else { bottom + 2 };
        let top = offset + if high { 22 } else { 0 };
        let h = offset
            + if high {
                59
            } else if tight {
                34
            } else {
                38
            };
        for x in [left, right] {
            self.radiance(x, h, base);
            self.capital(x, h, 1);
            self.capital(x, base, -1);
            self.block(x - 14, top, x + 14, h, 60);
            self.block(x - 13, top + 1, x + 13, h - 1, 33);
            self.v(x - 13, top + 1, h - 1, 34);
            self.v(x + 13, top + 1, h - 1, 31);
            for j in top + 4..=h - 4 {
                self.part(
                    column,
                    x - 11,
                    j,
                    (21, 4 + (j - (top + h) / 2 + 12).rem_euclid(24), 23, 1),
                )
            }
            self.mould(x - 15, x + 15, top, &[60, 34, 33, 31]);
            self.mould(x - 15, x + 15, h - 3, &[34, 64, 31, 60]);
            self.mould(x - 15, x + 15, base - 3, &[60, 34, 33, 31]);
            self.block(x - 14, base + 1, x + 14, base + 12, 60);
            self.block(x - 13, base + 1, x + 13, base + 12, 33);
            self.v(x - 13, base + 1, base + 12, 34);
            self.v(x + 13, base + 1, base + 12, 31);
            self.mould(x - 16, x + 16, base + 9, &[60, 34, 64, 31, 60]);
        }
        let (dx, dy, size) = if high {
            self.star(mid, offset + 17, 12);
            (22, 24, 5)
        } else if tight {
            self.jewel(mid, offset + 6, 6);
            (20, 8, 4)
        } else {
            self.star(mid, offset + 10, 10);
            (20, 14, 5)
        };
        for side in [-1, 1] {
            self.jewel(mid + side * dx, offset + dy, size)
        }
    }
}
