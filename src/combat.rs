//! One active opponent at a time. Sight is evaluated before the Prince moves.
//! Guard decisions use his new pose, then both attacks resolve together.

use crate::{
    actor::{Actor, Bounds, Event, Role, baseline},
    control::{Input, Opponent, column, edge_distance, floor, position},
    environment::{self, Environment},
    level::{Level, Position, ROOMS, Tile},
    physics::{Physics, Terrain},
    sequence::{Animations, Frame},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sight {
    Hidden,
    Obstructed,
    Clear,
}

#[derive(Clone, Copy, Debug)]
struct Spawn {
    x: i16,
    row: i8,
    left: bool,
    skill: usize,
    color: u8,
    role: Role,
    corpse: Option<u8>,
}

#[derive(Clone, Debug)]
pub(crate) struct Duel {
    pub(crate) guard: Actor,
    spawn: Spawn,
    pub(crate) physics: Physics,
    sight: Sight,
    recovery: u8,
    cautious: u8,
    parried: u8,
    player_col: Option<i16>,
    pursuing: bool,
    alerted: bool,
}

#[derive(Clone, Debug)]
pub struct Combat {
    number: u8,
    rooms: [Option<Spawn>; ROOMS],
    current: Option<Duel>,
    error: Option<String>,
    random: Random,
    pub exit_open: bool,
    pub skeleton_raised: bool,
    pub(crate) jaffar_delay: u8,
    pub(crate) lethal_hit: bool,
    pub(crate) defeated: bool,
    rising: bool,
    player_alive: bool,
    /// F3's Peaceful mode: the guard stays where he is, unseen and still,
    /// until it is turned off.
    pub(crate) peaceful: bool,
    /// God mode's K laid the level three bones to rest.
    skeleton_disabled: bool,
}

impl Combat {
    pub fn new(level: &Level, number: u8) -> Self {
        let rooms = std::array::from_fn(|i| {
            let guard = level.room(i as u8 + 1)?.guard?;
            Some(Spawn {
                x: 72 + 14 * i16::from(guard.tile % 10),
                row: (guard.tile / 10) as i8,
                left: guard.direction < 0,
                skill: if guard.skill < 12 {
                    usize::from(guard.skill)
                } else {
                    3
                },
                color: guard.color,
                role: Role::Guard,
                corpse: None,
            })
        });
        Self {
            number,
            rooms,
            current: None,
            error: None,
            random: Random(0x1234_5678),
            exit_open: false,
            skeleton_raised: false,
            jaffar_delay: 0,
            lethal_hit: false,
            defeated: false,
            rising: false,
            player_alive: false,
            peaceful: false,
            skeleton_disabled: false,
        }
    }

    /// The duel in play, none while Peaceful mode keeps it out of the game.
    fn active(&self) -> Option<&Duel> {
        self.current.as_ref().filter(|_| !self.peaceful)
    }

    pub fn foe(&self) -> Option<&Actor> {
        self.active().map(|duel| &duel.guard)
    }

    pub(crate) fn floor_contact(&self) -> Option<Position> {
        self.active()?.physics.contact
    }

    pub(crate) fn impact(&self) -> Option<(i16, Bounds)> {
        self.active()?.physics.impact
    }

    pub(crate) fn blocker(&self) -> Option<&Actor> {
        self.active()
            .filter(|duel| duel.visible())
            .map(|duel| &duel.guard)
    }

    /// God mode's K: the opponent in the Prince's room falls as from a
    /// last blow, and the level three bones there will not rise. Returns
    /// whether a guard was killed, which counts as a kill.
    pub(crate) fn smite(
        &mut self,
        world: &Terrain<'_>,
        player: &Actor,
        events: &mut Vec<Event>,
    ) -> Result<bool, String> {
        if self.number == 3 && player.room == 1 && !self.skeleton_raised {
            self.skeleton_disabled = true;
        }
        if self.peaceful {
            return Ok(false);
        }
        let Some(duel) = self.current.as_mut() else {
            return Ok(false);
        };
        let guard = &mut duel.guard;
        if guard.room != player.room || guard.hp == 0 {
            return Ok(false);
        }
        if guard.role == Role::Skeleton {
            // Bones cannot die by the sword: they fall apart and stay down.
            self.current = None;
            events.push(Event::Sound(5012));
            return Ok(false);
        }
        let anim = &world.data.animations;
        guard.hp = 0;
        guard.y = baseline(guard.row);
        guard.vy = 0;
        guard.select(anim, 85)?;
        events.push(Event::Sound(5012));
        guard.animate(anim, false, events)?;
        self.lethal_hit = guard.role == Role::Guard;
        Ok(self.lethal_hit)
    }

    pub fn colour(&self) -> u8 {
        self.current.as_ref().map_or(0, |duel| duel.spawn.color)
    }

    /// CODE 4, $0dca. A pending strike makes the guard hesitate even
    /// when the Prince cannot start a new animation this step.
    pub(crate) fn attack_requested(&mut self) {
        if let Some(duel) = self.current.as_mut() {
            duel.attack_requested();
        }
    }

    /// CODE 4, $0e08. Lowering the Prince's sword sets the same recovery
    /// counter as a successful hit. It starts counting down this step.
    pub(crate) fn sheathe(&mut self) {
        if let Some(duel) = self.current.as_mut() {
            duel.sheathe();
        }
    }

    /// Hand off the single random stream at the start and end of combat.
    pub(crate) fn sync(&mut self, environment: &mut Environment) {
        std::mem::swap(&mut self.random.0, &mut environment.seed);
    }

    /// In the title demonstration the Prince uses the guard's decision
    /// routine. Its choices are still fed through the Prince's controls.
    pub(crate) fn demo_input(&mut self, world: &Terrain<'_>, player: &Actor) -> Input {
        let Some(duel) = self.current.as_mut() else {
            return Input::default();
        };
        let mut driver = duel.clone();
        driver.guard = player.clone();
        driver.spawn.skill = 10;
        let sequence = driver.choose(world, &duel.guard, &mut self.random, false);
        duel.cautious = driver.cautious;
        // The opponent switches to the last skill slot once the Prince
        // has drawn his sword.
        duel.spawn.skill = 11;
        match sequence {
            Some(56 | 57) => {
                let left = player.left == (sequence == Some(56));
                Input {
                    left,
                    right: !left,
                    ..Input::default()
                }
            }
            Some(58 | 66) => Input {
                shift: true,
                ..Input::default()
            },
            Some(61 | 62) => Input {
                up: true,
                ..Input::default()
            },
            _ => Input::default(),
        }
    }

    pub(crate) fn enter(&mut self, world: &Terrain<'_>, player: &Actor) -> Result<(), String> {
        if self
            .current
            .as_ref()
            .is_some_and(|duel| duel.guard.room == player.room)
        {
            return Ok(());
        }
        let Some(slot) = usize::from(player.room)
            .checked_sub(1)
            .filter(|i| *i < ROOMS)
        else {
            return Ok(());
        };
        if let Some(mut duel) = self.current.take() {
            let guard = &mut duel.guard;
            let old = usize::from(guard.room) - 1;
            let links = world.level.room(guard.room).ok_or("Missing guard room")?;
            // A pursuing guard can follow across an edge, unless another
            // living guard already occupies the destination.
            if guard.hp > 0 && guard.sword && self.rooms[slot].is_none_or(|s| s.corpse.is_some()) {
                let shift = if links.left == player.room && guard.x < 91 {
                    Some((140, 0))
                } else if links.right == player.room && guard.x >= 165 {
                    Some((-140, 0))
                } else if links.up == player.room && guard.row < 0 {
                    Some((0, 3))
                } else if links.down == player.room && guard.row >= 3 {
                    Some((0, -3))
                } else {
                    None
                };
                if let Some((dx, rows)) = shift {
                    guard.x += dx;
                    guard.y += i16::from(rows) * 63;
                    guard.row += rows;
                    guard.room = player.room;
                    duel.physics = Physics::default();
                    duel.player_col = None;
                    self.rooms[slot] = None;
                    self.current = Some(duel);
                    return Ok(());
                }
            }
            if (0..3).contains(&guard.row) {
                self.rooms[old] = Some(Spawn {
                    x: guard.x,
                    row: guard.row,
                    left: guard.left,
                    corpse: (guard.hp == 0).then_some(match guard.frame {
                        177 => 51,
                        178 => 54,
                        _ => 22,
                    }),
                    ..duel.spawn
                });
            }
        }
        if self.number == 3
            && player.room == 1
            && self.exit_open
            && !self.skeleton_raised
            && !self.skeleton_disabled
            && !self.peaceful
            && matches!(column(player.foot(&world.data.animations)), 2 | 3)
            && world
                .level
                .tile(Position { room: 1, tile: 15 })
                .is_some_and(|t| t.kind == 21)
        {
            self.rooms[slot] = Some(Spawn {
                x: 142,
                row: 1,
                left: true,
                skill: 2,
                color: 0,
                role: Role::Skeleton,
                corpse: None,
            });
            self.skeleton_raised = true;
            self.rising = true;
        }
        if let Some(spawn) = self.rooms[slot].take() {
            let anim = &world.data.animations;
            let hp = anim
                .table(0x5688, 16)
                .get(usize::from(self.number))
                .copied()
                .unwrap_or(0)
                .saturating_add(anim.table(0x5694, 12)[spawn.skill]);
            let seq = spawn.corpse.unwrap_or(if self.rising {
                88
            } else if spawn.role == Role::Skeleton {
                63
            } else {
                77
            });
            let mut guard = Actor::new(
                spawn.role,
                Position {
                    room: player.room,
                    tile: spawn.row as u8 * 10,
                },
                spawn.left,
                hp,
                anim.start(seq)?,
            );
            guard.x = spawn.x;
            guard.sword = spawn.role == Role::Skeleton;
            guard.animate(anim, false, &mut Vec::new())?;
            // CODE 3, $3d16. The skeleton keeps its rising action
            // until the sequence itself switches it to sword control.
            if !self.rising {
                guard.action = 1;
            }
            if spawn.corpse.is_some() {
                // Death sequences may move during their first frame. The
                // stored position already includes the original movement.
                guard.x = spawn.x;
                guard.y = baseline(guard.row);
                guard.hp = 0;
            }
            self.current = Some(Duel {
                guard,
                spawn,
                physics: Physics::default(),
                sight: Sight::Hidden,
                recovery: 0,
                cautious: 0,
                parried: 0,
                player_col: None,
                // Falling in combat sets the pursuit flag (CODE 3, $499a).
                // The skeleton keeps it when it reappears one room below.
                pursuing: spawn.role == Role::Skeleton && player.room == 3,
                alerted: false,
            });
        }
        Ok(())
    }

    pub fn prepare(
        &mut self,
        world: &Terrain<'_>,
        player: &Actor,
        has_sword: bool,
    ) -> Option<Opponent> {
        self.player_alive = player.hp > 0;
        if let Err(error) = self.enter(world, player) {
            self.error = Some(error);
            return None;
        }
        if self.peaceful {
            return None;
        }
        let duel = self.current.as_mut()?;
        let guard = &duel.guard;
        // CODE 3, $1924 checks the alive flag before $4d5c notices
        // the guard's last injury. Both demo fighters can still roll.
        duel.sight = if player.hp > 0 && (guard.hp > 0 || self.lethal_hit) {
            duel.line_of_sight(world, player)
        } else {
            Sight::Hidden
        };
        // CODE 4, $0d24. A loose floor obstructs sight but still permits
        // footwork when the Prince is standing on it with his sword out.
        let loose = player.sword
            && tile(world, player, column(player.foot(&world.data.animations))).kind == 11;
        (has_sword && (duel.sight == Sight::Clear || loose)).then(|| Opponent {
            distance: distance(player, guard),
            frame: guard.frame,
        })
    }

    /// CODE 3 checks sight ($1924) before it notices the loss of the
    /// Prince's last hit point ($4cb8). Both fighters still make their
    /// decisions on this step, including the demo's computer player.
    pub(crate) fn prepare_after_death(&mut self, world: &Terrain<'_>, player: &Actor, first: bool) {
        self.player_alive = false;
        if let Some(duel) = self.current.as_mut() {
            duel.sight = if first && (duel.guard.hp > 0 || self.lethal_hit) {
                duel.line_of_sight(world, player)
            } else {
                Sight::Hidden
            };
        }
    }

    pub fn tick(
        &mut self,
        world: &Terrain<'_>,
        player: &mut Actor,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        self.tick_with_impact(world, player, None, events)
    }

    pub(crate) fn tick_with_impact(
        &mut self,
        world: &Terrain<'_>,
        player: &mut Actor,
        player_impact: Option<(i16, Bounds)>,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        self.jaffar_delay = self.jaffar_delay.saturating_sub(1);
        // The hit takes health now. The guard notices zero health at the
        // start of the next step, when the victory cue can replace the hit.
        self.defeated = std::mem::take(&mut self.lethal_hit);
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        if self.peaceful {
            return Ok(());
        }
        let Some(duel) = self.current.as_mut() else {
            return Ok(());
        };
        let alive = duel.guard.hp > 0;
        duel.player_col = player_impact.map(|(col, _)| col);
        duel.update_pursuit(events);
        if self.rising {
            events.push(Event::Sound(5044));
            self.rising = false;
        }
        if (duel.guard.hp > 0 || self.defeated)
            && (duel.guard.sword || self.jaffar_delay == 0)
            && let Some(seq) = duel.choose(world, player, &mut self.random, alerts_guard(events))
            && duel.guard.hp > 0
            && !matches!(duel.guard.action, 4 | 5)
        {
            duel.guard.select(&world.data.animations, seq)?;
        }
        let before_guard = events.len();
        duel.physics
            .advance(world, &mut duel.guard, false, events)?;
        duel.alerted |= alerts_guard(&events[before_guard..]);
        duel.update_pursuit(&events[before_guard..]);
        let guard = &mut duel.guard;
        if let Some((col, bounds)) = duel.physics.impact
            && let Some(pos) = guard_chomper(world.level, guard, col, bounds)
        {
            events.push(Event::Chomped(pos));
            if guard.frame != 178 && guard.room == pos.room {
                guard.x = 64 + 14 * i16::from(pos.tile % 10) + 7 * guard.facing();
                guard.y = baseline(guard.row);
                guard.hp = 0;
                events.push(Event::Sound(5046));
                guard.select(&world.data.animations, 54)?;
                guard.animate(&world.data.animations, false, events)?;
            }
        }
        if duel.guard.y >= 211 {
            if duel.guard.role == Role::Skeleton
                && world
                    .level
                    .room(duel.guard.room)
                    .is_some_and(|r| r.down == 3)
            {
                self.rooms[2] = Some(Spawn {
                    x: 133,
                    row: 1,
                    left: false,
                    ..duel.spawn
                });
            } else {
                // Falling out of view plays the cue immediately, without
                // adding a sword kill to the score.
                self.defeated = true;
            }
            self.current = None;
            return Ok(());
        }
        // CODE 3, $3b48 and $39ce. Traps can remove the last hit point
        // during movement. The fighters still resolve this step's blows.
        if alive
            && (self.player_alive || player.hp > 0)
            && player.room == duel.guard.room
            && player.row == duel.guard.row
            && !matches!(player.frame, 0 | 219..=228)
        {
            duel.resolve(world, player, events)?;
        }
        self.lethal_hit = alive && duel.guard.role == Role::Guard && duel.guard.hp == 0;
        Ok(())
    }
}

fn alerts_guard(events: &[Event]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::Noise | Event::Sound(5008 | 5016 | 5017 | 5023)))
}

