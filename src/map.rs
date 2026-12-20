//! The development map: every room of a level laid out by its links, and
//! a safe place to drop the Prince into any of them. A host tool for
//! testing the port, not part of the Macintosh game.

use crate::{
    data::GameData,
    game::Game,
    level::{Level, Position, ROOMS, Tile},
    screen::{Screen, WIDTH},
    timing::Clock,
};
use std::collections::VecDeque;

/// The map's pages, one for each level. Level 13 carries straight on from
/// level 12, so it shares level 12's page. Level 15 is the copy
/// protection.
pub const PAGES: [u8; 13] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14];
/// Level 12 ends in its room 23, which is room 23 of level 13.
const JOIN: (u8, u8) = (12, 23);
/// Rooms left off the map: rooms of open air, rooms that only hold a
/// switch, and the rooms that end level 6 and the game on entering.
const HIDDEN: [Spot; 10] = [
    Spot::new(5, 23),
    Spot::new(6, 3),
    Spot::new(6, 5),
    Spot::new(10, 3),
    Spot::new(10, 9),
    Spot::new(11, 12),
    Spot::new(11, 17),
    Spot::new(12, 17),
    Spot::new(13, 24),
    Spot::new(14, 5),
];
/// Levels that end on entering a room rather than at a door, marked on
/// the room before it: level 6 ends on the fall from room 1.
const STORY_ENDS: [Spot; 3] = [Spot::new(6, 1), Spot::new(12, 23), Spot::new(14, 5)];
/// The Prince falls into level 7's first room: the map leaves out the
/// wall the game draws above it.
const OPEN_ABOVE: [Spot; 1] = [Spot::new(7, 17)];
/// Rooms of open air in level 12 whose top row is wall, drawn without it
/// so the sky above level 12 reads as one, as in room 16.
const NO_CEILING: [Spot; 3] = [Spot::new(12, 5), Spot::new(12, 10), Spot::new(12, 22)];

/// The number a page goes by. The last level follows level 12 on the
/// map, so it is shown as level 13.
pub fn page_name(page: u8) -> u8 {
    if page == 14 { 13 } else { page }
}
/// A room picture is 640 by 384. The top six lines repeat the floor of
/// the room above, so rooms stacked in a column overlap by that much.
pub const ROOM_WIDTH: usize = WIDTH;
pub const ROOM_HEIGHT: usize = 384;
pub const ROOM_PITCH: usize = 378;

/// The page that shows a level's rooms.
pub fn page_of(level: u8) -> Option<u8> {
    match level {
        13 => Some(12),
        _ => PAGES.contains(&level).then_some(level),
    }
}

/// The page before or after another one.
pub fn page_step(page: u8, step: isize) -> Option<u8> {
    let at = PAGES.iter().position(|&p| p == page)?;
    PAGES.get(at.checked_add_signed(step)?).copied()
}

/// A room of a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub level: u8,
    pub room: u8,
}

impl Spot {
    pub const fn new(level: u8, room: u8) -> Self {
        Self { level, room }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub spot: Spot,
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
    pub start: Spot,
    /// Rooms with an exit door.
    pub exits: Vec<Spot>,
}

impl Layout {
    /// Follow the links from the starting room. Each room takes the grid
    /// cell its first neighbour gives it.
    pub fn of(level: &Level, number: u8) -> Self {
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
        let start = Spot::new(number, first);
        let exits = found
            .iter()
            .map(|&(room, ..)| room)
            .filter(|&room| room != first)
            .filter(|&room| {
                level
                    .room(room)
                    .is_some_and(|r| r.tiles.iter().any(|t| t.kind == 16))
            })
            .map(|room| Spot::new(number, room))
            .collect();
        let found = found
            .into_iter()
            .map(|(room, x, y)| (Spot::new(number, room), x, y))
            .collect();
        Self::fit(found, start, exits)
    }

    /// The rooms on a page of the map: level 13 is laid over level 12
    /// from the room where one becomes the other, and where both have a
    /// room, level 12's stays.
    pub fn page(data: &GameData, page: u8) -> Option<Self> {
        let level = |number: u8| data.levels.get(usize::from(number));
        let mut layout = Self::of(level(page)?, page);
        if page == JOIN.0 {
            let next = Self::of(level(page + 1)?, page + 1);
            layout = layout.join(&next, JOIN.1);
        }
        for end in STORY_ENDS {
            if layout.cell(end).is_some() && !layout.exits.contains(&end) {
                layout.exits.push(end);
            }
        }
        let found = layout
            .cells
            .iter()
            .filter(|c| !HIDDEN.contains(&c.spot))
            .map(|c| (c.spot, i16::from(c.column), i16::from(c.row)))
            .collect();
        Some(Self::fit(found, layout.start, layout.exits))
    }

