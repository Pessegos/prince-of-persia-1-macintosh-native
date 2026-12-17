//! Contact with terrain, evaluated once per simulation step.
use crate::{
    actor::{Actor, Bounds, Event, Role, baseline},
    control::{column, edge_distance, floor, grabbable, position},
    data::GameData,
    level::{Level, Position, Tile},
    sequence::Animations,
};

const WALL: Tile = Tile {
    kind: 20,
    flags: 0,
    modifier: 0,
};

#[derive(Clone, Debug, Default)]
pub struct Physics {
    previous: Option<Bounds>,
    pub(crate) impact: Option<(i16, Bounds)>,
    pub(crate) contact: Option<Position>,
    screamed: bool,
}

pub struct Terrain<'a> {
    pub data: &'a GameData,
    pub level: &'a Level,
    pub guard_bank: i16,
    pub floating: bool,
}

impl Terrain<'_> {
    fn tile(&self, actor: &Actor, col: i16, row: i8) -> Tile {
        position(self.level, actor.room, col, row)
            .and_then(|pos| self.level.tile(pos))
            .unwrap_or(WALL)
    }

    fn next_frame(
        &self,
        actor: &mut Actor,
        sequence: u8,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        actor.select(&self.data.animations, sequence)?;
        actor.animate(&self.data.animations, self.floating, events)
    }

    fn col(&self, actor: &Actor) -> i16 {
        column(actor.foot(&self.data.animations))
    }

    fn ahead(&self, actor: &Actor, distance: i16) -> Tile {
        self.tile(
            actor,
            self.col(actor) + distance * actor.facing(),
            actor.row,
        )
    }

    fn edge(&self, actor: &Actor) -> i16 {
        edge_distance(actor.foot(&self.data.animations), actor.left)
    }

    fn shift_out_of_wall(&self, actor: &mut Actor, col: i16) -> i16 {
        if self.tile(actor, col, actor.row).kind == 20 {
            let d = self.edge(actor);
            let delta = if d < 8 && self.tile(actor, col + actor.facing(), actor.row).kind != 20 {
                d + 4
            } else {
                6 - d
            };
            actor.x += actor.facing() * delta;
            self.col(actor)
        } else {
            col
        }
    }

    fn start_fall(&self, actor: &mut Actor, events: &mut Vec<Event>) -> Result<(), String> {
        actor.sword = false;
        actor.row += 1;
        events.push(Event::StartChompers(actor.room, actor.row));
        let frame = actor.frame;
        let sequence = match frame {
            13 => 19,
            26 => 18,
            44 => 21,
            81..=85 => {
                actor.x += 5 * actor.facing();
                19
            }
            150..=179 => {
                if actor.role == Role::Guard && actor.vx >= 0 {
                    events.push(Event::Pursuit(false));
                    83
                } else {
                    if actor.role != Role::Guard {
                        events.push(Event::Pursuit(true));
                    }
                    if actor.left && self.edge(actor) <= 7 {
                        actor.x += 5;
                    }
                    if actor.role == Role::Guard { 82 } else { 81 }
                }
            }
            _ => 7,
        };
        self.next_frame(actor, sequence, events)?;
        if self.ahead(actor, 0).kind == 20 {
            self.shift_out_of_wall(actor, self.col(actor));
        } else if self.ahead(actor, 1).kind == 20 {
            if frame == 44 && self.edge(actor) < 6 {
                self.next_frame(actor, 104, events)?;
            } else {
                actor.x -= actor.facing();
            }
        }
        Ok(())
    }

    fn catch(&self, actor: &mut Actor, events: &mut Vec<Event>) -> Result<(), String> {
        if actor.vy >= 32 || actor.hp == 0 || actor.y + 25 < baseline(actor.row) {
            return Ok(());
        }
        let old_x = actor.x;
        actor.x -= 8 * actor.facing();
        let col = self.col(actor);
        let gap = self.tile(actor, col, actor.row - 1);
        let ledge = self.tile(actor, col + actor.facing(), actor.row - 1);
        if grabbable(gap, ledge, actor.left) {
            actor.x += self.edge(actor) * actor.facing();
            actor.y = baseline(actor.row);
            actor.vy = 0;
            self.next_frame(actor, 15, events)?;
            events.push(Event::Sound(5009));
        } else {
            actor.x = old_x;
        }
        Ok(())
    }

    fn land(&self, actor: &mut Actor, events: &mut Vec<Event>) -> Result<(), String> {
        actor.y = baseline(actor.row);
        let col = self.col(actor);
        let mut spike_col = col;
        if self.tile(actor, col, actor.row).kind != 2 {
            events.push(Event::StartChompers(actor.room, actor.row));
            if !floor(self.ahead(actor, 1).kind) && self.edge(actor) < 3 {
                actor.x -= 3 * actor.facing();
            }
            if actor.hp > 0 && self.edge(actor) >= 12 {
                spike_col -= actor.facing();
            }
        }
        let spikes = self.tile(actor, spike_col, actor.row);
        if spikes.kind == 2 && spike_state(spikes.modifier) != 0 && !actor.god {
            return self.impale(actor, spike_col, events);
        }
        // God mode turns a deadly fall into a hard landing.
        let deadly = actor.vy >= 33 || (actor.vy >= 22 && actor.role == Role::Guard);
        let sequence = if actor.hp == 0 || (deadly && !actor.god) {
            actor.hp = 0;
            events.push(Event::Sound(5000));
            22
        } else if actor.vy >= 22 && actor.role != Role::Shadow {
            if !actor.god {
                actor.hp -= 1;
            }
            if actor.hp == 0 {
                events.push(Event::Sound(5000));
                22
            } else {
                events.push(Event::Sound(5016));
                20
            }
        } else if matches!(actor.role, Role::Guard | Role::Skeleton) {
            actor.sword = true;
            63
        } else {
            if actor.role == Role::Prince {
                events.push(Event::Sound(5017));
            }
            17
        };
        self.next_frame(actor, sequence, events)?;
        actor.vy = 0;
        Ok(())
    }

    fn impale(&self, actor: &mut Actor, col: i16, events: &mut Vec<Event>) -> Result<(), String> {
        if let Some(pos) = position(self.level, actor.room, col, actor.row) {
            events.push(Event::Impaled(pos));
        }
        // The trap can belong to a neighbouring room. Its local column
        // determines the impact pose before the next room is selected.
        actor.x = 68 + 14 * col.rem_euclid(10) + 8 * actor.facing();
        actor.y = baseline(actor.row);
        actor.vy = 0;
        actor.hp = 0;
        events.push(Event::Sound(5048));
        self.next_frame(actor, 51, events)
    }

    fn bump(
        &self,
        actor: &mut Actor,
        bounds: Bounds,
        previous: Bounds,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        if actor.hp == 0 || matches!(actor.action, 2 | 6 | 7) || (135..149).contains(&actor.frame) {
            return Ok(());
        }
        // Only a newly crossed edge can cause a bump. A closed gate that
        // already intersects a pose must not start a fresh recoil every tick.
        for col in column(bounds.hit_left()) - 1..=column(bounds.hit_right()) + 2 {
            let tile = self.tile(actor, col, actor.row);
            let Some((l, r)) = barrier(col, tile, bounds.height) else {
                continue;
            };
            let (delta, crossing) = if (!actor.left || actor.sword)
                && previous.hit_right() <= l
                && bounds.hit_right() > l
            {
                (l - bounds.hit_right(), 1)
            } else if (actor.left || actor.sword)
                && previous.hit_left() >= r
                && bounds.hit_left() < r
            {
                (r - bounds.hit_left(), -1)
            } else {
                continue;
            };
            if tile.kind == 13 && actor.left && (39..44).contains(&actor.frame) {
                continue;
            }
            actor.x += delta;
            let surface = if tile.kind == 20 || (crossing < 0 && matches!(tile.kind, 7 | 12)) {
                self.tile(actor, col - crossing, actor.row)
            } else {
                tile
            };
            if !floor(surface.kind) || (!actor.sword && baseline(actor.row) - actor.y >= 15) {
                actor.x -= 4 * actor.facing();
                if actor.action == 4 {
                    actor.vx = 0;
                } else {
                    self.next_frame(actor, 45, events)?;
                }
            } else {
                actor.y = baseline(actor.row);
                if actor.vy >= 22 {
                    actor.x -= 5 * actor.facing();
                    return Ok(());
                }
                actor.vy = 0;
                if actor.sword && actor.facing() != crossing {
                    // Backing into a wall has a separate, silent recoil.
                    self.next_frame(actor, 65, events)?;
                    actor.x += actor.facing();
                    return Ok(());
                }
                let seq = if actor.sword {
                    64
                } else if matches!(actor.frame,24|25|40..=42|102..=106) {
                    46
                } else {
                    47
                };
                self.next_frame(actor, seq, events)?;
            }
            events.push(Event::Sound(5008));
            break;
        }
        Ok(())
    }

    fn guard_bump(
        &self,
        actor: &mut Actor,
        col: i16,
        bounds: Bounds,
        events: &mut Vec<Event>,
    ) -> Result<i16, String> {
        if actor.action != 1 || actor.hp == 0 || !actor.sword {
            return Ok(col);
        }
        // CODE 4, $1898. A guard checks the obstruction behind his
        // current stance, even when it was already there on the last step.
        let bars = |at| {
            let tile = self.tile(actor, at, actor.row);
            matches!(tile.kind, 4 | 7) && barrier(at, tile, bounds.height).is_some()
        };
        let wall = self.tile(actor, col, actor.row).kind == 20;
        let at = if wall || bars(col) {
            col
        } else if !actor.left && bars(col - 1) {
            col - 1
        } else {
            return Ok(col);
        };
        let x = 65 + 14 * at;
        let gap = if actor.left {
            x + if wall { 0 } else { 8 } - bounds.hit_right()
        } else {
            bounds.hit_left() - x - if wall { 13 } else { 15 }
        };
        if (-12..0).contains(&gap) {
            actor.x -= actor.facing() * gap;
            self.next_frame(actor, 65, events)?;
            return Ok(self.col(actor));
        }
        Ok(col)
    }

    fn closing_gate(
        &self,
        actor: &mut Actor,
        foot: i16,
        bounds: Bounds,
        previous: Bounds,
        events: &mut Vec<Event>,
    ) {
        if actor.action != 7 && !matches!(actor.frame, 15 | 108..=110) {
            return;
        }
        let col = if self.tile(actor, foot, actor.row).kind == 4 {
            foot
        } else {
            foot - 1
        };
        let gate = self.tile(actor, col, actor.row);
        if gate.kind == 4
            && let Some((left, right)) = barrier(col, gate, bounds.height)
            && [bounds, previous]
                .iter()
                .all(|b| b.hit_left() < right && b.hit_right() > left)
        {
            actor.x += if col.rem_euclid(10) < foot.rem_euclid(10) {
                5
            } else {
                -5
            };
            events.push(Event::Sound(5008));
        }
    }
}

