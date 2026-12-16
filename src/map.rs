//! The development map: every room of a level laid out by its links, and
//! a safe place to drop the Prince into any of them. A host tool for
//! testing the port, not part of the Macintosh game.

use crate::{
    data::GameData,
    game::Game,
    level::{Level, ROOMS},
    screen::{Screen, WIDTH},
    timing::Clock,
};
use std::collections::VecDeque;

/// Levels offered on the map. Level 15 is the manual challenge.
pub const LEVELS: std::ops::RangeInclusive<u8> = 1..=14;
/// A room picture is 640 by 384. The top six lines repeat the floor of
/// the room above, so rooms stacked in a column overlap by that much.
pub const ROOM_WIDTH: usize = WIDTH;
pub const ROOM_HEIGHT: usize = 384;
pub const ROOM_PITCH: usize = 378;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub room: u8,
    pub column: u8,
    pub row: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub columns: u8,
    pub rows: u8,
    /// Rooms reachable from the start, in the order they were found.
    pub cells: Vec<Cell>,
    /// Where the Prince first appears.
    pub start: u8,
    /// Rooms with an exit door.
    pub exits: Vec<u8>,
}

impl Layout {
    /// Follow the links from the starting room. Each room takes the grid
    /// cell its first neighbour gives it.
    pub fn of(level: &Level) -> Self {
        let first = level.start.room;
        let mut found: Vec<(u8, i16, i16)> = vec![(first, 0, 0)];
        let mut queue = VecDeque::from([0]);
        while let Some(i) = queue.pop_front() {
            let (id, x, y) = found[i];
            let Some(room) = level.room(id) else { continue };
            for (link, dx, dy) in [
                (room.left, -1, 0),
                (room.right, 1, 0),
                (room.up, 0, -1),
                (room.down, 0, 1),
            ] {
                let (x, y) = (x + dx, y + dy);
                if link == 0
                    || found.iter().any(|&(r, ..)| r == link)
                    || found.iter().any(|&(_, fx, fy)| (fx, fy) == (x, y))
                {
                    continue;
                }
                found.push((link, x, y));
                queue.push_back(found.len() - 1);
            }
        }
        let left = found.iter().map(|f| f.1).min().unwrap_or(0);
        let top = found.iter().map(|f| f.2).min().unwrap_or(0);
        let columns = found.iter().map(|f| f.1 - left + 1).max().unwrap_or(1) as u8;
        let rows = found.iter().map(|f| f.2 - top + 1).max().unwrap_or(1) as u8;
        let cells: Vec<Cell> = found
            .iter()
            .map(|&(room, x, y)| Cell {
                room,
                column: (x - left) as u8,
                row: (y - top) as u8,
            })
            .collect();
        let start = level.start.room;
        let exits = cells
            .iter()
            .map(|c| c.room)
            .filter(|&room| room != start)
            .filter(|&room| {
                level
                    .room(room)
                    .is_some_and(|r| r.tiles.iter().any(|t| t.kind == 16))
            })
            .collect();
        Self {
            columns,
            rows,
            cells,
            start,
            exits,
        }
    }

    pub fn cell(&self, room: u8) -> Option<Cell> {
        self.cells.iter().copied().find(|c| c.room == room)
    }

    pub fn at(&self, column: u8, row: u8) -> Option<u8> {
        self.cells
            .iter()
            .find(|c| (c.column, c.row) == (column, row))
            .map(|c| c.room)
    }

    /// The nearest allowed room in a direction on the grid, preferring
    /// rooms in line with the current one.
    pub fn neighbour(
        &self,
        room: u8,
        dx: i16,
        dy: i16,
        allowed: impl Fn(u8) -> bool,
    ) -> Option<u8> {
        let from = self.cell(room)?;
        let (fx, fy) = (i16::from(from.column), i16::from(from.row));
        self.cells
            .iter()
            .filter(|c| allowed(c.room))
            .filter_map(|c| {
                let (x, y) = (i16::from(c.column) - fx, i16::from(c.row) - fy);
                let ahead = x * dx + y * dy;
                let aside = (x * dy).abs() + (y * dx).abs();
                (ahead > 0).then_some((ahead + 2 * aside, aside, c.room))
            })
            .min()
            .map(|(.., room)| room)
    }
}

/// Plain floor that does nothing when the Prince stands on it.
fn safe(kind: u8) -> bool {
    matches!(kind, 1 | 3 | 5 | 14 | 19 | 30)
}