    /// This level's `room` becomes the same room of the next level, laid
    /// out from there.
    fn join(&self, next: &Self, room: u8) -> Self {
        let level = self.start.level;
        let (Some(here), Some(there)) = (
            self.cell(Spot::new(level, room)),
            next.cell(Spot::new(next.start.level, room)),
        ) else {
            return self.clone();
        };
        let mut found: Vec<(Spot, i16, i16)> = self
            .cells
            .iter()
            .filter(|c| c.spot != here.spot)
            .map(|c| (c.spot, i16::from(c.column), i16::from(c.row)))
            .collect();
        let dx = i16::from(here.column) - i16::from(there.column);
        let dy = i16::from(here.row) - i16::from(there.row);
        for c in &next.cells {
            let (x, y) = (i16::from(c.column) + dx, i16::from(c.row) + dy);
            if !found.iter().any(|&(_, fx, fy)| (fx, fy) == (x, y)) {
                found.push((c.spot, x, y));
            }
        }
        let exits = self.exits.iter().chain(&next.exits).copied().collect();
        Self::fit(found, self.start, exits)
    }

    /// Rooms on a grid that starts at the top left one.
    fn fit(found: Vec<(Spot, i16, i16)>, start: Spot, exits: Vec<Spot>) -> Self {
        let left = found.iter().map(|f| f.1).min().unwrap_or(0);
        let top = found.iter().map(|f| f.2).min().unwrap_or(0);
        let columns = found.iter().map(|f| f.1 - left + 1).max().unwrap_or(1) as u8;
        let rows = found.iter().map(|f| f.2 - top + 1).max().unwrap_or(1) as u8;
        let cells: Vec<Cell> = found
            .iter()
            .map(|&(spot, x, y)| Cell {
                spot,
                column: (x - left) as u8,
                row: (y - top) as u8,
            })
            .collect();
        let exits = exits
            .into_iter()
            .filter(|&e| cells.iter().any(|c| c.spot == e))
            .collect();
        Self {
            columns,
            rows,
            cells,
            start,
            exits,
        }
    }

    pub fn cell(&self, spot: Spot) -> Option<Cell> {
        self.cells.iter().copied().find(|c| c.spot == spot)
    }

    pub fn at(&self, column: u8, row: u8) -> Option<Spot> {
        self.cells
            .iter()
            .find(|c| (c.column, c.row) == (column, row))
            .map(|c| c.spot)
    }

