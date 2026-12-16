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

    fn shift_out_of_wall(&self, actor: &mut Actor) {
        if self.ahead(actor, 0).kind == 20 {
            let d = self.edge(actor);
            let delta = if d < 8 && self.ahead(actor, 1).kind != 20 {
                d + 4
            } else {
                6 - d
            };
            actor.x += actor.facing() * delta;
        }
    }

    fn start_fall(&self, actor: &mut Actor, events: &mut Vec<Event>) -> Result<(), String> {
        actor.sword = false;
        actor.row += 1;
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
                    83
                } else {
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
            self.shift_out_of_wall(actor);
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
        if !floor(self.ahead(actor, 1).kind) && self.edge(actor) < 3 {
            actor.x -= 3 * actor.facing();
        }
        let spikes = if self.edge(actor) >= 12 && self.ahead(actor, -1).kind == 2 {
            self.ahead(actor, -1)
        } else {
            self.ahead(actor, 0)
        };
        if spikes.kind == 2 && spike_state(spikes.modifier) != 0 {
            return self.impale(actor, events);
        }
        let sequence =
            if actor.hp == 0 || actor.vy >= 33 || (actor.vy >= 22 && actor.role == Role::Guard) {
                actor.hp = 0;
                events.push(Event::Sound(5000));
                22
            } else if actor.vy >= 22 && actor.role != Role::Shadow {
                actor.hp -= 1;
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
                events.push(Event::Sound(5017));
                17
            };
        self.next_frame(actor, sequence, events)?;
        actor.vy = 0;
        Ok(())
    }

    fn impale(&self, actor: &mut Actor, events: &mut Vec<Event>) -> Result<(), String> {
        actor.x = 68 + 14 * self.col(actor) + 8 * actor.facing();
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
            let delta = if !actor.left && previous.hit_right() <= l && bounds.hit_right() > l {
                l - bounds.hit_right()
            } else if actor.left && previous.hit_left() >= r && bounds.hit_left() < r {
                r - bounds.hit_left()
            } else {
                continue;
            };
            if tile.kind == 13 && actor.left && (39..44).contains(&actor.frame) {
                continue;
            }
            actor.x += delta;
            let surface = if tile.kind == 20 || (actor.left && matches!(tile.kind, 7 | 12)) {
                self.tile(actor, col - actor.facing(), actor.row)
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
        let col = world.col(actor);
        self.impact = Some((col, bounds));
        let supported = supported_pose(actor, animations);
        // The Mac keeps the pre-impact bounds for the wall check below.
        if guard.is_some_and(|foe| crate::combat::blocks_path(actor, foe)) {
            actor.y = baseline(actor.row);
            actor.vy = 0;
            world.next_frame(actor, 47, events)?;
        }
        if actor.action != 7
            && let Some(previous) = self.previous.replace(bounds)
        {
            world.bump(actor, bounds, previous, events)?;
        }
        match actor.action {
            4 => {
                if actor.vy >= 31 && !self.screamed {
                    events.push(Event::Sound(5001));
                    self.screamed = true;
                }
                if actor.y >= baseline(actor.row) {
                    world.shift_out_of_wall(actor);
                    if floor(world.ahead(actor, 0).kind) {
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
                world.shift_out_of_wall(actor);
                if !floor(world.ahead(actor, 0).kind) {
                    world.start_fall(actor, events)?;
                }
            }
            _ => (),
        }
        self.contact = contact_at(actor, world, col, supported);
        let tile = world.ahead(actor, 0);
        if tile.kind == 2 && actor.hp > 0 {
            let state = spike_state(tile.modifier);
            if (state == 2 && matches!(actor.frame,7..=14|34..=39))
                || (state > 0 && matches!(actor.frame, 26 | 43))
            {
                world.impale(actor, events)?;
            }
        }
        Ok(())
    }

    pub fn transition(&mut self, world: &Terrain<'_>, actor: &mut Actor) {
        let Some(room) = world.level.room(actor.room) else {
            return;
        };
        let bounds = actor.bounds(world.data, world.guard_bank);
        let (next, dx, dy) = if !matches!(actor.action, 3..=5) && (-16..10).contains(&actor.y) {
            (room.up, 0, 189)
        } else if actor.y >= 211 {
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
        if next == 0 {
            actor.hp = 0;
            return;
        }
        actor.room = next;
        actor.x += dx;
        actor.y += dy;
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