/// Floor tiles in the room, best first: plain floor away from traps, the
/// room's edges and the guard. Spikes, chompers and loose floors are left
/// out.
pub fn entries(level: &Level, room: u8) -> Vec<u8> {
    let Some(room) = level.room(room) else {
        return Vec::new();
    };
    let tiles = &room.tiles;
    let hazard = |i: usize| matches!(tiles[i].kind, 2 | 11 | 18);
    let mut ranked: Vec<(i16, u8)> = (0..30u8)
        .filter(|&t| {
            let kind = tiles[usize::from(t)].kind;
            crate::control::floor(kind) && !matches!(kind, 2 | 11 | 18)
        })
        .map(|t| {
            let i = usize::from(t);
            let col = i16::from(t % 10);
            let mut score = (2 * col - 9).abs();
            if !safe(tiles[i].kind) {
                score += 40;
            }
            if matches!(col, 0 | 9) {
                score += 20;
            }
            if (col > 0 && hazard(i - 1)) || (col < 9 && hazard(i + 1)) {
                score += 20;
            }
            if let Some(guard) = room.guard.filter(|g| g.tile / 10 == t / 10) {
                score += 40 - 4 * (col - i16::from(guard.tile % 10)).abs();
            }
            (score, t)
        })
        .collect();
    ranked.sort();
    ranked.into_iter().map(|(_, t)| t).collect()
}

/// Pictures of every room in a level as the Prince would find it on
/// arrival, with its guard at the starting post.
pub struct Pictures {
    pub number: u8,
    pub layout: Layout,
    /// RGB, `columns * 640` wide and `rows * 378 + 6` high.
    pub pixels: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl Pictures {
    pub fn render(data: &GameData, number: u8) -> Result<Self, String> {
        let base = Game::start(data, number, 3, Clock::default())?;
        let mut layout = Layout::of(&base.level);
        // Three levels end on entering a room rather than at a door.
        if let Some(room) = match number {
            6 => Some(3),
            12 => Some(23),
            14 => Some(5),
            _ => None,
        } && !layout.exits.contains(&room)
        {
            layout.exits.push(room);
        }
        let width = usize::from(layout.columns) * ROOM_WIDTH;
        let height = usize::from(layout.rows) * ROOM_PITCH + ROOM_HEIGHT - ROOM_PITCH;
        let mut pixels = vec![0; width * height * 3];
        let mut screen = Screen::new(data.palette);
        let mut rgb = vec![0; WIDTH * crate::screen::HEIGHT * 3];
        let mut cells = layout.cells.clone();
        // Lower rooms cover the floor strip they share with the room above.
        cells.sort_by_key(|c| c.row);
        for cell in cells {
            let mut game = base.clone();
            game.overview(data, cell.room)?;
            screen.render_overview(data, &game);
            screen.rgb(&mut rgb);
            let x0 = usize::from(cell.column) * ROOM_WIDTH;
            let y0 = usize::from(cell.row) * ROOM_PITCH;
            for y in 0..ROOM_HEIGHT {
                let from = y * ROOM_WIDTH * 3;
                let to = ((y0 + y) * width + x0) * 3;
                pixels[to..to + ROOM_WIDTH * 3].copy_from_slice(&rgb[from..from + ROOM_WIDTH * 3]);
            }
        }
        Ok(Self {
            number,
            layout,
            pixels,
            width,
            height,
        })
    }
}

/// An RGB picture at another size: averaged when smaller; when larger,
/// first enlarged by whole pixels as the game window does, then brought
/// down to the size by averaging, so no pixel is wider than the next.
pub fn scale(source: &[u8], width: usize, height: usize, to_w: usize, to_h: usize) -> Vec<u8> {
    if to_w <= width && to_h <= height {
        return shrink(source, width, height, to_w, to_h);
    }
    let factor = to_w.div_ceil(width).max(to_h.div_ceil(height));
    let (w, h) = (width * factor, height * factor);
    let mut enlarged = vec![0; w * h * 3];
    for (y, line) in enlarged.chunks_exact_mut(w * 3).enumerate() {
        let row = &source[(y / factor) * width * 3..][..width * 3];
        for (x, px) in line.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            px.copy_from_slice(&row[(x / factor) * 3..][..3]);
        }
    }
    shrink(&enlarged, w, h, to_w, to_h)
}

/// Average blocks of pixels to make a smaller RGB picture.
pub fn shrink(source: &[u8], width: usize, height: usize, to_w: usize, to_h: usize) -> Vec<u8> {
    let mut out = vec![0; to_w * to_h * 3];
    if to_w == 0 || to_h == 0 {
        return out;
    }
    let span = |i: usize, from: usize, to: usize| {
        let a = i * from / to;
        let b = ((i + 1) * from).div_ceil(to).min(from);
        a..b.max(a + 1)
    };
    let columns: Vec<_> = (0..to_w).map(|x| span(x, width, to_w)).collect();
    for y in 0..to_h {
        let rows = span(y, height, to_h);
        for (x, cols) in columns.iter().enumerate() {
            let mut sum = [0u32; 3];
            for sy in rows.clone() {
                let line = &source[(sy * width + cols.start) * 3..(sy * width + cols.end) * 3];
                for px in line.as_chunks::<3>().0 {
                    for (s, v) in sum.iter_mut().zip(px) {
                        *s += u32::from(*v);
                    }
                }
            }
            let n = (rows.len() * cols.len()) as u32;
            let at = (y * to_w + x) * 3;
            for (o, s) in out[at..at + 3].iter_mut().zip(sum) {
                *o = ((s + n / 2) / n) as u8;
            }
        }
    }
    out
}