/// CODE 3, $1832. Sight was established before either character moved.
/// The Prince's position and facing now include the current animation step.
pub(crate) fn blocks_path(player: &Actor, guard: &Actor) -> bool {
    !player.sword
        && guard.sword
        && guard.action < 2
        && player.left != guard.left
        && player.room == guard.room
        && (-15..=15).contains(&distance(player, guard))
}

pub(crate) fn distance(actor: &Actor, other: &Actor) -> i16 {
    let dx = (other.x - actor.x) * actor.facing();
    if dx >= 0 && actor.left != other.left {
        dx + 13
    } else {
        dx
    }
}

fn tile(world: &Terrain<'_>, actor: &Actor, col: i16) -> Tile {
    position(world.level, actor.room, col, actor.row)
        .and_then(|pos| world.level.tile(pos))
        .unwrap_or(Tile {
            kind: 20,
            flags: 0,
            modifier: 0,
        })
}

/// CODE 4, $1962. Unlike the Prince, a guard only checks these two
/// columns. The jaw is at the left edge of its tile.
fn guard_chomper(level: &Level, guard: &Actor, foot_col: i16, bounds: Bounds) -> Option<Position> {
    for col in [foot_col, foot_col + 1] {
        let Some(pos) = position(level, guard.room, col, guard.row) else {
            continue;
        };
        let jaw = 64 + 14 * i16::from(pos.tile % 10);
        if bounds.hit_left() <= jaw
            && bounds.hit_right() > jaw
            && level
                .tile(pos)
                .is_some_and(|t| t.kind == 18 && t.modifier & 127 == 2)
        {
            return Some(pos);
        }
    }
    None
}

