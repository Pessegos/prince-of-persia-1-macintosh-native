//! Draw lists for the 640 × 400 colour game. A tile contributes to several
//! layers, sometimes in the next column or one row above its own position.

use crate::{
    environment::Environment,
    level::{Level, Position, Tile},
    occlusion::{Depth, Overlap, Overlaps},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Draw {
    pub bank: i16,
    pub slot: usize,
    /// Position of the sprite's registration point in screen pixels.
    pub x: i16,
    pub y: i16,
    pub clip_top: i16,
    /// Zero means no extra clipping on the right.
    pub clip_right: i16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fill {
    pub x: i16,
    pub y: i16,
    pub width: i16,
    pub height: i16,
    pub colour: u8,
}

#[derive(Debug, Default)]
pub struct Scenery {
    pub back_fills: Vec<Fill>,
    pub back: Vec<Draw>,
    /// Slabs and ledges interleaved with actors in cell order.
    pub(crate) middle: Vec<((i16, Depth), Draw)>,
    pub front_fills: Vec<Fill>,
    pub front: Vec<Draw>,
}

const WALL: Tile = Tile {
    kind: 20,
    flags: 0,
    modifier: 0,
};
const FLOOR: Tile = Tile {
    kind: 1,
    flags: 0,
    modifier: 0,
};
const EMPTY: Tile = Tile {
    kind: 0,
    flags: 0,
    modifier: 0,
};

/// Render an initialized level. The room above contributes a narrow strip
/// along the ceiling. At an unlinked top edge this strip is solid flooring.
pub fn room(level: &Level, number: u8, palace: bool, tick: u32) -> Scenery {
    draw_room(
        level,
        number,
        palace,
        tick,
        None,
        None,
        &Overlaps::default(),
    )
}

/// During play the simulation owns all animation phases.
pub(crate) fn player_room(
    level: &Level,
    number: u8,
    palace: bool,
    env: &Environment,
    player_tile: Option<(i8, i16)>,
    mut overlaps: Overlaps,
) -> Scenery {
    let bank = if palace { 2200 } else { 1200 };
    let mut falling = Vec::new();
    for slab in env.falling_slabs() {
        let x = i16::from(slab.position.tile % 10) * 64;
        // The Mac reads the coordinate as an unsigned byte. A slab just
        // across the seam at -1 must not show through from the room below.
        let y = if slab.position.room == 0 {
            continue;
        } else if slab.position.room == number && (0..210).contains(&slab.y) {
            slab.y
        } else if level
            .room(number)
            .is_some_and(|r| r.up == slab.position.room && slab.y >= 174)
        {
            slab.y - 189
        } else if level
            .room(number)
            .is_some_and(|r| r.down == slab.position.room && (0..18).contains(&slab.y))
        {
            slab.y + 192
        } else {
            continue;
        };
        falling.push((overlaps.slab(x / 64, y), x, y));
    }
    let mut list = draw_room(level, number, palace, 0, Some(env), player_tile, &overlaps);
    // A detached slab retains the last tilted pose of the loose floor.
    falling.sort_by_key(|&(_, _, y)| -y);
    for (order, x, y) in falling {
        for (slot, dx, dy) in [(70, 0, -6), (74, 0, 0), (72, 64, -2)] {
            list.middle.push((
                (order, Depth::Sprite(2 * y)),
                Draw {
                    bank,
                    slot,
                    x: x + dx,
                    y: 2 * y + dy,
                    clip_top: 0,
                    clip_right: 0,
                },
            ));
        }
    }
    // Two slabs in the same cell keep the lower one behind the higher
    // one. Only the comparison with an actor uses ascending y.
    list.middle.sort_by_key(|&((cell, _), _)| cell);
    list
}

fn draw_room(
    level: &Level,
    number: u8,
    palace: bool,
    tick: u32,
    env: Option<&Environment>,
    player_tile: Option<(i8, i16)>,
    overlaps: &Overlaps,
) -> Scenery {
    let mut list = Scenery::default();
    let Some(current) = level.room(number) else {
        return list;
    };
    let mut items = Vec::new();
    let colours = wall_colours(number);
    let at = |room: u8, index: usize, fallback: Tile| {
        let pos = Position {
            room,
            tile: index as u8,
        };
        let mut tile = level.tile(pos).unwrap_or(fallback);
        if tile.kind == 13 && env.is_some_and(|e| e.mirror_pending) {
            tile.kind = 1;
        }
        if matches!(tile.kind, 6 | 15) && env.is_some_and(|e| e.pressed(pos)) {
            tile.kind = if tile.kind == 6 { 5 } else { 1 };
            tile.modifier = 0;
        }
        tile
    };
    for (band, cells) in overlaps.0.iter().enumerate() {
        let ceiling = band == 3;
        let row = if ceiling { 2 } else { 2 - band };
        let id = if ceiling { current.up } else { number };
        let source = level.room(id);
        let left_id = source.map_or(0, |r| r.left);
        let left = level.room(left_id);
        let below = if row == 2 {
            source.and_then(|r| level.room(r.down))
        } else {
            source
        };
        let lower_left = if row != 2 {
            left
        } else if let Some(below) = below {
            level.room(below.left)
        } else {
            left.and_then(|r| level.room(r.down))
        };
        for (col, &overlap) in cells.iter().enumerate() {
            let index = row * 10 + col;
            let tile = at(id, index, FLOOR);
            let previous = if col > 0 {
                at(id, index - 1, FLOOR)
            } else if source.is_none() {
                FLOOR
            } else {
                at(left_id, row * 10 + 9, WALL)
            };
            let low = (row + 1) % 3 * 10;
            let diagonal = if col > 0 {
                below.map_or(EMPTY, |r| r.tiles[low + col - 1])
            } else {
                lower_left.map_or(WALL, |r| r.tiles[low + 9])
            };
            let right_wall =
                col < 9 && source.is_some_and(|r| r.tiles[row * 10 + col + 1].kind == 20);
            let cell = Cell {
                tile,
                previous,
                diagonal,
                right_wall,
                ceiling,
                x: col as i16 * 32,
                y: 188 - band as i16 * 63,
                bank: if palace { 2200 } else { 1200 },
                tick,
                seed: u32::from(id) + index as u32,
            };
            // The portcullis hangs to the right of its own tile. Its bars
            // pass in front of the Prince while he is under the gate.
            // Column -1 is the last tile of the room on the left. Its
            // gate can still cover the Prince as he crosses the seam.
            if !ceiling && previous.kind == 4 && player_tile == Some((row as i8, col as i16 - 1)) {
                let bottom = gate_bottom(previous.modifier);
                list.front.push(cell.shape(51, 0, bottom - 2));
                cell.bars(&mut list.front, bottom);
            }
            if let Some(overlap) = overlap {
                let second_left = if col > 1 {
                    at(id, index - 2, FLOOR)
                } else {
                    at(left_id, row * 10 + 9, WALL)
                };
                let order = (band * 10 + col) as i16;
                cell.overlap(&mut list, order, overlap, second_left, &colours[row], col);
            }
            cell.paint(&mut list, &colours[row][..], col, id == level.start.room);
            if !ceiling {
                match tile.kind {
                    22 => {
                        items.push(cell.draw(150, if tile.modifier == 1 { 11 } else { 10 }, 0, -3))
                    }
                    10 => items.extend(cell.bubbles()),
                    _ => {}
                }
            }
        }
    }
    // Collectible items appear over all the scenery behind the actors.
    list.back.extend(items);
    list
}

// The Mac uses half-resolution coordinates until it places each shape.
// Here y is the walking surface. The narrow floor strip is three units lower.
struct Cell {
    tile: Tile,
    previous: Tile,
    diagonal: Tile,
    right_wall: bool,
    ceiling: bool,
    x: i16,
    y: i16,
    bank: i16,
    tick: u32,
    seed: u32,
}

impl Cell {
    fn draw(&self, bank: i16, slot: usize, dx: i16, dy: i16) -> Draw {
        Draw {
            bank,
            slot,
            x: 2 * (self.x + dx),
            y: 2 * (self.y + dy),
            clip_top: 0,
            clip_right: 0,
        }
    }

    fn shape(&self, slot: usize, dx: i16, dy: i16) -> Draw {
        self.draw(self.bank, slot, dx, dy)
    }

    fn wall(&self, slot: usize, dx: i16, dy: i16) -> Draw {
        self.draw(self.bank + 160, slot, dx, dy)
    }

    fn palace(&self) -> bool {
        self.bank == 2200
    }

    fn clipped(&self, mut draw: Draw) -> Draw {
        if self.right_wall {
            draw.clip_right = (self.x + 32) * 2;
        }
        draw
    }

    fn overlap(
        &self,
        list: &mut Scenery,
        order: i16,
        overlap: Overlap,
        second_left: Tile,
        colours: &[[u8; 11]],
        col: usize,
    ) {
        let kind = self.tile.kind;
        // A ledge extends across its own tile and the joint to its right.
        // While climbing, the hand-shaped cutout replaces the usual surface.
        let mut edge = Scenery::default();
        if !self.ceiling {
            if self.previous.kind != 0 {
                if overlap != Overlap::Ledge || kind == 0 || col == 0 || second_left.kind != 0 {
                    return;
                }
                if self.previous.kind == 1 && kind != 20 {
                    edge.back.push(self.shape(42, 0, 2));
                }
            }
            if let Overlap::Climb(slot) = overlap
                && matches!(kind, 1 | 3..=8 | 11 | 16 | 18 | 19 | 25)
            {
                edge.back
                    .push(self.shape(usize::from(slot), 0, i16::from(kind == 5)));
            } else {
                self.surface(&mut edge);
                match kind {
                    2 => self.objects(&mut edge),
                    10 => edge.back.extend(self.bubbles()),
                    22 => edge.back.push(self.draw(
                        150,
                        if self.tile.modifier == 1 { 11 } else { 10 },
                        0,
                        -3,
                    )),
                    _ => {}
                }
            }
        }
        if kind != 11 {
            self.base(&mut edge, colours, col);
        }
        if self.ceiling {
            list.front.extend(edge.back.into_iter().take(1));
        } else {
            list.middle.extend(
                edge.back
                    .into_iter()
                    .map(|draw| ((order, Depth::Ledge), draw)),
            );
        }
    }

    fn paint(&self, list: &mut Scenery, colours: &[[u8; 11]], col: usize, entrance: bool) {
        let kind = self.tile.kind;
        if matches!(kind, 0 | 9 | 12 | 26) {
            self.below(list);
            if !matches!(
                self.previous.kind,
                0 | 7 | 9 | 11 | 12 | 16 | 23 | 24 | 26..=29
            ) {
                list.back.push(self.shape(42, 0, 2));
            }
            if self.diagonal.kind == 4 && kind != 26 {
                list.back.push(self.shape(68, 0, 3));
                list.back.push(self.shape(
                    60 + usize::from(self.diagonal.modifier.min(188) / 4 % 8),
                    0,
                    3,
                ));
            }
        }
        if kind != 20 {
            self.side(list);
        }
        if !self.ceiling {
            self.attachment(list, entrance, colours, col);
        }
        self.base(list, colours, col);
        if !self.ceiling {
            self.surface(list);
            self.objects(list);
        }
        self.foreground(list, colours, col);
    }

    // The part visible through a gap belongs to the tile below and to the left.
    fn below(&self, list: &mut Scenery) {
        let slot = match self.diagonal.kind {
            20 => {
                list.back.push(self.wall(2, 0, 3));
                return;
            }
            7 | 12 if self.palace() => match self.diagonal.modifier {
                1 => 81,
                2 => 83,
                _ => return,
            },
            3 => 94,
            4 => 48,
            9 => 90,
            16 => 38,
            17 => 40,
            23 => 11,
            24 => 13,
            _ => return,
        };
        list.back.push(self.shape(slot, 0, 3));
    }

    fn side(&self, list: &mut Scenery) {
        let kind = self.previous.kind;
        let m = self.previous.modifier;
        let (slot, dy) = match kind {
            0 => {
                match m {
                    1 | 2 => list.back.push(self.shape(123 + usize::from(m), 0, -20)),
                    3 => list.back.push(self.shape(126, 0, 0)),
                    _ => {}
                }
                return;
            }
            1 => {
                list.back.push(self.shape(42, 0, 2));
                match (self.palace(), m) {
                    (true, 1) | (false, 0 | 4..) => {}
                    (true, 2 | 3) => list.back.push(self.shape(45, 0, 2)),
                    (true, _) => list.back.push(self.shape(44, 0, 2)),
                    (false, 1) => list.back.push(self.shape(124, 0, -20)),
                    (false, _) => list.back.push(self.shape(45, 0, -20)),
                }
                return;
            }
            2 => (133, 2),
            3 => (93, 2),
            4 => (47, 2),
            5 => (35, 3),
            6 => (28, 2),
            7 | 12 => {
                if self.palace() && m <= 2 {
                    list.back.push(self.shape([78, 80, 82][m as usize], 0, 2));
                }
                return;
            }
            8 => (87, 2),
            9 => (89, 3),
            14 | 30 => (98, 2),
            15 => (29, 1),
            16 => (37, 0),
            17 => (39, 2),
            20 => {
                if self.palace() && m < 128 {
                    list.back.push(self.shape(84, 24, -27));
                }
                list.back.push(self.wall(1, 0, 2));
                return;
            }
            21 => (31, 2),
            23 => (10, 0),
            24 => (12, 2),
            11 | 26..=29 => (0, 0),
            _ => (42, 2),
        };
        if slot != 0 {
            list.back.push(self.shape(slot, 0, dy));
        }
        if self.palace() && matches!(kind, 2 | 5 | 6 | 10 | 11 | 14 | 15 | 18 | 22 | 25) {
            list.back.push(self.shape(145, 0, -27));
        }
        if matches!(kind, 19 | 30) {
            list.back.push(self.shape(146, 0, -25));
        }
    }

    fn attachment(&self, list: &mut Scenery, entrance: bool, colours: &[[u8; 11]], col: usize) {
        let m = self.previous.modifier;
        match self.previous.kind {
            2 => {
                if let Some(i) = spikes(m) {
                    list.back.push(self.shape(134 + i, 0, -7));
                }
            }
            4 => self.gate(list, m, colours, col),
            11 => list.back.push(self.shape(loose(m, 42, 71), 0, 2)),
            16 => {
                list.back.push(self.shape(99, 8, -13));
                if !entrance && m != 0 {
                    list.back.push(self.shape(144, 8, -13));
                }
                let mut door = self.shape(33, 8, -13 - i16::from(m));
                door.clip_top = 2 * (self.y - 13) - if self.palace() { 108 } else { 107 };
                list.back.push(door);
            }
            19 | 30 if m < 9 => {
                let frame = 1 + ((self.tick % 9 + u32::from(m)) % 9) as usize;
                let (dx, dy) = if self.palace() { (9, -42) } else { (8, -40) };
                list.back.push(self.draw(150, frame, dx, dy));
            }
            _ => {}
        }
    }

    fn gate(&self, list: &mut Scenery, m: u8, colours: &[[u8; 11]], col: usize) {
        let bottom = gate_bottom(m);
        let top = -59;
        list.back_fills.push(Fill {
            x: 2 * self.x,
            y: 2 * (self.y + top),
            width: 48,
            height: 2 * (bottom - top + 1),
            colour: 2,
        });
        if bottom + 12 < 0 {
            list.back.push(self.shape(50, 0, bottom));
        } else {
            list.back.push(self.shape(47, 0, 2));
            if matches!(self.tile.kind, 0 | 9 | 12 | 26) {
                self.below(list);
            }
            self.base(list, colours, col);
            self.surface(list);
            list.back.push(self.shape(51, 0, bottom - 2));
        }
        self.bars(&mut list.back, bottom);
    }

    fn bars(&self, shapes: &mut Vec<Draw>, bottom: i16) {
        let top = -59;
        let mut y = bottom - 12;
        while y - top >= 8 {
            shapes.push(self.shape(52, 0, y));
            y -= 8;
        }
        if y >= top {
            shapes.push(self.shape(59 - (y - top) as usize, 0, y));
        }
    }

    fn base(&self, list: &mut Scenery, colours: &[[u8; 11]], col: usize) {
        let m = self.tile.modifier;
        let slot = match self.tile.kind {
            0 | 9 | 27..=29 => return,
            5 => 36,
            6 => 96,
            11 => {
                let floor = self.shape(loose(m, 43, 73), 0, 3);
                list.back.push(floor);
                list.front.push(floor);
                return;
            }
            12 => 85,
            15 => 149,
            20 => {
                if self.palace() {
                    list.back_fills
                        .push(self.fill(0, 3, 32, 3, colours[3][col]));
                    list.back.push(self.wall(3, 0, 3));
                    let mut seed = self.seed;
                    list.back.push(self.wall(15 + random(&mut seed, 3), 0, 3));
                } else {
                    list.back.push(self.wall(wall_slot(m), 0, 3));
                }
                return;
            }
            26 => 2,
            _ => 43,
        };
        list.back.push(self.shape(slot, 0, 3));
    }

    fn surface(&self, list: &mut Scenery) {
        let m = self.tile.modifier;
        let (slot, dy) = match self.tile.kind {
            0 | 9 | 17 | 18 | 20 | 24 => return,
            2 => (127, 0),
            3 | 25 => (92, 0),
            4 | 7 => (46, 0),
            5 => (41, 1),
            8 => (86, 0),
            11 => (loose(m, 41, 69), 0),
            12 if self.previous.kind == 26 => (6, 3),
            12 => return,
            13 => (75, 0),
            14 | 30 => (97, 0),
            15 if self.previous.kind == 0 => (148, 0),
            15 => (147, 0),
            21 => (30, 0),
            26 => (1, 0),
            27..=29 => (usize::from(self.tile.kind) - 24, -10),
            _ => (41, 0),
        };
        list.back.push(self.shape(slot, 0, dy));
    }

    fn objects(&self, list: &mut Scenery) {
        let m = self.tile.modifier;
        match self.tile.kind {
            2 => {
                if let Some(i) = spikes(m) {
                    list.back.push(self.shape(128 + i, 0, -2));
                }
            }
            18 => {
                let i = chomper(m);
                list.back.push(self.shape(101 + i, 0, 0));
                if i >= 2 {
                    list.back
                        .push(self.shape(109 + i, 0, -[0, 0, 37, 47, 50][i]));
                }
                if m >= 128 {
                    list.back.push(self.shape(114 + i, 12, -6));
                }
            }
            _ => {}
        }
    }

    fn bubbles(&self) -> Option<Draw> {
        let m = self.tile.modifier;
        let offset = match m >> 5 {
            1 => 0,
            3 | 4 => 6,
            5 | 6 => 12,
            _ => return None,
        };
        let phase = usize::from(m & 15);
        (1..=6)
            .contains(&phase)
            .then(|| self.draw(150, 15 + offset + phase, 25, -14))
    }

    fn foreground(&self, list: &mut Scenery, colours: &[[u8; 11]], col: usize) {
        let m = self.tile.modifier;
        let draw = match self.tile.kind {
            2 => {
                if let Some(i) = spikes(m) {
                    self.clipped(self.shape(139 + i, 0, -2))
                } else {
                    return;
                }
            }
            3 | 25 => self.shape(95, 8, 0),
            4 | 7 | 12 => self.shape(49, 24, 0),
            8 => self.shape(88, 8, 0),
            9 => self.shape(91, 8, 3),
            10 => {
                let bottle = 12 + 2 * usize::from(self.palace()) + usize::from(m >> 5 == 2);
                list.front.push(self.draw(150, bottle, 22, -3));
                let Some(bubbles) = self.bubbles() else {
                    return;
                };
                self.clipped(bubbles)
            }
            13 => self.shape(77, 0, 0),
            14 => self.clipped(self.shape(100, 0, 0)),
            18 => {
                let i = chomper(m);
                list.front.push(self.shape(106 + i, 0, 0));
                if m < 128 {
                    return;
                }
                self.shape(119 + i, 12, -6)
            }
            20 if self.palace() => {
                self.palace_wall(list, colours, col);
                return;
            }
            20 => self.wall(wall_slot(m) + 1, 0, 0),
            26..=29 => self.shape(9, 0, -53),
            30 => self.shape(100, 0, 0),
            _ => return,
        };
        list.front.push(draw);
    }

    fn fill(&self, dx: i16, bottom: i16, width: i16, height: i16, colour: u8) -> Fill {
        Fill {
            x: 2 * (self.x + dx),
            y: 2 * (self.y + bottom + 1 - height),
            width: width * 2,
            height: height * 2,
            colour,
        }
    }

    fn palace_wall(&self, list: &mut Scenery, c: &[[u8; 11]], col: usize) {
        list.front_fills.extend([
            self.fill(0, -40, 32, 20, c[0][col]),
            self.fill(0, -19, 16, 21, c[1][col]),
            self.fill(16, -19, 16, 21, c[1][col + 1]),
            self.fill(0, 0, 8, 19, c[2][col]),
            self.fill(8, 0, 24, 19, c[2][col + 1]),
            self.fill(0, 3, 32, 3, c[3][col]),
        ]);
        let mut seed = self.seed;
        for (start, dx, dy) in [
            (15, 0, 3),
            (3, 24, -53),
            (6, 0, -34),
            (9, 0, -13),
            (12, 0, 0),
        ] {
            list.front
                .push(self.wall(start + random(&mut seed, 3), dx, dy));
        }
    }
}

fn gate_bottom(modifier: u8) -> i16 {
    -1 - i16::from(modifier.min(188) / 4)
}

fn loose(modifier: u8, flat: usize, shaking: usize) -> usize {
    match modifier & 127 {
        1 => shaking,
        3 | 4 | 8..=10 => shaking + 1,
        11.. if modifier >= 128 => shaking,
        _ => flat,
    }
}

fn spikes(modifier: u8) -> Option<usize> {
    match modifier {
        1..=5 => Some(usize::from(modifier - 1)),
        6 => Some(3),
        7 => Some(1),
        8 => Some(0),
        128.. => Some(4),
        _ => None,
    }
}

fn chomper(modifier: u8) -> usize {
    [3, 2, 0, 1, 4, 3, 3][usize::from((modifier & 127).min(6))]
}

fn wall_slot(modifier: u8) -> usize {
    [7, 9, 5, 3][usize::from(modifier & 3)]
}

// The Mac gives each wall a local seed so its pattern survives room changes.
fn random(seed: &mut u32, choices: u32) -> usize {
    let old = *seed;
    *seed = ((old ^ 0x569a).wrapping_add(old >> 16) & 65535) * 0x6a59;
    (((seed.wrapping_add(old) & 65535) * choices) >> 16) as usize
}

fn wall_colours(number: u8) -> [[[u8; 11]; 4]; 3] {
    let mut seed = u32::from(number);
    random(&mut seed, 2);
    let mut colours = [[[0; 11]; 4]; 3];
    for row in &mut colours {
        for (band, bricks) in row.iter_mut().enumerate() {
            let mut last = 0;
            for brick in bricks {
                loop {
                    let colour = 76 + 4 * (band as u8 % 2) + random(&mut seed, 4) as u8;
                    if colour != last {
                        *brick = colour;
                        last = colour;
                        break;
                    }
                }
            }
        }
    }
    colours
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> [u8; 2304] {
        let mut bytes = [0; 2304];
        bytes[2112] = 1;
        bytes[2136..2160].fill(30);
        bytes
    }

    #[test]
    fn the_mirror_appears_on_reentry_even_below_the_top_row() {
        let mut bytes = fixture();
        bytes[42] = 16;
        bytes[94] = 1;
        bytes[107] = 15;
        bytes[1440] = 0x80 | 0x40 | 12;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 4);
        let plate = Position { room: 4, tile: 17 };
        env.enter(&mut level, plate);
        let draw = |level: &Level, env: &Environment| {
            player_room(level, 4, true, env, None, Overlaps::default())
        };
        let floor = draw(&level, &env);
        env.press_plate(&mut level, plate);
        for _ in 0..43 {
            env.tick(&mut level, None, None, &mut vec![]);
        }
        assert_eq!(level.tile(Position { room: 4, tile: 4 }).unwrap().kind, 13);
        let waiting = draw(&level, &env);
        assert_eq!(waiting.back, floor.back);
        assert_eq!(waiting.front, floor.front);
        env.enter(&mut level, Position { room: 11, tile: 10 });
        env.enter(&mut level, plate);
        let revealed = draw(&level, &env);
        assert!(revealed.back.iter().any(|d| d.slot == 75));
        assert!(revealed.front.iter().any(|d| d.slot == 77));
    }

    #[test]
    fn a_slab_crossing_at_negative_one_does_not_flash_at_the_bottom() {
        let mut bytes = fixture();
        bytes[1955] = 2;
        bytes[13] = 11;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 2);
        let pos = Position { room: 1, tile: 13 };
        env.contact(&mut level, pos, &mut vec![]);
        for _ in 0..16 {
            env.tick(&mut level, None, None, &mut vec![]);
        }
        let slab = env.falling_slabs()[0];
        assert_eq!((slab.position.room, slab.y), (2, -1));
        let scene = player_room(&level, 1, false, &env, None, Overlaps::default());
        assert!(scene.middle.is_empty());
    }

    #[test]
    fn a_falling_slab_passes_behind_the_ceiling_and_the_next_ledge() {
        let mut bytes = fixture();
        bytes[4] = 1;
        let mut level = Level::parse(&bytes).unwrap();
        let env = Environment::new(&mut level, 2);
        let mut overlaps = Overlaps::default();
        assert_eq!(overlaps.slab(3, 17), 23);
        let scene = player_room(&level, 1, false, &env, None, overlaps);
        let ledge: Vec<_> = scene
            .middle
            .iter()
            .map(|((cell, depth), d)| {
                assert_eq!(*depth, Depth::Ledge);
                (*cell, d.slot, d.x, d.y)
            })
            .collect();
        assert_eq!(ledge, [(24, 41, 256, 124), (24, 43, 256, 130)]);
        assert!(
            scene
                .front
                .iter()
                .any(|d| (d.slot, d.x, d.y) == (43, 256, 4))
        );
    }

    #[test]
    fn pillar_splits_around_the_player_and_reaches_the_row_above() {
        let mut bytes = fixture();
        bytes[13] = 3;
        let level = Level::parse(&bytes).unwrap();
        let scene = room(&level, 1, false, 0);
        let back: Vec<_> = scene
            .back
            .iter()
            .filter(|d| d.bank == 1200 && (92..=94).contains(&d.slot))
            .map(|d| (d.slot, d.x, d.y))
            .collect();
        assert_eq!(back, [(92, 192, 250), (93, 256, 254), (94, 256, 130)]);
        assert!(
            scene
                .front
                .iter()
                .any(|d| (d.slot, d.x, d.y) == (95, 208, 250))
        );
    }

    #[test]
    fn the_neighbouring_gate_can_cover_the_left_edge() {
        let mut bytes = fixture();
        bytes[1952] = 2;
        bytes[30 + 19] = 4;
        let mut level = Level::parse(&bytes).unwrap();
        let env = Environment::new(&mut level, 2);
        let bars = |col| {
            player_room(&level, 1, false, &env, Some((1, col)), Overlaps::default())
                .front
                .iter()
                .any(|d| (d.slot, d.x, d.y) == (51, 0, 244))
        };
        assert!(bars(-1));
        assert!(!bars(0));
    }

    #[test]
    fn gate_bars_cover_the_player_only_at_the_gate() {
        let mut bytes = fixture();
        bytes[11] = 4;
        let mut level = Level::parse(&bytes).unwrap();
        let env = Environment::new(&mut level, 2);
        let gate = player_room(&level, 1, false, &env, Some((1, 1)), Overlaps::default());
        let clear = player_room(&level, 1, false, &env, Some((1, 2)), Overlaps::default());
        assert_eq!(gate.back, clear.back);
        assert!(
            gate.front
                .iter()
                .any(|d| (d.slot, d.x, d.y) == (51, 128, 244))
        );
        assert!(!clear.front.iter().any(|d| d.slot == 51));
        assert_eq!(
            gate.back_fills,
            [Fill {
                x: 128,
                y: 132,
                width: 48,
                height: 118,
                colour: 2
            }]
        );
    }

    #[test]
    fn palace_bricks_keep_the_same_pattern_after_animation_steps() {
        let mut bytes = fixture();
        bytes[20] = 20;
        let level = Level::parse(&bytes).unwrap();
        let scene = room(&level, 1, true, 0);
        let colours: Vec<_> = scene.front_fills.iter().map(|f| f.colour).collect();
        assert_eq!(colours, [78, 83, 82, 76, 78, 82]);
        assert_eq!(scene.front, room(&level, 1, true, 50).front);
        assert_eq!(scene.front_fills, room(&level, 1, true, 50).front_fills);
    }

    #[test]
    fn left_link_supplies_the_torch_and_top_link_supplies_the_ceiling() {
        let mut bytes = fixture();
        bytes[1952] = 2;
        bytes[1954] = 3;
        bytes[39] = 19;
        bytes[81] = 11;
        bytes[720 + 81] = 1;
        let level = Level::parse(&bytes).unwrap();
        let scene = room(&level, 1, false, 4);
        assert!(
            scene
                .back
                .iter()
                .any(|d| (d.bank, d.slot, d.x, d.y) == (150, 5, 16, 44))
        );
        assert!(
            scene
                .front
                .iter()
                .any(|d| (d.bank, d.slot, d.x, d.y) == (1200, 73, 64, 4))
        );
    }
}