/// Whether the map offers a room: one on the level's grid with floor to
/// stand on, or the start.
pub fn reachable(data: &GameData, number: u8, room: u8) -> bool {
    let Some(level) = data.levels.get(usize::from(number)) else {
        return false;
    };
    LEVELS.contains(&number)
        && (1..=ROOMS as u8).contains(&room)
        && Layout::of(level).cell(room).is_some()
        && (room == level.start.room || !entries(level, room).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Level;

    // A level with rooms 1-2-3 in a row and room 4 below room 2.
    fn level() -> Level {
        let mut data = [0; 2304];
        data[2112..2115].copy_from_slice(&[1, 15, 0]);
        data[2136..2160].fill(30);
        let links = 1952;
        data[links..links + 4].copy_from_slice(&[0, 2, 0, 0]);
        data[links + 4..links + 8].copy_from_slice(&[1, 3, 0, 4]);
        data[links + 8..links + 12].copy_from_slice(&[2, 0, 0, 0]);
        data[links + 12..links + 16].copy_from_slice(&[0, 0, 2, 0]);
        // Floor across every room, spikes in room 4.
        for room in 0..4 {
            for tile in 0..30 {
                data[room * 30 + tile] = 1;
            }
        }
        data[3 * 30 + 15] = 2;
        Level::parse(&data).unwrap()
    }

    #[test]
    fn rooms_take_the_cells_their_links_give() {
        let layout = Layout::of(&level());
        assert_eq!((layout.columns, layout.rows), (3, 2));
        assert_eq!(layout.at(0, 0), Some(1));
        assert_eq!(layout.at(2, 0), Some(3));
        assert_eq!(layout.at(1, 1), Some(4));
        assert_eq!(layout.at(0, 1), None);
        assert_eq!(layout.start, 1);
        assert!(layout.cell(5).is_none());
    }

    #[test]
    fn arrows_move_to_the_nearest_room_in_line() {
        let layout = Layout::of(&level());
        let any = |_| true;
        assert_eq!(layout.neighbour(1, 1, 0, any), Some(2));
        assert_eq!(layout.neighbour(1, 0, 1, any), Some(4));
        assert_eq!(layout.neighbour(3, 0, 1, any), Some(4));
        assert_eq!(layout.neighbour(4, 0, -1, any), Some(2));
        assert_eq!(layout.neighbour(1, -1, 0, any), None);
        assert_eq!(layout.neighbour(1, 1, 0, |r| r != 2), Some(3));
    }

    #[test]
    fn entries_avoid_traps_edges_and_the_guard() {
        let mut level = level();
        let first = entries(&level, 4)[0];
        assert!(!matches!(first % 10, 0 | 9));
        assert!(!(14..=16).contains(&first));
        assert!(!entries(&level, 4).contains(&15));
        for tile in 0..30 {
            level
                .tile_mut(crate::level::Position { room: 3, tile })
                .unwrap()
                .kind = 0;
        }
        assert!(entries(&level, 3).is_empty());
    }

    #[test]
    fn shrinking_averages_whole_blocks() {
        let source = [0, 0, 0, 255, 255, 255, 100, 100, 100, 100, 100, 100];
        assert_eq!(shrink(&source, 2, 2, 1, 1), vec![114, 114, 114]);
        assert_eq!(shrink(&source, 2, 2, 2, 2), source.to_vec());
    }

    #[test]
    fn enlarging_keeps_whole_pixels() {
        let source = [10, 10, 10, 200, 200, 200];
        // Three times across: every source pixel becomes three equal ones.
        let wide = scale(&source, 2, 1, 6, 3);
        let row: Vec<u8> = wide[..18].to_vec();
        assert_eq!(
            row,
            [
                10, 10, 10, 10, 10, 10, 10, 10, 10, 200, 200, 200, 200, 200, 200, 200, 200, 200
            ]
        );
        assert_eq!(&wide[18..36], &row[..]);
        // A size between whole factors averages only at the one seam.
        let odd = scale(&source, 2, 1, 5, 1);
        assert_eq!(odd.len(), 15);
        assert_eq!((odd[0], odd[3], odd[9], odd[12]), (10, 10, 200, 200));
        assert_eq!(scale(&source, 2, 1, 1, 1), vec![105, 105, 105]);
    }
}
