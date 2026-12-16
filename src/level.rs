//! Layout of a Macintosh LEVL resource. Room numbers start at one, while
//! tile numbers run from zero at the top left to 29 at the bottom right.

pub const COLUMNS: usize = 10;
pub const ROWS: usize = 3;
pub const ROOMS: usize = 24;
const TILES: usize = COLUMNS * ROWS;
const PLANE: usize = TILES * ROOMS;
const EVENTS: usize = 2 * PLANE;
const LINKS: usize = EVENTS + 512;
const START: usize = LINKS + 4 * ROOMS + 64;
const GUARDS: usize = START + ROOMS;
const LEVEL_SIZE: usize = GUARDS + 7 * ROOMS;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position {
    pub room: u8,
    pub tile: u8,
}

impl Position {
    fn checked(room: u8, tile: u8) -> Result<Self, String> {
        if !(1..=ROOMS as u8).contains(&room) || tile as usize >= TILES {
            return Err(format!("invalid LEVL position in room {room}, tile {tile}"));
        }
        Ok(Self { room, tile })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tile {
    pub kind: u8,
    /// Upper three bits in their original positions.
    pub flags: u8,
    pub modifier: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Guard {
    pub tile: u8,
    pub direction: i8,
    pub skill: u8,
    pub color: u8,
}

#[derive(Clone, Debug)]
pub struct Room {
    pub tiles: [Tile; TILES],
    /// A zero link means there is no adjacent room.
    pub left: u8,
    pub right: u8,
    pub up: u8,
    pub down: u8,
    pub guard: Option<Guard>,
}

#[derive(Clone, Debug)]
pub struct Level {
    pub start: Position,
    /// Signed direction byte as stored, before any entrance animation.
    pub direction: i8,
    rooms: Vec<Room>,
    triggers: [Vec<Position>; 256],
}

impl Level {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != LEVEL_SIZE {
            return Err(format!(
                "expected {LEVEL_SIZE} LEVL bytes, got {}",
                bytes.len()
            ));
        }
        let start = Position::checked(bytes[START], bytes[START + 1])?;
        let direction = bytes[START + 2] as i8;
        if !matches!(direction, -1 | 0) {
            return Err(format!("invalid LEVL start direction {direction}"));
        }

        let mut rooms = Vec::with_capacity(ROOMS);
        let mut triggers: [Vec<Position>; 256] = std::array::from_fn(|_| Vec::new());
        for i in 0..ROOMS {
            let links = LINKS + 4 * i;
            let mut neighbors = [0; 4];
            neighbors.copy_from_slice(&bytes[links..links + 4]);
            // LEVL 15 leaves alternating FF/00 padding in unused room slots.
            for link in &mut neighbors {
                if *link == 0xff {
                    *link = 0;
                } else if *link as usize > ROOMS {
                    return Err(format!("room {} links to invalid room {link}", i + 1));
                }
            }
            let [left, right, up, down] = neighbors;
            let tiles = std::array::from_fn(|n| {
                let index = i * TILES + n;
                Tile {
                    kind: bytes[index] & 0x1f,
                    flags: bytes[index] & 0xe0,
                    modifier: bytes[PLANE + index],
                }
            });
            // Unused entries in the event table can contain arbitrary bytes.
            for tile in tiles {
                if matches!(tile.kind, 6 | 15) && triggers[tile.modifier as usize].is_empty() {
                    triggers[tile.modifier as usize] = event_chain(bytes, tile.modifier)?;
                }
            }
            let guard_tile = bytes[GUARDS + i];
            let guard = match guard_tile {
                30 | 0xff => None,
                0..=29 => Some(Guard {
                    tile: guard_tile,
                    direction: bytes[GUARDS + ROOMS + i] as i8,
                    skill: bytes[GUARDS + 4 * ROOMS + i],
                    color: bytes[GUARDS + 6 * ROOMS + i],
                }),
                _ => return Err(format!("invalid guard tile {guard_tile} in room {}", i + 1)),
            };
            rooms.push(Room {
                tiles,
                left,
                right,
                up,
                down,
                guard,
            });
        }
        Ok(Self {
            start,
            direction,
            rooms,
            triggers,
        })
    }

    pub fn room(&self, id: u8) -> Option<&Room> {
        self.rooms.get(id.checked_sub(1)? as usize)
    }

    pub fn tile(&self, pos: Position) -> Option<Tile> {
        self.room(pos.room)?.tiles.get(pos.tile as usize).copied()
    }

    pub fn tile_mut(&mut self, pos: Position) -> Option<&mut Tile> {
        self.rooms
            .get_mut(pos.room.checked_sub(1)? as usize)?
            .tiles
            .get_mut(pos.tile as usize)
    }

    /// The modifier of a raise or drop plate indexes a chain of target tiles.
    pub fn targets(&self, modifier: u8) -> &[Position] {
        &self.triggers[modifier as usize]
    }
}

fn event_chain(bytes: &[u8], first: u8) -> Result<Vec<Position>, String> {
    let mut targets = Vec::new();
    for index in first as usize..256 {
        let a = bytes[EVENTS + index];
        let b = bytes[EVENTS + 256 + index];
        let room = ((a >> 5) & 3) | ((b >> 3) & 0x1c);
        targets.push(Position::checked(room, a & 0x1f)?);
        if a & 0x80 != 0 {
            return Ok(targets);
        }
    }
    Err(format!("unterminated LEVL trigger at {first}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> [u8; 2304] {
        let mut data = [0; 2304];
        data[2112..2115].copy_from_slice(&[24, 29, 255]);
        data[2136..2160].fill(30);
        data
    }

    #[test]
    fn resolves_room_links_tiles_and_guards_at_both_ends() {
        let mut data = fixture();
        data[719] = 0xa3;
        data[1439] = 9;
        data[2044..2048].copy_from_slice(&[1, 0, 3, 5]);
        data[2136] = 7;
        data[2160] = 255;
        data[2232] = 3;
        data[2280] = 4;
        let level = Level::parse(&data).unwrap();
        assert_eq!(level.start, Position { room: 24, tile: 29 });
        assert_eq!(level.direction, -1);
        assert_eq!(
            level.tile(level.start),
            Some(Tile {
                kind: 3,
                flags: 0xa0,
                modifier: 9
            })
        );
        let room = level.room(24).unwrap();
        assert_eq!([room.left, room.right, room.up, room.down], [1, 0, 3, 5]);
        assert_eq!(room.guard, None);
        assert_eq!(
            level.room(1).unwrap().guard,
            Some(Guard {
                tile: 7,
                direction: -1,
                skill: 3,
                color: 4
            })
        );
        assert!(level.room(0).is_none());
        assert!(level.room(25).is_none());
        assert!(level.tile(Position { room: 1, tile: 30 }).is_none());
    }

    #[test]
    fn changes_to_a_room_do_not_affect_a_fresh_attempt() {
        let level = Level::parse(&fixture()).unwrap();
        let mut attempt = level.clone();
        attempt.tile_mut(level.start).unwrap().kind = 11;
        assert_eq!(attempt.tile(level.start).unwrap().kind, 11);
        assert_eq!(level.tile(level.start).unwrap().kind, 0);
        for (room, tile) in [(0, 0), (1, 30), (25, 0)] {
            assert!(attempt.tile_mut(Position { room, tile }).is_none());
        }
    }

    #[test]
    fn reads_chained_plates_with_shared_targets() {
        let mut data = fixture();
        data[..2].copy_from_slice(&[0x2f, 6]);
        data[720..722].copy_from_slice(&[254, 255]);
        data[1694..1696].copy_from_slice(&[0x43, 0x9d]);
        data[1950..1952].copy_from_slice(&[0x7f, 0xc0]);
        let level = Level::parse(&data).unwrap();
        let last = Position { room: 24, tile: 29 };
        assert_eq!(level.targets(254), &[Position { room: 14, tile: 3 }, last]);
        assert_eq!(level.targets(255), &[last]);
        assert!(level.targets(0).is_empty());
        data[1695] &= 0x7f;
        assert!(Level::parse(&data).is_err());
    }

    #[test]
    fn rejects_bad_sizes_and_invalid_references() {
        let data = fixture();
        assert!(Level::parse(&data[..2303]).is_err());
        assert!(Level::parse(&[0; 2305]).is_err());
        for (index, bad) in [
            (2112, 0),
            (2113, 30),
            (2114, 1),
            (1953, 25),
            (2136, 31),
            (0, 15),
        ] {
            let mut changed = data;
            changed[index] = bad;
            assert!(Level::parse(&changed).is_err());
        }
    }
}
