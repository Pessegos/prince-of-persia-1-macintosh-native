//! Level mechanisms use simulation steps. The tile modifier is also the
//! animation state read by collision checks and by the room renderer.

use crate::level::{Level, Position, ROOMS};
use crate::mixer;

#[derive(Clone, Copy, Debug)]
enum Motion {
    Plate(u8),
    Raise { permanent: bool },
    Lower,
    Slam(usize),
    OpenExit,
    CloseEntrance(usize),
    Loose,
    Spikes,
    Chomper,
    Flicker,
}

#[derive(Clone, Copy, Debug)]
pub struct Slab {
    pub position: Position,
    pub y: i16,
    speed: i16,
}

#[derive(Clone, Debug)]
pub struct Environment {
    pub exit_open: bool,
    pub(crate) mirror_pending: bool,
    number: u8,
    room: u8,
    row: u8,
    player_alive: bool,
    pending_shake: i8,
    active: Vec<(Position, Motion)>,
    slabs: Vec<Slab>,
    pub(crate) seed: u32,
    last_creak: i16,
    pub(crate) muted: bool,
}

impl Environment {
    /// Prepare a freshly parsed level. The original transforms the editor's
    /// modifiers once, before entering the first room.
    pub fn new(level: &mut Level, number: u8) -> Self {
        Self::seeded(level, number, 0x1234_5678)
    }

    pub(crate) fn seeded(level: &mut Level, number: u8, seed: u32) -> Self {
        let mut env = Self {
            exit_open: false,
            mirror_pending: false,
            number,
            room: 0,
            row: 3,
            player_alive: true,
            pending_shake: 0,
            active: Vec::new(),
            slabs: Vec::new(),
            seed,
            last_creak: 0,
            muted: false,
        };
        for room in 1..=ROOMS as u8 {
            for tile in 0..30 {
                let pos = Position { room, tile };
                let Some(t) = level.tile(pos) else { continue };
                let modifier = match t.kind {
                    4 => {
                        if t.modifier == 1 {
                            188
                        } else {
                            0
                        }
                    }
                    10 => t.modifier << 5,
                    11 => 0,
                    20 => (t.modifier << 7) | wall_ends(level, pos),
                    _ => continue,
                };
                level.tile_mut(pos).unwrap().modifier = modifier;
            }
        }
        // The opening fall is accompanied by a drop plate in the room to
        // the left. It has already been pressed when the first frame appears.
        if number == 1 {
            let pos = Position { room: 5, tile: 2 };
            if let Some(t) = level.tile(pos).filter(|t| t.kind == 6) {
                env.activate(pos, Motion::Plate(5));
                env.trigger(level, t.modifier, t.kind);
            }
        }
        let mut start = level.start;
        // Level seven starts above the visible room. The opening turn has
        // already crossed the bottom edge before the scenery is set up.
        if number == 7
            && start.room == 17
            && let Some(room) = level.room(start.room)
        {
            start.room = room.down;
            start.tile = 30; // no active row yet
        }
        for tile in 0..30 {
            let pos = Position {
                room: start.room,
                tile,
            };
            if let Some(t) = level.tile_mut(pos).filter(|t| t.kind == 16) {
                t.modifier = 43;
                env.activate(pos, Motion::CloseEntrance(0));
                break;
            }
        }
        env.enter(level, start);
        env
    }

    /// The development map can start away from the entrance. Shut its
    /// door, and level one's opening gate, at once instead of letting them
    /// slam out of sight.
    pub(crate) fn settle_start(&mut self, level: &mut Level) {
        self.active.retain(|&(pos, motion)| {
            if !matches!(motion, Motion::CloseEntrance(_) | Motion::Slam(_)) {
                return true;
            }
            if let Some(tile) = level.tile_mut(pos) {
                tile.modifier = 0;
            }
            false
        });
    }

    pub(crate) fn visible_room(&self) -> u8 {
        self.room
    }