// The Macintosh generator mixes the two words, multiplies, then folds the
// previous low word into the result. Comparisons use a roll from 0 to 255.
#[derive(Clone, Debug)]
struct Random(u32);
impl Random {
    fn roll(&mut self) -> u8 {
        environment::random_step(&mut self.0, 256)
    }
}

impl Duel {
    /// The shadow fights at skill 3, but enters the room and lowers his
    /// sword under the level script's control.
    pub(crate) fn shadow(guard: Actor) -> Self {
        Self {
            spawn: Spawn {
                x: guard.x,
                row: guard.row,
                left: guard.left,
                skill: 3,
                color: 0,
                role: Role::Shadow,
                corpse: None,
            },
            guard,
            physics: Physics::default(),
            sight: Sight::Hidden,
            recovery: 0,
            cautious: 0,
            parried: 0,
            player_col: None,
            pursuing: false,
            alerted: false,
        }
    }

    pub(crate) fn observe(&mut self, world: &Terrain<'_>, player: &Actor) {
        self.sight = if player.hp > 0 && self.guard.hp > 0 {
            self.line_of_sight(world, player)
        } else {
            Sight::Hidden
        };
    }

    fn line_of_sight(&self, world: &Terrain<'_>, player: &Actor) -> Sight {
        let guard = &self.guard;
        if player.row != guard.row
            || player.room != guard.room
            || matches!(player.frame, 0 | 219..=228)
        {
            return Sight::Hidden;
        }
        // CODE 3, $1952. A recoil changes the visible pose but sight still
        // uses the column recorded earlier in that movement step.
        let a = self
            .player_col
            .unwrap_or_else(|| column(player.foot(&world.data.animations)));
        let b = self.physics.impact.map_or_else(
            || column(guard.foot(&world.data.animations)),
            |(col, _)| col,
        );
        let mut result = Sight::Clear;
        for col in a.min(b)..=a.max(b) {
            let t = tile(world, guard, col);
            match t.kind {
                18 if col == a.min(b) => continue,
                4 if col == a.max(b) => continue,
                7 | 12 | 20 => return Sight::Hidden,
                11 | 18 => result = Sight::Obstructed,
                4 if t.modifier < 112 => result = Sight::Obstructed,
                k if !floor(k) => result = Sight::Obstructed,
                _ => {}
            }
        }
        result
    }