fn barrier(column: i16, tile: Tile, height: i16) -> Option<(i16, i16)> {
    let x = 65 + 14 * column;
    match tile.kind {
        4 if i16::from(tile.modifier / 4) + 7 >= height => None,
        4 | 7 | 12 => Some((x + 10, x + 13)),
        13 => Some((x, x + 3)),
        18 if tile.modifier == 2 => Some((x - 1, x)),
        20 => Some((x, x + 13)),
        _ => None,
    }
}

fn spike_state(modifier: u8) -> u8 {
    match modifier {
        1..=4 => 2,
        128..=254 => 1,
        _ => 0,
    }
}

impl Physics {
    pub(crate) fn overlap(&self) -> Option<Bounds> {
        self.previous
    }

    pub fn advance(
        &mut self,
        world: &Terrain<'_>,
        actor: &mut Actor,
        grab: bool,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        self.advance_with_guard(world, actor, grab, None, events)
    }

    pub(crate) fn advance_with_guard(
        &mut self,
        world: &Terrain<'_>,
        actor: &mut Actor,
        grab: bool,
        guard: Option<&Actor>,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        let animations = &world.data.animations;
        actor.animate(animations, world.floating, events)?;
        actor.accelerate(world.floating);
        let bounds = actor.bounds(world.data, world.guard_bank);
        // CODE 3 computes the foot column before a landing, wall impact
        // or sword hit can advance the actor to a second pose.
        let mut col = world.col(actor);
        let supported = supported_pose(actor, animations);
        // The Mac keeps the pre-impact bounds for the wall check below.
        if guard.is_some_and(|foe| crate::combat::blocks_path(actor, foe)) {
            actor.y = baseline(actor.row);
            actor.vy = 0;
            world.next_frame(actor, 47, events)?;
        }
        if actor.role != Role::Prince {
            col = world.guard_bump(actor, col, bounds, events)?;
        } else if let Some(previous) = self.previous {
            if actor.action != 7 {
                world.bump(actor, bounds, previous, events)?;
            }
            // Turning keeps the intersection flags of the last pose.
            let current = if actor.action == 7 {
                Bounds {
                    height: bounds.height,
                    ..previous
                }
            } else {
                bounds
            };
            world.closing_gate(actor, col, current, previous, events);
        }
        if actor.action != 7 {
            self.previous = Some(bounds);
        }
        self.impact = Some((col, bounds));
        match actor.action {
            4 => {
                if actor.vy >= 31 && !self.screamed {
                    events.push(Event::Sound(5001));
                    self.screamed = true;
                }
                if actor.y >= baseline(actor.row) {
                    let landing = world.shift_out_of_wall(actor, col);
                    if floor(world.tile(actor, landing, actor.row).kind) {
                        world.land(actor, events)?;
                        self.screamed = false;
                    } else {
                        actor.row += 1;
                    }
                } else if grab {
                    world.catch(actor, events)?;
                }
            }
            3 if grab && (102..106).contains(&actor.frame) => world.catch(actor, events)?,
            2 | 3 | 6 => (),
            5 if actor.frame != 109 => (),
            _ if supported_pose(actor, animations) => {
                let standing = world.shift_out_of_wall(actor, col);
                if !floor(world.tile(actor, standing, actor.row).kind) {
                    world.start_fall(actor, events)?;
                }
            }
            _ => (),
        }
        self.contact = contact_at(actor, world, col, supported);
        let tile = world.ahead(actor, 0);
        if tile.kind == 2 && actor.hp > 0 && !actor.god {
            let state = spike_state(tile.modifier);
            if (state == 2 && matches!(actor.frame,7..=14|34..=39))
                || (state > 0 && matches!(actor.frame, 26 | 43))
            {
                world.impale(actor, world.col(actor), events)?;
            }
        }
        Ok(())
    }