    /// Torches, potions and the sword animate while their room is visible.
    /// Chompers start in staggered phases when the Prince enters their row.
    pub fn enter(&mut self, level: &mut Level, pos: Position) {
        if pos.room == 0 {
            return;
        }
        if self.room != pos.room {
            self.room = pos.room;
            self.row = 3;
            self.mirror_pending = false;
            self.active.retain(|(_, m)| !matches!(m, Motion::Flicker));
            for tile in 0..30 {
                let p = Position {
                    room: pos.room,
                    tile,
                };
                let Some(t) = level.tile_mut(p) else { continue };
                t.modifier = match t.kind {
                    10 => t.modifier & 0xe0,
                    19 | 30 => self.random(9),
                    22 => self.random(256) & 31,
                    _ => continue,
                };
                self.activate(p, Motion::Flicker);
            }
            if self.number == 13
                && matches!(pos.room, 16 | 23)
                && let Some(room) = level.room(pos.room).map(|r| r.up)
            {
                for tile in 22..=27 {
                    let p = Position { room, tile };
                    let delay = self.random(256) & 15;
                    if let Some(t) = level
                        .tile_mut(p)
                        .filter(|t| t.kind == 11 && t.flags & 32 == 0)
                    {
                        t.modifier = delay.wrapping_neg();
                        self.activate(p, Motion::Loose);
                    }
                }
            }
        }
        let row = pos.tile / 10;
        if self.row == row || row >= 3 {
            return;
        }
        self.row = row;
        self.start_chompers(level, pos.room, row as i8);
    }

    // Passing through empty air changes the current row without starting
    // its chompers. They start on landing or on an explicit sequence step.
    pub(crate) fn follow(&mut self, level: &mut Level, room: u8, row: i8) {
        let row = if (0..3).contains(&row) { row as u8 } else { 3 };
        if self.room != room {
            self.enter(
                level,
                Position {
                    room,
                    tile: row * 10,
                },
            );
        } else {
            self.row = row;
        }
    }

    pub(crate) fn start_chompers(&mut self, level: &mut Level, room: u8, row: i8) {
        if !(0..3).contains(&row) {
            return;
        }
        let row = row as u8;
        let mut phase = 15;
        for tile in row * 10..row * 10 + 10 {
            let p = Position { room, tile };
            if let Some(t) = level
                .tile_mut(p)
                .filter(|t| t.kind == 18 && !matches!(t.modifier & 127, 1..=5))
            {
                t.modifier = (t.modifier & 128) | phase;
                self.activate(p, Motion::Chomper);
                phase -= 3;
                if phase < 6 {
                    phase += 10;
                }
            }
        }
    }

    pub(crate) fn player_died(&mut self) {
        self.player_alive = false;
    }

    pub fn falling_slabs(&self) -> &[Slab] {
        &self.slabs
    }

    /// Check the Prince's pose before movement, after advancing the slabs.
    /// A newly detached slab has no speed until the next simulation step.
    pub fn hit_slabs(&self, room: u8, column: i16, y: i16, frame: u8, action: u8) -> bool {
        if !matches!(action, 0 | 1 | 7) || (self.number != 13 && (5..15).contains(&frame)) {
            return false;
        }
        self.slabs.iter().any(|slab| {
            slab.speed > 0
                && slab.position.room == room
                && i16::from(slab.position.tile % 10) == column
                && (1..30).contains(&y.saturating_sub(slab.y))
        })
    }

    pub fn pressed(&self, pos: Position) -> bool {
        self.active
            .iter()
            .any(|&(p, m)| p == pos && matches!(m, Motion::Plate(_)))
    }

    fn activate(&mut self, pos: Position, motion: Motion) {
        if let Some((_, old)) = self.active.iter_mut().find(|(p, _)| *p == pos) {
            *old = motion;
        } else {
            self.active.push((pos, motion));
        }
    }

    fn trigger(&mut self, level: &mut Level, event: u8, source: u8) {
        for i in 0..level.targets(event).len() {
            let pos = level.targets(event)[i];
            let Some(t) = level.tile_mut(pos) else {
                continue;
            };
            let motion = match (t.kind, source) {
                (16, _) if t.modifier == 0 => Motion::OpenExit,
                (4, 15) if t.modifier == 255 => continue,
                (4, 15) if t.modifier >= 188 => {
                    t.modifier = 238;
                    continue;
                }
                (4, 15) => {
                    // Resume at the next multiple of four if closing.
                    t.modifier = (t.modifier + 3) & !3;
                    Motion::Raise { permanent: false }
                }
                (4, 14) => {
                    // CODE 4, $2544. A permanent raise latches a fully
                    // open gate on contact, before its next animation step.
                    if t.modifier >= 188 {
                        t.modifier = 255;
                    }
                    Motion::Raise { permanent: true }
                }
                (4, 6) if t.modifier != 0 => Motion::Slam(0),
                _ => continue,
            };
            self.activate(pos, motion);
        }
    }