    pub(crate) fn visible(&self) -> bool {
        self.sight == Sight::Clear
    }

    // CODE 3, $4992 and $499a. Both ordinary falls and sword recoils
    // reach frame 102. Only a fall from a fighting pose starts pursuit.
    fn update_pursuit(&mut self, events: &[Event]) {
        for event in events {
            if let Event::Pursuit(pursuing) = event {
                self.pursuing = *pursuing;
            }
        }
    }

    pub(crate) fn sheathe(&mut self) {
        self.recovery = 9;
    }

    pub(crate) fn attack_requested(&mut self) {
        self.cautious = 15;
    }

    pub(crate) fn fight(
        &mut self,
        world: &Terrain<'_>,
        player: &Actor,
        combat: &mut Combat,
        sheathed: bool,
    ) -> Option<u8> {
        // CODE 4, $0d7c. The shadow has the Prince's sheathing pose
        // across a gap, and waits for the end of the ready animation.
        if self.sight != Sight::Clear || distance(&self.guard, player) >= 90 {
            self.advance_timers(player);
            return (self.guard.frame == 171).then_some(92);
        }
        // CODE 3, $3ec0. Redrawing cancels the invitation to merge,
        // but the shadow keeps the rest of the same recovery interval.
        if sheathed && self.recovery > 1 {
            self.advance_timers(player);
            if distance(&self.guard, player) < -4 && self.guard.action < 2 {
                return Some(60);
            }
            return matches!(self.guard.frame, 158 | 170 | 171).then_some(92);
        }
        self.choose(world, player, &mut combat.random, false)
    }

    fn chance(&self, anim: &Animations, offset: usize, rng: &mut Random) -> bool {
        anim.table(offset, 12)[self.spawn.skill] > rng.roll()
    }

    pub(crate) fn advance_timers(&mut self, player: &Actor) {
        self.recovery = self.recovery.saturating_sub(1);
        self.cautious = self.cautious.saturating_sub(1);
        self.parried = self.parried.saturating_sub(1);
        if matches!(player.frame, 151 | 162) {
            self.cautious = 14;
        }
    }

    fn choose(
        &mut self,
        world: &Terrain<'_>,
        player: &Actor,
        rng: &mut Random,
        noise: bool,
    ) -> Option<u8> {
        // The demonstration reads these same timers on the Prince's
        // turn. Only his opponent advances them.
        if self.guard.role != Role::Prince {
            self.advance_timers(player);
        }
        let anim = &world.data.animations;
        let guard = &mut self.guard;
        let dist = distance(guard, player);
        // CODE 3, $35e6. A skeleton raises its sword again on the very
        // next step, even while falling through a shaft.
        if guard.role == Role::Skeleton {
            guard.sword = true;
        }
        // CODE 3, $3634. An armed guard does not consume an alert. After
        // a fall, even his own landing can prompt a turn on the next step.
        self.alerted |= noise;
        if !guard.sword {
            if player.hp == 0 || guard.frame != 166 {
                return None;
            }
            if guard.row != player.row || !(-8..0).contains(&dist) {
                let noise = std::mem::take(&mut self.alerted);
                if dist < 0 {
                    return (noise && dist < -4).then_some(80);
                }
            }
            if self.sight != Sight::Hidden {
                guard.sword = true;
                return Some(90);
            }
            return None;
        }
        if guard.frame < 150 || guard.frame == 166 {
            return None;
        }
        let ready = matches!(guard.frame, 158 | 170 | 171);
        if self.sight == Sight::Hidden {
            // After knocking the Prince off a ledge the guard still
            // advances. He will follow down one storey onto solid ground,
            // but backs away from a deeper shaft or a dangerous landing.
            if self.pursuing {
                if matches!(player.action, 2 | 6) {
                    return None;
                }
                let col = column(guard.foot(anim)) + guard.facing();
                let ahead = tile(world, guard, col).kind;
                let safe = |kind| !matches!(kind, 4 | 7 | 12 | 13 | 18 | 20);
                let drop = player.row == guard.row + 1
                    && position(world.level, guard.room, col, guard.row + 1)
                        .and_then(|pos| world.level.tile(pos))
                        .is_some_and(|t| {
                            floor(t.kind) && safe(t.kind) && !matches!(t.kind, 2 | 11)
                        });
                self.pursuing = safe(ahead) && (floor(ahead) || drop);
                return ready.then_some(if self.pursuing { 56 } else { 57 });
            }
            if ready && guard.role != Role::Skeleton {
                guard.sword = false;
                return Some(87);
            }
            return None;
        }
        if dist < -4
            && (self.sight == Sight::Clear
                || tile(world, guard, column(guard.foot(anim))).kind == 11)
        {
            return Some(60);
        }
        if self.sight != Sight::Clear {
            return (guard.frame == 161).then_some(57);
        }
        if dist >= 12 && (102..118).contains(&player.frame) && player.action == 5 {
            return None;
        }
        if dist < 12 {
            if !ready {
                return (guard.frame == 161).then_some(57);
            }
            return Some(if guard.left == player.left { 57 } else { 56 });
        }
        if dist >= 35 {
            if self.recovery != 0 {
                return None;
            }
            if guard.left != player.left && matches!(player.frame,7..=14|34..=43) {
                let threshold = if player.frame < 15 { 40 } else { 50 };
                return (dist < threshold).then(|| attack(guard.frame)).flatten();
            }
            let col = column(guard.foot(anim));
            let safe = (1..=2).any(|n| floor(tile(world, guard, col + n * guard.facing()).kind));
            return ready.then_some(if safe { 56 } else { 57 });
        }
        if !player.sword {
            if self.recovery != 0 {
                return None;
            }
            return if dist < 29 {
                attack(guard.frame)
            } else {
                ready.then_some(56)
            };
        }
        let frame = guard.frame;
        if dist >= 29 {
            let advance =
                (self.spawn.skill == 0 || self.cautious == 0) && self.chance(anim, 0x56ac, rng);
            return (advance && ready).then_some(56);
        }
        let parry = matches!(player.frame, 152 | 153 | 162)
            && self.chance(anim, if self.parried > 0 { 0x56b8 } else { 0x56c4 }, rng);
        let counter = matches!(frame, 150 | 161);
        let strike = self.recovery == 0
            && !matches!(player.frame, 151 | 169)
            && self.chance(anim, if counter { 0x56d0 } else { 0x56dc }, rng);
        // Even an attack request during the recovery animation can make
        // the opponent reluctant to close the distance.
        if strike && self.guard.role == Role::Prince && self.guard.action < 2 {
            self.cautious = 15;
        }
        if strike && let Some(sequence) = attack(frame) {
            return Some(sequence);
        }
        if frame == 161 {
            return Some(57);
        }
        if parry && (ready || matches!(frame, 165 | 168)) && player.frame == 152 {
            return Some(62);
        }
        (parry && frame == 167).then_some(61)
    }
}