    pub fn transition(&mut self, world: &Terrain<'_>, actor: &mut Actor) {
        let Some(room) = world.level.room(actor.room) else {
            return;
        };
        let bounds = actor.bounds(world.data, world.guard_bank);
        let y = i16::from(actor.y as u8);
        let top = if y >= 192 { y - 256 } else { y };
        let (next, dx, dy) = if !matches!(actor.action, 3..=5) && (-16..10).contains(&top) {
            (room.up, 0, 189)
        } else if y >= 211 {
            (room.down, 0, -189)
        } else if actor.action == 7 || matches!(actor.frame,135..=149|110..=119|150..=162|166..=168)
        {
            return;
        } else if actor.left && bounds.left <= 54 || !actor.left && bounds.right <= 57 {
            (room.left, 140, 0)
        } else if actor.left && bounds.left >= 198
            || !actor.left
                && bounds.right >= 201
                && !matches!(world.tile(actor, 9, actor.row).kind, 7 | 12)
        {
            (room.right, -140, 0)
        } else {
            return;
        };
        actor.room = next;
        if next == 0 {
            actor.y = y;
            return;
        }
        actor.x += dx;
        actor.y = (y + dy).rem_euclid(256);
        actor.row = ((actor.y + 60) / 63 % 4 - 1) as i8;
        if let Some(b) = self.previous.as_mut() {
            b.left += dx;
            b.right += dx;
        }
    }
}