    /// The nearest allowed room in a direction on the grid, preferring
    /// rooms in line with the current one.
    pub fn neighbour(
        &self,
        spot: Spot,
        dx: i16,
        dy: i16,
        allowed: impl Fn(Spot) -> bool,
    ) -> Option<Spot> {
        let from = self.cell(spot)?;
        let (fx, fy) = (i16::from(from.column), i16::from(from.row));
        self.cells
            .iter()
            .filter(|c| allowed(c.spot))
            .filter_map(|c| {
                let (x, y) = (i16::from(c.column) - fx, i16::from(c.row) - fy);
                let ahead = x * dx + y * dy;
                let aside = (x * dy).abs() + (y * dx).abs();
                (ahead > 0).then_some((ahead + 2 * aside, aside, c.column, c.row, c.spot))
            })
            .min_by_key(|&(a, b, c, r, _)| (a, b, c, r))
            .map(|(.., spot)| spot)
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

/// Pictures of every room on a page of the map as the Prince would find
/// it on arrival, with its guard at the starting post.
pub struct Pictures {
    pub page: u8,
    pub layout: Layout,
    /// RGB, `columns * 640` wide and `rows * 378 + 6` high.
    pub pixels: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl Pictures {
    pub fn render(data: &GameData, page: u8) -> Result<Self, String> {
        Self::render_on(data, page, [0; 3])
    }

    /// The backdrop occupies only the empty cells between rooms.
    pub fn render_on(data: &GameData, page: u8, ground: [u8; 3]) -> Result<Self, String> {
        let layout = Layout::page(data, page).ok_or(format!("There is no level {page}"))?;
        let mut bases: Vec<Game> = Vec::new();
        for cell in &layout.cells {
            if !bases.iter().any(|g| g.number == cell.spot.level) {
                bases.push(Game::start(data, cell.spot.level, 3, Clock::default())?);
            }
        }
        let width = usize::from(layout.columns) * ROOM_WIDTH;
        let height = usize::from(layout.rows) * ROOM_PITCH + ROOM_HEIGHT - ROOM_PITCH;
        let mut pixels = ground.repeat(width * height);
        let mut screen = Screen::new(data.palette);
        let mut rgb = vec![0; WIDTH * crate::screen::HEIGHT * 3];
        let mut cells = layout.cells.clone();
        // Lower rooms cover the floor strip they share with the room above.
        cells.sort_by_key(|c| c.row);
        for cell in cells {
            let Some(base) = bases.iter().find(|g| g.number == cell.spot.level) else {
                continue;
            };
            let mut game = base.clone();
            // Each room shows the edge of the one to its left.
            for spot in NO_CEILING.iter().filter(|s| s.level == cell.spot.level) {
                clear_ceiling(&mut game.level, spot.room);
            }
            game.overview(data, cell.spot.room)?;
            screen.render_overview(data, &game);
            screen.rgb(&mut rgb);
            if OPEN_ABOVE.contains(&cell.spot) {
                rgb[..(ROOM_HEIGHT - ROOM_PITCH) * ROOM_WIDTH * 3].fill(0);
            }
            let x0 = usize::from(cell.column) * ROOM_WIDTH;
            let y0 = usize::from(cell.row) * ROOM_PITCH;
            for y in 0..ROOM_HEIGHT {
                let from = y * ROOM_WIDTH * 3;
                let to = ((y0 + y) * width + x0) * 3;
                pixels[to..to + ROOM_WIDTH * 3].copy_from_slice(&rgb[from..from + ROOM_WIDTH * 3]);
            }
        }
        Ok(Self {
            page,
            layout,
            pixels,
            width,
            height,
        })
    }
}

/// Empty the top row of a room, but for walls that carry on below.
fn clear_ceiling(level: &mut Level, room: u8) {
    for tile in 0..10 {
        let below = level
            .tile(Position {
                room,
                tile: tile + 10,
            })
            .is_some_and(|t| t.kind == 20);
        if let Some(t) = level.tile_mut(Position { room, tile })
            && !below
        {
            *t = Tile {
                kind: 0,
                flags: 0,
                modifier: 0,
            };
        }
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

/// Whether the map offers a room: one on its page with floor to stand
/// on, or the level's start.
pub fn reachable(data: &GameData, number: u8, room: u8) -> bool {
    let (Some(level), Some(page)) = (data.levels.get(usize::from(number)), page_of(number)) else {
        return false;
    };
    (1..=ROOMS as u8).contains(&room)
        && Layout::page(data, page).is_some_and(|l| l.cell(Spot::new(number, room)).is_some())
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
        let layout = Layout::of(&level(), 1);
        let spot = |room| Some(Spot::new(1, room));
        assert_eq!((layout.columns, layout.rows), (3, 2));
        assert_eq!(layout.at(0, 0), spot(1));
        assert_eq!(layout.at(2, 0), spot(3));
        assert_eq!(layout.at(1, 1), spot(4));
        assert_eq!(layout.at(0, 1), None);
        assert_eq!(layout.start, Spot::new(1, 1));
        assert!(layout.cell(Spot::new(1, 5)).is_none());
    }

    #[test]
    fn arrows_move_to_the_nearest_room_in_line() {
        let layout = Layout::of(&level(), 1);
        let any = |_| true;
        let go = |from, dx, dy, allowed: &dyn Fn(Spot) -> bool| {
            layout
                .neighbour(Spot::new(1, from), dx, dy, allowed)
                .map(|s| s.room)
        };
        assert_eq!(go(1, 1, 0, &any), Some(2));
        assert_eq!(go(1, 0, 1, &any), Some(4));
        assert_eq!(go(3, 0, 1, &any), Some(4));
        assert_eq!(go(4, 0, -1, &any), Some(2));
        assert_eq!(go(1, -1, 0, &any), None);
        assert_eq!(go(1, 1, 0, &|s: Spot| s.room != 2), Some(3));
    }

    /// A level of plain floor with the given links (left, right, up,
    /// down) and an exit door in `door`.
    fn linked(start: u8, links: &[(u8, [u8; 4])], door: Option<u8>) -> Level {
        let mut data = [0; 2304];
        data[..720].fill(1);
        if let Some(room) = door {
            data[usize::from(room - 1) * 30 + 15] = 16;
        }
        for &(room, link) in links {
            let at = 1952 + usize::from(room - 1) * 4;
            data[at..at + 4].copy_from_slice(&link);
        }
        data[2112..2115].copy_from_slice(&[start, 15, 0]);
        data[2136..2160].fill(30);
        Level::parse(&data).unwrap()
    }

    fn campaign() -> GameData {
        let mut data = crate::data::fixture(&[]);
        let mut levels = vec![data.levels[0].clone(); 15];
        // Level 12 runs left from room 1 into room 23, where level 13
        // begins. Level 13's room 13 stands where level 12's room 1 is.
        levels[12] = linked(
            1,
            &[(1, [23, 2, 0, 0]), (2, [1, 0, 0, 0]), (23, [0, 1, 0, 0])],
            None,
        );
        levels[13] = linked(
            23,
            &[
                (23, [4, 13, 17, 0]),
                (13, [23, 0, 0, 0]),
                (17, [0, 0, 0, 23]),
                (4, [24, 23, 0, 0]),
                (24, [0, 4, 0, 0]),
            ],
            Some(4),
        );
        levels[14] = linked(1, &[(1, [5, 0, 0, 0]), (5, [0, 1, 0, 0])], None);
        data.levels = levels;
        data
    }

    #[test]
    fn map_backdrop_changes_only_the_spaces_between_rooms() {
        let mut data = crate::data::fixture(&[15]);
        data.levels[1] = level();
        let plain = Pictures::render(&data, 1).unwrap();
        let ground = [3, 24, 32];
        let tinted = Pictures::render_on(&data, 1, ground).unwrap();
        // Room 4 is alone below the middle of the three upper rooms.
        let bottom = ROOM_HEIGHT * plain.width * 3;
        assert!(plain.pixels[..bottom] == tinted.pixels[..bottom]);
        assert_eq!(&plain.pixels[bottom..bottom + 3], &[0; 3]);
        assert_eq!(&tinted.pixels[bottom..bottom + 3], &ground);
        for y in ROOM_HEIGHT..plain.height {
            let from = (y * plain.width + ROOM_WIDTH) * 3;
            let to = from + ROOM_WIDTH * 3;
            assert!(plain.pixels[from..to] == tinted.pixels[from..to]);
        }
    }

    #[test]
    fn level_thirteen_carries_on_across_level_twelves_page() {
        let data = campaign();
        let layout = Layout::page(&data, 12).unwrap();
        assert_eq!((layout.columns, layout.rows), (4, 2));
        let row: Vec<_> = (0..4).map(|c| layout.at(c, 1)).collect();
        assert_eq!(
            row,
            [
                Some(Spot::new(13, 4)),
                Some(Spot::new(13, 23)),
                Some(Spot::new(12, 1)),
                Some(Spot::new(12, 2))
            ]
        );
        assert_eq!(layout.at(1, 0), Some(Spot::new(13, 17)));
        assert_eq!(layout.start, Spot::new(12, 1));
        assert_eq!(layout.exits, [Spot::new(13, 4)]);
        // Level 12's last room, level 13's copy of level 12 and the room
        // that only holds a switch are not on the map.
        for (level, room) in [(12, 23), (13, 13), (13, 24)] {
            assert!(layout.cell(Spot::new(level, room)).is_none());
            assert!(!reachable(&data, level, room));
        }
        assert!(reachable(&data, 13, 23));
        assert!(reachable(&data, 13, 4));
        let last = Layout::page(&data, 14).unwrap();
        assert_eq!(last.cells.len(), 1);
        assert!(last.exits.is_empty());
        assert!(!reachable(&data, 14, 5));
        assert!(reachable(&data, 14, 1));
    }

    #[test]
    fn pages_skip_level_thirteen() {
        assert_eq!(page_of(13), Some(12));
        assert_eq!(page_of(14), Some(14));
        assert_eq!(page_of(15), None);
        assert_eq!(page_step(12, 1), Some(14));
        assert_eq!(page_step(14, -1), Some(12));
        assert_eq!(page_step(14, 1), None);
        assert_eq!(page_step(1, -1), None);
        assert_eq!(page_name(12), 12);
        assert_eq!(page_name(14), 13);
    }

    #[test]
    fn a_cleared_ceiling_keeps_the_walls_that_carry_on_below() {
        let mut level = level();
        let pos = |tile| Position { room: 2, tile };
        for tile in [0, 9, 19] {
            level.tile_mut(pos(tile)).unwrap().kind = 20;
        }
        clear_ceiling(&mut level, 2);
        assert_eq!(level.tile(pos(0)).unwrap().kind, 0);
        assert_eq!(level.tile(pos(5)).unwrap().kind, 0);
        assert_eq!(level.tile(pos(9)).unwrap().kind, 20);
        assert_eq!(level.tile(pos(19)).unwrap().kind, 20);
        assert_eq!(level.tile(Position { room: 1, tile: 0 }).unwrap().kind, 1);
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