fn attack(frame: u8) -> Option<u8> {
    match frame {
        157 | 158 | 165 | 170 | 171 => Some(58),
        150 | 161 => Some(66),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Strike {
    None,
    Parry,
    Hit,
    Miss,
}

fn strike(attacker: &Actor, defender: &Actor) -> Strike {
    if !attacker.sword {
        return Strike::None;
    }
    contact(
        attacker.frame,
        defender.frame,
        defender.sword,
        distance(attacker, defender),
    )
}

fn contact(frame: u8, opponent: u8, armed: bool, distance: i16) -> Strike {
    if !matches!(frame, 153 | 154) {
        return Strike::None;
    }
    if (0..29).contains(&distance) && matches!(opponent, 150 | 161) {
        return Strike::Parry;
    }
    if frame == 153 {
        return Strike::None;
    }
    let minimum = if armed { 12 } else { 8 };
    if (minimum..29).contains(&distance) {
        Strike::Hit
    } else {
        Strike::Miss
    }
}

fn react(
    world: &Terrain<'_>,
    attacker: &mut Actor,
    defender: &mut Actor,
    events: &mut Vec<Event>,
) -> Result<Strike, String> {
    let outcome = strike(attacker, defender);
    match outcome {
        Strike::Parry => {
            defender.frame = 161;
            attacker.select(&world.data.animations, 69)?;
            attacker.animate(&world.data.animations, false, events)?;
        }
        Strike::Miss if defender.frame != 161 => events.push(Event::Sound(5011)),
        _ => {}
    }
    Ok(outcome)
}

fn hurt(
    world: &Terrain<'_>,
    actor: &mut Actor,
    pose: Option<Frame>,
    impact_col: Option<i16>,
    events: &mut Vec<Event>,
) -> Result<(), String> {
    let anim = &world.data.animations;
    if actor.god {
        // God mode: the blow still knocks the Prince back.
    } else if !actor.sword {
        actor.hp = 0;
    } else if actor.role != Role::Skeleton {
        actor.hp = actor.hp.saturating_sub(1);
    }
    let foot = actor.foot(anim);
    // At impact the Macintosh still has the guard's pose loaded when
    // measuring the distance to the edge, even if the Prince was hit.
    // CODE 3, $3a32 looks behind the victim using the column stored
    // before a bump or trap could change the current pose.
    let impact = pose.map_or(foot, |p| p.foot_x(actor.x, actor.left));
    let distance = edge_distance(impact, actor.left);
    let col = impact_col.unwrap_or_else(|| column(foot));
    let behind = tile(world, actor, col - actor.facing());
    let seq = if actor.hp == 0 && behind.kind == 0 && distance >= 4 {
        actor.x += (distance - 20) * actor.facing();
        actor.row += 1;
        81
    } else {
        actor.y = baseline(actor.row);
        actor.vy = 0;
        if actor.hp == 0 {
            if actor.role == Role::Guard && actor.left {
                if behind.kind == 4 {
                    actor.x = 65 + 14 * (col + 1) - 10;
                } else if tile(world, actor, col).kind == 4 {
                    actor.x = 65 + 14 * (col - 1) - 10;
                }
            }
            85
        } else {
            74
        }
    };
    actor.select(anim, seq)?;
    events.push(Event::Sound(if actor.role == Role::Prince {
        5013
    } else {
        5012
    }));
    actor.animate(anim, false, events)
}

impl Duel {
    pub(crate) fn resolve(
        &mut self,
        world: &Terrain<'_>,
        player: &mut Actor,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        let guard_hit = react(world, &mut self.guard, player, events)?;
        if guard_hit == Strike::Parry {
            self.parried = 4;
        }
        let player_hit = react(world, player, &mut self.guard, events)?;
        let pose = self.guard.pose(&world.data.animations);
        // The Prince's blow has priority when both would connect.
        if player_hit == Strike::Hit {
            hurt(
                world,
                &mut self.guard,
                pose,
                self.physics.impact.map(|(col, _)| col),
                events,
            )?;
            self.recovery = world.data.animations.table(0x56a0, 12)[self.spawn.skill];
        } else if guard_hit == Strike::Hit {
            hurt(world, player, pose, self.player_col, events)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chomper_does_not_cancel_a_strike_on_the_same_step() {
        let data = crate::data::fixture(&[179, 154]);
        let world = Terrain {
            data: &data,
            level: &data.levels[1],
            guard_bank: 1750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 14 };
        let mut player = Actor::new(Role::Prince, pos, false, 2, cursor);
        player.x = 128;
        player.frame = 133;
        let mut guard = Actor::new(Role::Guard, pos, true, 3, cursor);
        guard.animate(&data.animations, false, &mut vec![]).unwrap();
        guard.sword = true;
        guard.x = 141;
        guard.frame = 153;
        let mut combat = Combat::new(world.level, 4);
        combat.current = Some(Duel::shadow(guard));
        combat.prepare(&world, &player, true);
        player.x = 126;
        player.frame = 178;
        player.hp = 0;
        let mut events = vec![Event::Sound(5046)];
        combat.tick(&world, &mut player, &mut events).unwrap();
        assert_eq!((player.frame, player.hp), (179, 0));
        assert_eq!(events, [Event::Sound(5046), Event::Sound(5013)]);
    }

    #[test]
    fn a_fatal_strike_after_a_bump_uses_the_pre_impact_column() {
        let data = crate::data::fixture(&[102]);
        let mut level = data.levels[1].clone();
        level.tile_mut(Position { room: 1, tile: 17 }).unwrap().kind = 0;
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 3750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 16 };
        let mut player = Actor::new(Role::Prince, pos, true, 3, cursor);
        player.frame = 50;
        player.x = 141;
        assert_eq!(column(player.foot(&data.animations)), 5);
        hurt(&world, &mut player, None, Some(6), &mut vec![]).unwrap();
        assert_eq!((player.hp, player.row, player.x), (0, 2, 155));
    }

    #[test]
    fn god_mode_takes_the_blow_without_losing_life() {
        let data = crate::data::fixture(&[102]);
        let level = data.levels[1].clone();
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 3750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 16 };
        for sword in [false, true] {
            let mut player = Actor::new(Role::Prince, pos, true, 3, cursor);
            player.god = true;
            player.sword = sword;
            // The fixture has no recoil sequence; the life is taken first.
            let _ = hurt(&world, &mut player, None, None, &mut vec![]);
            assert_eq!(player.hp, 3);
        }
    }

    #[test]
    fn peaceful_mode_hides_the_guard_until_it_is_turned_off() {
        let data = crate::data::fixture(&[102]);
        let level = data.levels[1].clone();
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 3750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 16 };
        let mut player = Actor::new(Role::Prince, pos, true, 3, cursor);
        let guard = Actor::new(Role::Guard, pos, false, 3, cursor);
        let mut combat = Combat::new(world.level, 4);
        combat.current = Some(Duel::shadow(guard));
        combat.peaceful = true;
        assert!(combat.foe().is_none() && combat.blocker().is_none());
        assert!(combat.prepare(&world, &player, true).is_none());
        combat.tick(&world, &mut player, &mut vec![]).unwrap();
        assert_eq!(player.hp, 3);
        combat.peaceful = false;
        assert!(combat.foe().is_some());
    }

    #[test]
    fn a_recoil_can_leave_the_guard_looking_at_the_wall_for_one_step() {
        let data = crate::data::fixture(&[160]);
        let mut level = data.levels[1].clone();
        level.tile_mut(Position { room: 1, tile: 19 }).unwrap().kind = 20;
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 1750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 18 };
        let mut player = Actor::new(Role::Prince, pos, true, 1, cursor);
        player.frame = 160;
        player.sword = true;
        player.x = 177;
        let guard = Actor::new(Role::Guard, pos, false, 3, cursor);
        let mut duel = Duel::shadow(guard);
        duel.player_col = Some(9);
        assert_eq!(duel.line_of_sight(&world, &player), Sight::Hidden);
        duel.player_col = Some(8);
        assert_eq!(duel.line_of_sight(&world, &player), Sight::Clear);
    }

    #[test]
    fn the_skeleton_keeps_its_rising_action() {
        let data = crate::data::fixture(&[0xf9, 5, 166]);
        let mut level = data.levels[1].clone();
        level.tile_mut(Position { room: 1, tile: 15 }).unwrap().kind = 21;
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 2750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 12 };
        let player = Actor::new(Role::Prince, pos, false, 3, cursor);
        let mut combat = Combat::new(&level, 3);
        combat.exit_open = true;
        combat.enter(&world, &player).unwrap();
        let guard = combat.foe().unwrap();
        assert_eq!((guard.role, guard.action), (Role::Skeleton, 5));
    }

    #[test]
    fn successive_room_and_guard_choices_consume_one_stream() {
        let data = crate::data::fixture(&[15]);
        let mut level = data.levels[1].clone();
        let mut environment = Environment::new(&mut level, 1);
        let mut combat = Combat::new(&level, 1);
        let mut expected = environment.seed;
        environment::random_step(&mut expected, 3);
        environment::random_step(&mut environment.seed, 3);
        combat.sync(&mut environment);
        assert_eq!(
            combat.random.roll(),
            environment::random_step(&mut expected, 256)
        );
        combat.sync(&mut environment);
        assert_eq!(environment.seed, expected);
    }

    #[test]
    fn a_guard_can_be_caught_by_the_next_chomper_while_retreating() {
        let data = crate::data::fixture(&[15]);
        let mut level = data.levels[1].clone();
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 7 };
        let guard = Actor::new(Role::Guard, pos, true, 4, cursor);
        let bounds = Bounds {
            left: 151,
            right: 163,
            ..Bounds::default()
        };
        level.tile_mut(pos).unwrap().kind = 18;
        for phase in [2, 130] {
            level.tile_mut(pos).unwrap().modifier = phase;
            assert_eq!(guard_chomper(&level, &guard, 6, bounds), Some(pos));
            assert_eq!(guard_chomper(&level, &guard, 7, bounds), Some(pos));
            assert_eq!(guard_chomper(&level, &guard, 8, bounds), None);
            assert_eq!(
                guard_chomper(
                    &level,
                    &guard,
                    7,
                    Bounds {
                        right: 162,
                        ..bounds
                    }
                ),
                None
            );
            assert_eq!(
                guard_chomper(
                    &level,
                    &guard,
                    7,
                    Bounds {
                        left: 163,
                        ..bounds
                    }
                ),
                None
            );
        }
        level.tile_mut(pos).unwrap().modifier = 3;
        assert_eq!(guard_chomper(&level, &guard, 7, bounds), None);
    }

    #[test]
    fn a_loose_slab_at_the_princes_feet_allows_sword_controls() {
        let data = crate::data::fixture(&[15]);
        let mut level = data.levels[1].clone();
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 12 };
        let mut player = Actor::new(Role::Prince, pos, false, 3, cursor);
        player.frame = 158;
        let guard = Actor::new(Role::Guard, Position { room: 1, tile: 14 }, true, 3, cursor);
        let mut combat = Combat::new(&level, 6);
        combat.current = Some(Duel::shadow(guard));
        level.tile_mut(pos).unwrap().kind = 11;
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 1750,
            floating: false,
        };
        assert!(combat.prepare(&world, &player, true).is_none());
        player.sword = true;
        assert!(combat.prepare(&world, &player, true).is_some());
        assert!(combat.blocker().is_none());
    }

    #[test]
    fn lowering_the_sword_gives_the_prince_eight_steps_before_the_guard_can_strike() {
        let data = crate::data::fixture(&[15]);
        let world = Terrain {
            data: &data,
            level: &data.levels[1],
            guard_bank: 1750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 12 };
        let mut player = Actor::new(Role::Prince, pos, true, 3, cursor);
        player.x = 106;
        player.frame = 15;
        let mut guard = Actor::new(Role::Guard, pos, false, 1, cursor);
        guard.sword = true;
        guard.x = 95;
        guard.frame = 171;
        let mut combat = Combat::new(world.level, 2);
        combat.current = Some(Duel::shadow(guard));
        combat.sheathe();
        let duel = combat.current.as_mut().unwrap();
        duel.observe(&world, &player);
        for _ in 0..8 {
            assert_eq!(
                duel.choose(&world, &player, &mut combat.random, false),
                None
            );
        }
        assert_eq!(
            duel.choose(&world, &player, &mut combat.random, false),
            Some(58)
        );
    }

    #[test]
    fn both_demo_fighters_decide_once_after_the_last_guard_hit() {
        let data = crate::data::fixture(&[180]);
        let world = Terrain {
            data: &data,
            level: &data.levels[1],
            guard_bank: 1750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 12 };
        let mut player = Actor::new(Role::Prince, pos, true, 3, cursor);
        player.sword = true;
        player.x = 106;
        player.frame = 154;
        let mut guard = Actor::new(Role::Guard, pos, false, 0, cursor);
        guard.sword = true;
        guard.x = 95;
        guard.frame = 179;
        let mut combat = Combat::new(world.level, 0);
        combat.current = Some(Duel::shadow(guard));
        combat.lethal_hit = true;
        let mut expected = combat.random.clone();
        expected.roll();
        expected.roll();
        assert!(combat.prepare(&world, &player, true).is_some());
        combat.demo_input(&world, &player);
        player.frame = 155;
        combat.tick(&world, &mut player, &mut vec![]).unwrap();
        assert_eq!(combat.random.0, expected.0);
        assert_eq!(combat.foe().unwrap().frame, 180);
        assert!(combat.prepare(&world, &player, true).is_none());
    }

    #[test]
    fn the_guard_makes_one_last_decision_after_a_fatal_hit() {
        let data = crate::data::fixture(&[155, 156]);
        let world = Terrain {
            data: &data,
            level: &data.levels[1],
            guard_bank: 1750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 12 };
        let mut player = Actor::new(Role::Prince, pos, true, 0, cursor);
        player.sword = true;
        player.x = 106;
        player.frame = 179;
        let mut guard = Actor::new(Role::Guard, pos, false, 1, cursor);
        guard.sword = true;
        guard.x = 95;
        guard.frame = 154;
        let mut combat = Combat::new(world.level, 2);
        combat.current = Some(Duel::shadow(guard));
        let mut expected = combat.random.clone();
        expected.roll();
        for first in [true, false] {
            combat.prepare_after_death(&world, &player, first);
            player.frame += 1;
            combat.tick(&world, &mut player, &mut vec![]).unwrap();
            assert_eq!(combat.random.0, expected.0);
        }
    }

    #[test]
    fn a_guard_can_turn_to_a_noise_heard_before_sheathing() {
        let data = crate::data::fixture(&[15]);
        let world = Terrain {
            data: &data,
            level: &data.levels[1],
            guard_bank: 1750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let player = Actor::new(
            Role::Prince,
            Position { room: 1, tile: 25 },
            true,
            3,
            cursor,
        );
        let mut guard = Actor::new(Role::Guard, Position { room: 1, tile: 13 }, true, 4, cursor);
        guard.frame = 158;
        guard.sword = true;
        let mut duel = Duel::shadow(guard);
        assert_eq!(duel.choose(&world, &player, &mut Random(0), true), Some(87));
        duel.guard.frame = 166;
        assert_eq!(
            duel.choose(&world, &player, &mut Random(0), false),
            Some(80)
        );
        assert_eq!(duel.choose(&world, &player, &mut Random(0), false), None);
    }

    #[test]
    fn a_falling_skeleton_remains_armed_and_cannot_turn_through_a_gap() {
        let data = crate::data::fixture(&[15]);
        let mut level = data.levels[1].clone();
        let cursor = data.animations.start(7).unwrap();
        let mut player = Actor::new(
            Role::Prince,
            Position { room: 1, tile: 10 },
            true,
            3,
            cursor,
        );
        player.frame = 106;
        let mut skeleton = Actor::new(
            Role::Skeleton,
            Position { room: 1, tile: 15 },
            false,
            3,
            cursor,
        );
        skeleton.frame = 102;
        let mut duel = Duel::shadow(skeleton);
        level.tile_mut(Position { room: 1, tile: 12 }).unwrap().kind = 0;
        let world = Terrain {
            data: &data,
            level: &level,
            guard_bank: 2750,
            floating: false,
        };
        duel.observe(&world, &player);
        assert_eq!(duel.choose(&world, &player, &mut Random(0), false), None);
        assert!(duel.guard.sword);
        duel.guard.frame = 164;
        assert_eq!(duel.choose(&world, &player, &mut Random(0), false), None);
        player.x = 114;
        duel.observe(&world, &player);
        assert_eq!(
            duel.choose(&world, &player, &mut Random(0), false),
            Some(60)
        );
    }

    #[test]
    fn the_fallen_skeleton_advances_while_the_prince_climbs_down() {
        let data = crate::data::fixture(&[15]);
        let world = Terrain {
            data: &data,
            level: &data.levels[1],
            guard_bank: 2750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let mut player = Actor::new(Role::Prince, Position { room: 1, tile: 7 }, true, 3, cursor);
        player.frame = 138;
        player.action = 3;
        let mut skeleton = Actor::new(
            Role::Skeleton,
            Position { room: 1, tile: 14 },
            false,
            3,
            cursor,
        );
        skeleton.sword = true;
        skeleton.frame = 158;
        let mut duel = Duel::shadow(skeleton);
        duel.observe(&world, &player);
        assert_eq!(duel.choose(&world, &player, &mut Random(0), false), None);
        assert!(duel.guard.sword);
        duel.pursuing = true;
        assert_eq!(
            duel.choose(&world, &player, &mut Random(0), false),
            Some(56)
        );
    }

    #[test]
    fn a_fall_while_sheathing_does_not_start_pursuit() {
        let data = crate::data::fixture(&[15]);
        let world = Terrain {
            data: &data,
            level: &data.levels[1],
            guard_bank: 1750,
            floating: false,
        };
        let cursor = data.animations.start(7).unwrap();
        let mut player = Actor::new(
            Role::Prince,
            Position { room: 1, tile: 26 },
            true,
            2,
            cursor,
        );
        player.frame = 102;
        let mut guard = Actor::new(
            Role::Guard,
            Position { room: 1, tile: 13 },
            false,
            5,
            cursor,
        );
        guard.frame = 171;
        guard.sword = true;
        let mut duel = Duel::shadow(guard);
        duel.observe(&world, &player);
        duel.update_pursuit(&[Event::StartChompers(1, 2)]);
        assert_eq!(
            duel.choose(&world, &player, &mut Random(0), false),
            Some(87)
        );
        duel.guard.sword = true;
        duel.update_pursuit(&[Event::Pursuit(true)]);
        assert_eq!(
            duel.choose(&world, &player, &mut Random(0), false),
            Some(56)
        );
        duel.update_pursuit(&[Event::Pursuit(false)]);
        assert!(!duel.pursuing);
    }

    #[test]
    fn pursuit_after_a_fall_requires_a_safe_landing_one_row_below() {
        let data = crate::data::fixture(&[15]);
        let mut level = data.levels[1].clone();
        let cursor = data.animations.start(7).unwrap();
        let player = Actor::new(
            Role::Prince,
            Position { room: 1, tile: 15 },
            true,
            3,
            cursor,
        );
        let mut guard = Actor::new(Role::Guard, Position { room: 1, tile: 3 }, false, 3, cursor);
        guard.frame = 158;
        guard.sword = true;
        for (kind, sequence) in [(1, 56), (0, 57), (2, 57), (11, 57)] {
            let mut duel = Duel::shadow(guard.clone());
            duel.pursuing = true;
            level.tile_mut(Position { room: 1, tile: 14 }).unwrap().kind = kind;
            let world = Terrain {
                data: &data,
                level: &level,
                guard_bank: 1750,
                floating: false,
            };
            assert_eq!(
                duel.choose(&world, &player, &mut Random(0), false),
                Some(sequence)
            );
        }
    }

    #[test]
    fn a_closed_gate_obstructs_pursuit_but_a_wall_blocks_sight() {
        let data = crate::data::fixture(&[15]);
        let mut level = data.levels[1].clone();
        let cursor = data.animations.start(7).unwrap();
        let mut player = Actor::new(
            Role::Prince,
            Position { room: 1, tile: 12 },
            false,
            3,
            cursor,
        );
        let guard = Actor::new(Role::Guard, Position { room: 1, tile: 17 }, true, 3, cursor);
        player.frame = 15;
        for (kind, modifier, expected) in [
            (1, 0, Sight::Clear),
            (0, 0, Sight::Obstructed),
            (4, 111, Sight::Obstructed),
            (4, 112, Sight::Clear),
            (20, 0, Sight::Hidden),
        ] {
            let tile = level.tile_mut(Position { room: 1, tile: 15 }).unwrap();
            tile.kind = kind;
            tile.modifier = modifier;
            let world = Terrain {
                level: &level,
                data: &data,
                guard_bank: 1750,
                floating: false,
            };
            assert_eq!(
                Duel::shadow(guard.clone()).line_of_sight(&world, &player),
                expected
            );
        }
    }

    #[test]
    fn guard_positions_are_derived_from_the_tile_even_with_unused_x_bytes() {
        let mut bytes = [0; 2304];
        bytes[2112] = 1;
        bytes[2136..2160].fill(30);
        bytes[2138] = 23;
        bytes[2162] = 255;
        bytes[2186] = 255;
        bytes[2234] = 7;
        bytes[2282] = 2;
        let level = Level::parse(&bytes).unwrap();
        let combat = Combat::new(&level, 2);
        let spawn = combat.rooms[2].unwrap();
        assert_eq!((spawn.x, spawn.row, spawn.left), (114, 2, true));
        assert_eq!((spawn.skill, spawn.color), (7, 2));
        assert!(combat.rooms[0].is_none());
    }

    #[test]
    fn a_parry_can_land_one_tick_before_damage() {
        for pose in [150, 161] {
            assert_eq!(contact(152, pose, true, 18), Strike::None);
            assert_eq!(contact(153, pose, true, 18), Strike::Parry);
            assert_eq!(contact(154, pose, true, 18), Strike::Parry);
        }
        assert_eq!(contact(153, 171, true, 18), Strike::None);
        assert_eq!(contact(154, 171, true, 18), Strike::Hit);
        assert_eq!(contact(155, 171, true, 18), Strike::None);
    }

    #[test]
    fn an_armed_guard_stops_a_jump_at_the_inclusive_contact_limits() {
        let data = crate::data::fixture(&[15]);
        let cursor = data.animations.start(7).unwrap();
        let pos = Position { room: 1, tile: 5 };
        let mut player = Actor::new(Role::Prince, pos, false, 3, cursor);
        let mut guard = Actor::new(Role::Guard, pos, true, 3, cursor);
        guard.x = 142;
        guard.sword = true;
        guard.action = 1;
        for (x, blocked) in [(139, false), (140, true), (157, true), (158, false)] {
            player.x = x;
            assert_eq!(blocks_path(&player, &guard), blocked);
        }
        player.x = 140;
        guard.left = false;
        assert!(!blocks_path(&player, &guard));
        guard.left = true;
        guard.action = 2;
        assert!(!blocks_path(&player, &guard));
        guard.action = 1;
        player.sword = true;
        assert!(!blocks_path(&player, &guard));
        player.sword = false;
        guard.sword = false;
        assert!(!blocks_path(&player, &guard));
    }

    #[test]
    fn distance_window_depends_on_the_defenders_stance() {
        assert_eq!(contact(154, 15, false, 7), Strike::Miss);
        assert_eq!(contact(154, 15, false, 8), Strike::Hit);
        assert_eq!(contact(154, 171, true, 11), Strike::Miss);
        assert_eq!(contact(154, 171, true, 12), Strike::Hit);
        assert_eq!(contact(154, 171, true, 28), Strike::Hit);
        assert_eq!(contact(154, 171, true, 29), Strike::Miss);
        assert_eq!(contact(154, 150, true, -1), Strike::Miss);
    }

    #[test]
    fn deterministic_rolls_include_the_previous_low_word() {
        let mut rng = Random(0x1234_5678);
        let rolls: [u8; 5] = std::array::from_fn(|_| rng.roll());
        assert_eq!(rolls, [21, 54, 71, 11, 65]);
    }
}