fn supported_pose(actor: &Actor, animations: &Animations) -> bool {
    actor.pose(animations).is_some_and(|p| p.flags & 64 != 0)
}

pub fn contact(actor: &Actor, world: &Terrain<'_>) -> Option<Position> {
    contact_at(
        actor,
        world,
        world.col(actor),
        supported_pose(actor, &world.data.animations),
    )
}

fn contact_at(
    actor: &Actor,
    world: &Terrain<'_>,
    column: i16,
    supported: bool,
) -> Option<Position> {
    let above = matches!(actor.frame,87..=99|135..=140);
    let grounded = matches!(actor.action, 0 | 1 | 5 | 7);
    if above || grounded && actor.frame == 79 && world.tile(actor, column, actor.row - 1).kind == 11
    {
        return position(world.level, actor.room, column, actor.row - 1);
    }
    if grounded && supported {
        position(world.level, actor.room, column, actor.row)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dead_fighter_can_land_on_spikes_but_does_not_catch_those_behind() {
        let data = crate::data::fixture(&[185]);
        for (hp, tile, impaled) in [(0, 12, false), (0, 13, true), (1, 12, true)] {
            let mut level = data.levels[1].clone();
            let spikes = Position { room: 1, tile };
            *level.tile_mut(spikes).unwrap() = Tile {
                kind: 2,
                flags: 0,
                modifier: 1,
            };
            let world = Terrain {
                data: &data,
                level: &level,
                guard_bank: 1750,
                floating: false,
            };
            let mut actor = Actor::new(
                Role::Prince,
                spikes,
                false,
                hp,
                data.animations.start(7).unwrap(),
            );
            actor.x = 107;
            actor.frame = 106;
            actor.vy = 30;
            let mut events = Vec::new();
            world.land(&mut actor, &mut events).unwrap();
            assert_eq!(events.contains(&Event::Impaled(spikes)), impaled);
        }
    }

    #[test]
    fn a_landing_checks_the_column_under_the_falling_pose() {
        let data = crate::data::fixture(&[106, 107]);
        let world = Terrain {
            data: &data,
            level: &data.levels[1],
            guard_bank: 1750,
            floating: false,
        };
        let mut actor = Actor::new(
            Role::Prince,
            Position { room: 1, tile: 21 },
            true,
            3,
            data.animations.start(7).unwrap(),
        );
        actor.frame = 107;
        actor.action = 5;
        actor.x = 89;
        // The fall and landing put the foot two units apart, straddling
        // the edge of a plate in the palace.
        let fall = column(actor.x + 2);
        let landing = column(actor.x + 4);
        assert_eq!(contact_at(&actor, &world, fall, true).unwrap().tile, 21);
        assert_eq!(contact_at(&actor, &world, landing, true).unwrap().tile, 22);
        assert_eq!(contact_at(&actor, &world, landing, false), None);
    }

    #[test]
    fn backing_into_a_wall_recoils_silently_without_turning() {
        let data = crate::data::fixture(&[160]);
        let mut level = data.levels[1].clone();
        let pos = Position { room: 1, tile: 28 };
        *level.tile_mut(Position { tile: 29, ..pos }).unwrap() = WALL;
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 1750,
            floating: false,
        };
        let mut player = Actor::new(
            Role::Prince,
            pos,
            true,
            3,
            data.animations.start(7).unwrap(),
        );
        player.sword = true;
        player.action = 1;
        player.frame = 156;
        player.x = 186;
        let bounds = Bounds {
            left: 181,
            right: 197,
            height: 23,
            inset: 0,
        };
        let previous = Bounds {
            right: 191,
            ..bounds
        };
        let mut events = Vec::new();
        world
            .bump(&mut player, bounds, previous, &mut events)
            .unwrap();
        assert_eq!((player.frame, player.x, player.left), (160, 179, true));
        assert!(events.is_empty());
    }

    #[test]
    fn a_guard_recoils_from_a_closed_gate_but_can_back_under_a_raised_one() {
        let data = crate::data::fixture(&[160]);
        let pos = Position { room: 1, tile: 18 };
        for (height, frame, x) in [(0, 160, 173), (188, 158, 174)] {
            let mut level = data.levels[1].clone();
            *level.tile_mut(pos).unwrap() = Tile {
                kind: 4,
                flags: 0,
                modifier: height,
            };
            let world = Terrain {
                data: &data,
                level: &level,
                guard_bank: 1750,
                floating: false,
            };
            let mut guard =
                Actor::new(Role::Guard, pos, true, 3, data.animations.start(7).unwrap());
            guard.sword = true;
            guard.action = 1;
            guard.frame = 158;
            guard.x = 174;
            let bounds = Bounds {
                left: 174,
                right: 186,
                height: 29,
                inset: 0,
            };
            let mut events = Vec::new();
            world
                .guard_bump(&mut guard, 8, bounds, &mut events)
                .unwrap();
            assert_eq!((guard.frame, guard.x), (frame, x));
            assert!(events.is_empty());
        }
    }

    #[test]
    fn a_gate_pushes_a_standing_player_only_after_two_overlapping_poses() {
        let data = crate::data::fixture(&[15]);
        let mut level = data.levels[1].clone();
        let pos = Position { room: 1, tile: 1 };
        level.tile_mut(pos).unwrap().kind = 4;
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 1750,
            floating: false,
        };
        let mut actor = Actor::new(
            Role::Prince,
            pos,
            true,
            3,
            data.animations.start(7).unwrap(),
        );
        actor.frame = 15;
        actor.x = 88;
        let inside = Bounds {
            left: 88,
            right: 92,
            height: 24,
            inset: 0,
        };
        let outside = Bounds {
            left: 85,
            right: 89,
            ..inside
        };
        let mut events = Vec::new();
        world.closing_gate(&mut actor, 1, inside, outside, &mut events);
        assert_eq!(actor.x, 88);
        assert!(events.is_empty());
        world.closing_gate(&mut actor, 1, inside, inside, &mut events);
        assert_eq!(actor.x, 83);
        assert_eq!(events, [Event::Sound(5008)]);
        world.closing_gate(&mut actor, 2, inside, inside, &mut events);
        assert_eq!(actor.x, 88);
    }

    #[test]
    fn a_wall_corrects_the_falling_pose_even_if_recoil_has_moved_the_foot() {
        let data = crate::data::fixture(&[106]);
        let mut level = data.levels[1].clone();
        let pos = Position { room: 1, tile: 18 };
        *level.tile_mut(pos).unwrap() = WALL;
        *level.tile_mut(Position { tile: 19, ..pos }).unwrap() = WALL;
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 1750,
            floating: false,
        };
        let mut actor = Actor::new(
            Role::Prince,
            pos,
            false,
            3,
            data.animations.start(7).unwrap(),
        );
        actor.x = 171;
        assert_eq!(world.col(&actor), 7);
        world.shift_out_of_wall(&mut actor, 8);
        assert_eq!(actor.x, 172);
    }

    #[test]
    fn gate_clearance_depends_on_pose_height() {
        let gate = Tile {
            kind: 4,
            flags: 0,
            modifier: 80,
        };
        assert_eq!(barrier(3, gate, 27), None);
        assert_eq!(barrier(3, gate, 28), Some((117, 120)));
        assert_eq!(barrier(3, WALL, 28), Some((107, 120)));
    }
    #[test]
    fn spikes_have_separate_running_and_landing_windows() {
        assert_eq!([0, 1, 4, 5, 128, 255].map(spike_state), [0, 2, 2, 0, 1, 0]);
    }
}