    /// Activate a plate without a footstep, as when drinking a potion.
    pub(crate) fn press_plate(&mut self, level: &mut Level, pos: Position) {
        if let Some(tile) = level.tile(pos).filter(|t| matches!(t.kind, 6 | 15)) {
            self.activate(pos, Motion::Plate(5));
            self.trigger(level, tile.modifier, tile.kind);
        }
    }

    fn plate_sound(&self, pos: Position, sounds: &mut Vec<i16>) {
        if !self
            .active
            .iter()
            .any(|&(p, m)| p == pos && matches!(m, Motion::Plate(2..)))
        {
            sounds.push(5003);
        }
    }

    /// Contact after movement. This also lets a guard operate a plate.
    pub fn contact(&mut self, level: &mut Level, pos: Position, sounds: &mut Vec<i16>) {
        let Some(tile) = level.tile_mut(pos) else {
            return;
        };
        match tile.kind {
            6 | 15 => {
                self.plate_sound(pos, sounds);
                self.press_plate(level, pos);
            }
            11 if tile.flags & 0x20 == 0 && (tile.modifier == 0 || tile.modifier >= 128) => {
                tile.modifier = 1;
                self.activate(pos, Motion::Loose);
            }
            _ => {}
        }
    }

    /// A body left on a plate holds its target open or closed permanently.
    pub fn hold_plate(&mut self, level: &mut Level, pos: Position, sounds: &mut Vec<i16>) {
        if let Some(tile) = level.tile_mut(pos).filter(|t| matches!(t.kind, 6 | 15)) {
            self.plate_sound(pos, sounds);
            let source = if tile.kind == 15 { 14 } else { 6 };
            let event = tile.modifier;
            tile.kind = if source == 14 { 1 } else { 5 };
            tile.flags = 0;
            self.trigger(level, event, source);
        }
    }

    pub fn spikes(&mut self, level: &mut Level, pos: Position, sounds: &mut Vec<i16>) {
        let Some(tile) = level.tile_mut(pos).filter(|t| t.kind == 2) else {
            return;
        };
        match tile.modifier {
            0 => {
                self.activate(pos, Motion::Spikes);
                sounds.push(5049);
            }
            128..=254 => tile.modifier = 143,
            _ => {}
        }
    }

    pub(crate) fn queue_shake(&mut self, direction: i8) {
        self.pending_shake = direction;
    }

    // CODE 3, $1670. The sequence records only the direction. The Prince's
    // position after movement determines which row of loose tiles shakes.
    pub(crate) fn shake_after_movement(&mut self, level: &mut Level, room: u8, row: i8) {
        let direction = std::mem::take(&mut self.pending_shake);
        if direction != 0 {
            self.shake(level, room, row - i8::from(direction > 0));
        }
    }

    pub fn shake(&mut self, level: &mut Level, room: u8, row: i8) {
        if self.number == 13 {
            return;
        }
        let (room, row) = match row {
            -1 => (level.room(room).map_or(0, |r| r.up), 2),
            0..=2 => (room, row as u8),
            3 => (level.room(room).map_or(0, |r| r.down), 0),
            _ => return,
        };
        for tile in row * 10..row * 10 + 10 {
            let pos = Position { room, tile };
            if let Some(t) = level
                .tile_mut(pos)
                .filter(|t| t.kind == 11 && t.modifier == 0)
            {
                t.modifier = 128;
                self.activate(pos, Motion::Loose);
            }
        }
    }

    pub fn tick(
        &mut self,
        level: &mut Level,
        player: Option<Position>,
        shake_row: Option<(u8, i8)>,
        sounds: &mut Vec<i16>,
    ) {
        if let Some(pos) = player {
            self.enter(level, pos);
        }
        self.fall(level, sounds);
        // Existing mechanisms advance before the Prince moves. A new
        // contact changes the tile now and starts its motion next step.
        let mut i = 0;
        while i < self.active.len() {
            let (pos, motion) = self.active[i];
            if let Some(next) = self.advance(level, pos, motion, sounds) {
                self.active[i].1 = next;
                i += 1;
            } else {
                self.active.remove(i);
            }
        }
        if let Some(pos) = player {
            self.contact(level, pos, sounds);
            self.spikes(level, pos, sounds);
        }
        if let Some((room, row)) = shake_row {
            self.shake(level, room, row);
        }
    }

    fn advance(
        &mut self,
        level: &mut Level,
        pos: Position,
        motion: Motion,
        sounds: &mut Vec<i16>,
    ) -> Option<Motion> {
        use Motion::*;
        let gate_audible = (self.number == 3 && pos.room == 2)
            || (pos.room == self.room && pos.tile % 10 != 9)
            || (level.room(self.room)?.left == pos.room && pos.tile % 10 == 9);
        let tile = level.tile_mut(pos)?;
        let m = &mut tile.modifier;
        match motion {
            Plate(n) if n > 1 && matches!(tile.kind, 6 | 15) => Some(Plate(n - 1)),
            Chomper if tile.kind == 18 => {
                let phase = (*m & 127) % 15 + 1;
                *m = (*m & 128) | phase;
                if phase == 2 {
                    sounds.push(5047);
                }
                // CODE 4, $1f0e. After a death only the trap that struck
                // the Prince keeps moving. Others finish their current bite.
                let active = pos.room == self.room
                    && pos.tile / 10 == self.row
                    && (self.player_alive || *m & 128 != 0);
                (phase < 6 || active).then_some(Chomper)
            }
            Flicker => {
                *m = match tile.kind {
                    19 | 30 => {
                        let frame = self.random(256);
                        if frame < 9 && frame != *m {
                            frame
                        } else if *m < 8 {
                            *m + 1
                        } else {
                            0
                        }
                    }
                    10 => {
                        (*m & 0xe0)
                            | match *m & 15 {
                                0 => 1 + self.random(2),
                                1..=5 => (*m & 15) + 1,
                                _ => 0,
                            }
                    }
                    22 if *m == 1 => 40 + self.random(64),
                    22 => m.wrapping_sub(1),
                    _ => return None,
                };
                Some(Flicker)
            }
            Raise { permanent } if tile.kind == 4 => {
                *m = m.saturating_add(4);
                if *m < 188 {
                    if *m % 8 == 0 {
                        sounds.push(5005);
                    }
                    Some(motion)
                } else if permanent {
                    *m = 255;
                    if gate_audible {
                        sounds.push(5007);
                    }
                    None
                } else {
                    *m = 238;
                    sounds.push(5007);
                    Some(Lower)
                }
            }
            Lower if tile.kind == 4 => {
                *m = m.saturating_sub(1);
                if *m == 0 {
                    if gate_audible {
                        sounds.push(5007);
                    }
                    return None;
                }
                if gate_audible && *m < 188 && *m % 4 == 3 {
                    sounds.push(5004);
                }
                Some(Lower)
            }
            Slam(i) if tile.kind == 4 => {
                let speed = [40, 60, 80, 100, 120][i];
                if *m < speed {
                    *m = 0;
                    sounds.push(5006);
                    None
                } else {
                    *m -= speed;
                    Some(Slam((i + 1).min(4)))
                }
            }
            OpenExit if tile.kind == 16 => {
                if *m == 0 {
                    sounds.push(mixer::OPEN_EXIT);
                }
                if *m < 42 {
                    *m += 1;
                    return Some(OpenExit);
                }
                sounds.push(mixer::STOP);
                self.exit_open = true;
                if self.number == 4 {
                    // CODE 4, $216e and $1bb4. The mirror lookup changes
                    // the destination room but keeps the door's tile index.
                    // The torch there returns to frame zero on its next step.
                    if let Some(mirror) = level.tile_mut(Position { room: 4, tile: 4 }) {
                        mirror.kind = 13;
                        mirror.flags = 0;
                        // The room is already on screen. The Mac reveals
                        // the mirror the next time it paints the whole room.
                        self.mirror_pending = self.room == 4;
                    }
                    if let Some(target) = level.tile_mut(Position {
                        room: 4,
                        tile: pos.tile,
                    }) {
                        target.modifier = 43;
                    }
                } else {
                    *m = 43;
                }
                None
            }
            CloseEntrance(i) if tile.kind == 16 => {
                if i == 0 {
                    sounds.push(5015);
                }
                let speed = [5, 17, 99][i];
                if *m < speed {
                    *m = 0;
                    sounds.push(5014);
                    None
                } else {
                    *m -= speed;
                    Some(CloseEntrance(i + 1))
                }
            }
            Spikes if tile.kind == 2 && *m != 255 => {
                *m = match *m {
                    4 => 143,
                    8 => 0,
                    129 => 6,
                    128.. => *m - 1,
                    _ => *m + 1,
                };
                (*m != 0).then_some(Spikes)
            }
            Loose if tile.kind == 11 => {
                *m = m.wrapping_add(1);
                match *m {
                    132 => {
                        *m = 0;
                        self.creak(sounds);
                        None
                    }
                    11 => {
                        tile.kind = 0;
                        tile.flags = 0;
                        *m = self.palace();
                        self.slabs.push(Slab {
                            position: pos,
                            y: 65 + i16::from(pos.tile / 10) * 63,
                            speed: 0,
                        });
                        None
                    }
                    n => {
                        if (n < 128 || self.number != 13) && matches!(n & 127, 1..=3 | 5 | 8) {
                            self.creak(sounds);
                        }
                        Some(Loose)
                    }
                }
            }
            _ => None,
        }
    }

    fn palace(&self) -> u8 {
        u8::from(crate::data::palace(self.number))
    }

    // Use the Mac random step, with a repeatable seed for replays.
    fn random(&mut self, choices: u32) -> u8 {
        random_step(&mut self.seed, choices)
    }

    // The Mac remembers the last loose-floor sound even across levels.
    // A repeat takes another random draw, which affects the next guard.
    pub(crate) fn inherit_sounds(&mut self, previous: &Self) {
        self.last_creak = previous.last_creak;
        self.muted = previous.muted;
    }

    fn creak(&mut self, sounds: &mut Vec<i16>) {
        loop {
            let sound = 5020 + i16::from(self.random(3));
            if sound != self.last_creak {
                if !self.muted {
                    self.last_creak = sound;
                }
                sounds.push(sound);
                break;
            }
        }
    }

    fn fall(&mut self, level: &mut Level, sounds: &mut Vec<i16>) {
        let mut moving = std::mem::take(&mut self.slabs);
        let mut i = 0;
        while i < moving.len() {
            let mut slab = moving[i];
            i += 1;
            slab.speed = (slab.speed + 3).min(30);
            slab.y += slab.speed;
            let pos = slab.position;
            let row = pos.tile / 10;
            if slab.y < 62 + i16::from(row) * 63 {
                self.slabs.push(slab);
                continue;
            }
            let Some(tile) = level.tile(pos) else {
                continue;
            };
            match tile.kind {
                0 | 11 => {
                    if tile.kind == 11 {
                        let loose = level.tile_mut(pos).unwrap();
                        loose.kind = 0;
                        loose.flags = 0;
                        loose.modifier = self.palace();
                        slab.speed /= 2;
                    }
                    if row == 2 {
                        slab.position.room = level.room(pos.room).unwrap().down;
                        slab.position.tile %= 10;
                        slab.y -= 192;
                    } else {
                        slab.position.tile += 10;
                    }
                    if slab.position.room != 0 {
                        if tile.kind == 11 {
                            moving.push(Slab {
                                y: slab.y + 6,
                                ..slab
                            });
                        }
                        self.slabs.push(slab);
                    }
                }
                kind => {
                    sounds.push(5002);
                    self.shake(level, pos.room, row as i8);
                    if matches!(kind, 6 | 15) {
                        sounds.push(5003);
                        self.trigger(level, tile.modifier, if kind == 15 { 14 } else { 6 });
                    }
                    if matches!(kind, 1 | 2 | 6 | 10 | 15 | 19 | 30) {
                        let ground = level.tile_mut(pos).unwrap();
                        ground.flags = 0;
                        ground.kind = if matches!(kind, 19 | 30) { 30 } else { 14 };
                    }
                }
            }
        }
    }
}

fn wall_ends(level: &Level, pos: Position) -> u8 {
    let room = level.room(pos.room).unwrap();
    let left = if pos.tile.is_multiple_of(10) {
        Position {
            room: room.left,
            tile: pos.tile + 9,
        }
    } else {
        Position {
            tile: pos.tile - 1,
            ..pos
        }
    };
    let is_wall = |p: Position| p.room == 0 || level.tile(p).is_some_and(|t| t.kind == 20);
    let right_wall = if pos.tile % 10 != 9 {
        is_wall(Position {
            tile: pos.tile + 1,
            ..pos
        })
    } else if room.right == 0 {
        true
    } else {
        // The Mac reads two tiles before the expected neighbour in the
        // flattened level. The first row can even refer to the prior room.
        let index = u16::from(room.right - 1) * 30 + u16::from(pos.tile);
        index.checked_sub(11).is_some_and(|n| {
            is_wall(Position {
                room: (n / 30) as u8 + 1,
                tile: (n % 30) as u8,
            })
        })
    };
    (u8::from(is_wall(left)) << 1) | u8::from(right_wall)
}

/// Macintosh CODE 2 uses the previous low word in the result. The seed
/// continues across torch flickers, sound choices and combat decisions.
pub(crate) fn random_step(seed: &mut u32, choices: u32) -> u8 {
    let old = *seed;
    *seed = ((old ^ 0x569a).wrapping_add(old >> 16) & 65535) * 0x6a59;
    (((seed.wrapping_add(old) & 65535) * choices) >> 16) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATE: Position = Position { room: 1, tile: 2 };
    const GATE: Position = Position { room: 1, tile: 5 };
    const EXIT: Position = Position { room: 2, tile: 4 };

    fn fixture() -> [u8; 2304] {
        let mut bytes = [0; 2304];
        bytes[2112] = 1;
        bytes[2136..2160].fill(30);
        bytes[2] = 15;
        bytes[5] = 4;
        bytes[34] = 16;
        bytes[1440] = 0x20 | 5;
        bytes[1441] = 0x80 | 0x40 | 4;
        bytes
    }

    #[test]
    fn falling_through_a_row_starts_the_chompers_only_on_landing() {
        let mut bytes = fixture();
        let pos = Position { room: 1, tile: 16 };
        bytes[16] = 18;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 8);
        env.follow(&mut level, 1, 1);
        let mut sounds = vec![];
        env.tick(&mut level, None, None, &mut sounds);
        assert_eq!(level.tile(pos).unwrap().modifier, 0);
        env.start_chompers(&mut level, 1, 1);
        for expected in [15, 1, 2] {
            assert_eq!(level.tile(pos).unwrap().modifier, expected);
            env.tick(&mut level, None, None, &mut sounds);
        }
        assert_eq!(sounds, [5047]);
    }

    #[test]
    fn only_a_bloodied_chomper_keeps_moving_after_death() {
        for (blood, expected) in [(0, 1), (128, 2)] {
            let mut bytes = fixture();
            bytes[2] = 18;
            bytes[720 + 2] = blood;
            let mut level = Level::parse(&bytes).unwrap();
            let mut env = Environment::new(&mut level, 2);
            let mut sounds = vec![];
            env.tick(&mut level, None, None, &mut sounds);
            env.player_died();
            for _ in 0..16 {
                env.tick(&mut level, None, None, &mut sounds);
            }
            assert_eq!(sounds, vec![5047; expected]);
            assert_eq!(level.tile(PLATE).unwrap().modifier & 128, blood);
        }
    }

    #[test]
    fn opening_drop_plate_closes_the_gate_in_four_steps() {
        let mut bytes = fixture();
        bytes[122] = 6;
        bytes[129] = 4;
        bytes[720 + 129] = 1;
        bytes[1440] = 0x80 | 0x20 | 9;
        bytes[1696] = 0x20;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 1);
        let gate = Position { room: 5, tile: 9 };
        let plate = Position { room: 5, tile: 2 };
        assert_eq!(level.tile(gate).unwrap().modifier, 188);
        let mut sounds = vec![];
        for height in [148, 88, 8, 0] {
            env.tick(&mut level, None, None, &mut sounds);
            assert!(env.pressed(plate));
            assert_eq!(level.tile(gate).unwrap().modifier, height);
        }
        env.tick(&mut level, None, None, &mut sounds);
        assert!(!env.pressed(plate));
        assert_eq!(sounds, [5006]);
    }

    #[test]
    fn a_start_away_from_the_entrance_shuts_the_opening_gate_quietly() {
        let mut bytes = fixture();
        bytes[122] = 6;
        bytes[129] = 4;
        bytes[720 + 129] = 1;
        bytes[1440] = 0x80 | 0x20 | 9;
        bytes[1696] = 0x20;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 1);
        let gate = Position { room: 5, tile: 9 };
        env.settle_start(&mut level);
        assert_eq!(level.tile(gate).unwrap().modifier, 0);
        let mut sounds = vec![];
        for _ in 0..8 {
            env.tick(&mut level, None, None, &mut sounds);
        }
        assert_eq!(level.tile(gate).unwrap().modifier, 0);
        assert!(!sounds.contains(&5006));
    }

    #[test]
    fn held_plate_raises_a_gate_and_opens_an_exit_in_another_room() {
        let mut level = Level::parse(&fixture()).unwrap();
        let mut env = Environment::new(&mut level, 2);
        let mut sounds = vec![];
        for step in 0..=50 {
            env.tick(&mut level, Some(PLATE), None, &mut sounds);
            assert_eq!(env.exit_open, step >= 43);
            assert_eq!(level.tile(EXIT).unwrap().modifier, step.min(43));
            assert_eq!(
                level.tile(GATE).unwrap().modifier,
                if step < 47 { 4 * step } else { 238 }
            );
        }
        assert_eq!(sounds.iter().filter(|&&id| id == 5003).count(), 1);
        assert_eq!(
            sounds
                .iter()
                .copied()
                .filter(|&id| id < 0)
                .collect::<Vec<_>>(),
            [mixer::OPEN_EXIT, mixer::STOP]
        );
        assert!(sounds.contains(&5007));
        for _ in 0..238 {
            env.tick(&mut level, None, None, &mut sounds);
        }
        assert_eq!(level.tile(GATE).unwrap().modifier, 0);
        assert!(env.exit_open);
    }

    #[test]
    fn a_permanent_raise_latches_an_open_gate_immediately() {
        for (height, expected) in [(187, 187), (188, 255), (235, 255)] {
            let mut level = Level::parse(&fixture()).unwrap();
            let mut env = Environment::new(&mut level, 5);
            level.tile_mut(GATE).unwrap().modifier = height;
            env.hold_plate(&mut level, PLATE, &mut vec![]);
            assert_eq!(level.tile(GATE).unwrap().modifier, expected);
            env.tick(&mut level, None, None, &mut vec![]);
            assert_eq!(level.tile(GATE).unwrap().modifier, 255);
        }
    }

    #[test]
    fn installing_the_mirror_leaves_the_door_one_pixel_lower() {
        let exit = Position { room: 2, tile: 12 };
        let torch = Position { room: 4, tile: 12 };
        let mut bytes = fixture();
        bytes[34] = 0;
        bytes[42] = 16;
        bytes[102] = 19;
        bytes[1441] = 0x80 | 0x40 | 12;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 4);
        env.enter(&mut level, torch);
        env.press_plate(&mut level, PLATE);
        for _ in 0..43 {
            env.tick(&mut level, None, None, &mut Vec::new());
        }
        assert!(env.exit_open);
        assert_eq!(level.tile(exit).unwrap().modifier, 42);
        assert_eq!(level.tile(Position { room: 4, tile: 4 }).unwrap().kind, 13);
        assert_eq!(level.tile(torch).unwrap().modifier, 43);
        env.seed = 0;
        env.tick(&mut level, None, None, &mut vec![]);
        assert_eq!(level.tile(torch).unwrap().modifier, 0);
    }

    #[test]
    fn loose_floor_shakes_then_breaks_and_pins_a_raise_plate() {
        let mut bytes = fixture();
        bytes[2] = 11;
        bytes[3] = 11 | 0x20;
        bytes[12] = 15;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 2);
        let mut sounds = vec![];
        env.tick(&mut level, None, Some((1, 0)), &mut sounds);
        assert_eq!(level.tile(PLATE).unwrap().modifier, 128);
        for _ in 0..4 {
            env.tick(&mut level, None, None, &mut sounds);
        }
        assert_eq!(level.tile(PLATE).unwrap().modifier, 0);
        for step in 1..=10 {
            env.tick(&mut level, Some(PLATE), None, &mut sounds);
            assert_eq!(level.tile(PLATE).unwrap().modifier, step);
        }
        env.tick(&mut level, Some(PLATE), None, &mut sounds);
        assert_eq!(env.falling_slabs()[0].y, 65);
        assert_eq!(level.tile(PLATE).unwrap().kind, 0);
        for _ in 0..60 {
            env.tick(
                &mut level,
                Some(Position { room: 1, tile: 3 }),
                None,
                &mut sounds,
            );
        }
        assert!(env.falling_slabs().is_empty());
        assert_eq!(level.room(1).unwrap().tiles[3].kind, 11);
        assert_eq!(level.room(1).unwrap().tiles[12].kind, 14);
        assert_eq!(level.tile(GATE).unwrap().modifier, 255);
        assert!(sounds.contains(&5002));
    }

    #[test]
    fn changing_levels_retains_the_last_audible_floor_creak() {
        let mut level = Level::parse(&fixture()).unwrap();
        let mut env = Environment::new(&mut level, 2);
        let mut sounds = Vec::new();
        env.creak(&mut sounds);
        let mut retry = Environment::new(&mut level, 2);
        retry.inherit_sounds(&env);
        retry.muted = true;
        retry.creak(&mut sounds);
        assert_ne!(sounds[0], sounds[1]);
        assert_eq!(retry.last_creak, sounds[0]);
        retry.muted = false;
        retry.creak(&mut sounds);
        assert_ne!(sounds[0], sounds[2]);
        assert_eq!(retry.last_creak, sounds[2]);
    }

    #[test]
    fn a_body_landing_on_a_plate_clicks_only_if_it_was_released() {
        for kind in [6, 15] {
            for previously_pressed in [false, true] {
                let mut level = Level::parse(&fixture()).unwrap();
                let mut env = Environment::new(&mut level, 8);
                let plate = level.tile_mut(PLATE).unwrap();
                plate.kind = kind;
                plate.flags = 0x20;
                let mut sounds = vec![];
                if previously_pressed {
                    env.contact(&mut level, PLATE, &mut sounds);
                }
                env.hold_plate(&mut level, PLATE, &mut sounds);
                env.hold_plate(&mut level, PLATE, &mut sounds);
                assert_eq!(sounds, [5003]);
                assert_eq!(level.tile(PLATE).unwrap().flags, 0);
                assert_eq!(
                    level.tile(PLATE).unwrap().kind,
                    if kind == 6 { 5 } else { 1 }
                );
            }
        }
    }

    #[test]
    fn a_shake_uses_the_final_row_once_and_the_latest_direction() {
        let mut bytes = fixture();
        bytes[4] = 11;
        bytes[14] = 11;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 2);
        env.queue_shake(-1);
        env.queue_shake(1);
        env.shake_after_movement(&mut level, 1, 2);
        env.shake_after_movement(&mut level, 1, 1);
        assert_eq!(
            level.tile(Position { room: 1, tile: 4 }).unwrap().modifier,
            0
        );
        assert_eq!(
            level.tile(Position { room: 1, tile: 14 }).unwrap().modifier,
            128
        );
    }

    #[test]
    fn spikes_extend_hold_and_retract_before_rearming() {
        let mut bytes = fixture();
        bytes[2] = 2;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 2);
        let mut sounds = vec![];
        env.tick(&mut level, Some(PLATE), None, &mut sounds);
        for frame in [1, 2, 3, 4, 143]
            .into_iter()
            .chain((129..=142).rev())
            .chain([6, 7, 8, 0])
        {
            env.tick(&mut level, None, None, &mut sounds);
            assert_eq!(level.tile(PLATE).unwrap().modifier, frame);
        }
        assert_eq!(sounds, [5049]);
    }

    #[test]
    fn right_edge_wall_uses_the_mac_tile_offset() {
        let mut bytes = fixture();
        bytes[1953] = 2;
        bytes[19] = 20;
        bytes[38] = 20;
        let mut level = Level::parse(&bytes).unwrap();
        Environment::new(&mut level, 2);
        assert_eq!(level.room(1).unwrap().tiles[19].modifier, 1);
    }

    #[test]
    fn a_running_prince_avoids_a_falling_slab_except_on_level_thirteen() {
        let mut bytes = fixture();
        bytes[2] = 11;
        bytes[12] = 1;
        let mut level = Level::parse(&bytes).unwrap();
        let mut env = Environment::new(&mut level, 2);
        env.contact(&mut level, PLATE, &mut vec![]);
        for _ in 0..14 {
            env.tick(&mut level, None, None, &mut vec![]);
        }
        assert!(env.hit_slabs(1, 2, 118, 15, 0));
        assert!(!env.hit_slabs(1, 3, 118, 15, 0));
        assert!(!env.hit_slabs(1, 2, 118, 8, 1));
        assert!(!env.hit_slabs(1, 2, 118, 107, 5));
        env.number = 13;
        assert!(env.hit_slabs(1, 2, 118, 8, 1));
    }
}
