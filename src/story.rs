//! One-off encounters use the same poses, movement and pressure plates as
//! ordinary play. The shadow has a separate sequence cursor from the Prince.
use crate::{
    actor::{Actor, Event, Role},
    combat::{Combat, Duel, distance},
    control::{Controls, Extras, Input, Opponent, State, column, edge_distance, position},
    data::{GameData, guard_bank},
    environment::Environment,
    level::{Level, Position},
    physics::{Terrain, contact},
};

const MIRROR: Position = Position { room: 4, tile: 4 };
const POTION: Position = Position { room: 24, tile: 3 };
const SWORD: Position = Position { room: 15, tile: 1 };

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transition {
    Stay,
    Next,
    Complete,
}

#[derive(Clone, Debug)]
pub struct Story {
    number: u8,
    room: u8,
    pub checkpoint: Option<u8>,
    shadow: Option<Duel>,
    active: bool,
    reflection: Option<Actor>,
    mirror_approach: Option<Actor>,
    cue_played: bool,
    script_tick: u16,
    mouse: Option<Actor>,
    mouse_delay: u8,
    sheathed: bool,
    reunion: i8,
    bridge: Vec<Position>,
    defeated: bool,
}

impl Story {
    pub fn new(number: u8) -> Self {
        Self {
            number,
            room: 0,
            checkpoint: None,
            shadow: None,
            active: false,
            reflection: None,
            mirror_approach: None,
            cue_played: false,
            script_tick: 0,
            mouse: None,
            mouse_delay: 1,
            sheathed: false,
            reunion: 0,
            bridge: Vec::new(),
            defeated: false,
        }
    }

    pub fn shadow(&self) -> Option<&Actor> {
        self.shadow_meter().filter(|s| self.active && s.y < 211)
    }

    /// The health display appears before the shadow drops into view.
    pub(crate) fn shadow_meter(&self) -> Option<&Actor> {
        self.shadow.as_ref().map(|duel| &duel.guard)
    }

    pub fn mouse(&self) -> Option<&Actor> {
        self.mouse.as_ref()
    }

    pub fn reflection(&self) -> Option<&Actor> {
        self.reflection.as_ref()
    }

    pub fn frozen(&self) -> bool {
        self.defeated
    }

    /// During the reunion alternate between the two costumes on each tick.
    pub fn merging(&self) -> bool {
        self.reunion > 0 && self.reunion % 2 == 0
    }

    pub(crate) fn reunited(&self) -> bool {
        self.reunion == 42
    }

    /// CODE 3, $5800 and $4d5c. Once the Prince dies the shadow takes
    /// one last step, then vanishes when its own health reaches zero.
    /// Keep the encounter for the death cue even after the sprite goes.
    pub(crate) fn after_death(
        &mut self,
        world: &Terrain<'_>,
        events: &mut Vec<Event>,
    ) -> Result<bool, String> {
        if self.number != 12 || !self.active {
            return Ok(false);
        }
        let Some(duel) = self.shadow.as_mut() else {
            return Ok(false);
        };
        let vanish = duel.guard.hp == 0;
        if !vanish {
            duel.physics
                .advance(world, &mut duel.guard, false, events)?;
            duel.guard.hp = 0;
        } else {
            self.active = false;
        }
        Ok(vanish)
    }

    pub fn sheathe(&mut self) {
        if self.number == 12 {
            self.sheathed = true;
            if let Some(shadow) = self.shadow.as_mut() {
                shadow.sheathe();
            }
        }
    }

    pub(crate) fn blocker(&self) -> Option<&Actor> {
        let duel = self.shadow.as_ref()?;
        (self.number == 12 && self.active && duel.visible()).then_some(&duel.guard)
    }

    pub(crate) fn attack_requested(&mut self) {
        if let Some(duel) = self.shadow.as_mut() {
            duel.attack_requested();
        }
    }

    pub fn opponent(&self, player: &Actor) -> Option<Opponent> {
        let duel = self.shadow.as_ref()?;
        // The Prince waits until the shadow has almost straightened up.
        // Testing visibility alone draws a frame early on the landing.
        if self.number != 12
            || !duel.visible()
            || duel.guard.room != player.room
            || duel.guard.action == 3
            || (107..=117).contains(&duel.guard.frame)
        {
            return None;
        }
        Some(Opponent {
            distance: distance(player, &duel.guard),
            frame: duel.guard.frame,
        })
    }

    /// CODE 3, $11dc. Change the start room before lighting its torches.
    /// Visiting the normal entrance first would advance the random stream.
    pub(crate) fn retry_checkpoint(&mut self, hp: u8, level: &mut Level) {
        self.checkpoint = Some(hp);
        level.start = Position { room: 2, tile: 6 };
        level.direction = -1;
        replace(level, Position { room: 7, tile: 4 }, 0);
    }

    pub fn before(&mut self, player: &Actor, level: &mut Level) {
        self.room = player.room;
        if player.sword {
            self.sheathed = false;
        }
        if self.number == 4 && player.room == 4 {
            self.mirror_approach = Some(player.clone());
        }
        // The original checks for the invisible bridge just before starting
        // a fall. Offer support to collision detection for this tick, then
        // reveal only the stone under a weight-bearing foot.
        if self.reunion < 0
            && player.row == 0
            && player.action != 4
            && matches!(player.room, 2 | 13 | 15)
        {
            for (room, range) in [(2, 0..10), (13, 6..10)] {
                for tile in range {
                    let pos = Position { room, tile };
                    if let Some(t) = level.tile_mut(pos).filter(|t| t.kind == 0) {
                        t.kind = 1;
                        self.bridge.push(pos);
                    }
                }
            }
        }
    }

    fn finish_bridge(&mut self, data: &GameData, player: &Actor, level: &mut Level) {
        let supported = player
            .pose(&data.animations)
            .is_some_and(|p| p.flags & 64 != 0);
        let foot = position(
            level,
            player.room,
            column(player.foot(&data.animations)),
            player.row,
        );
        for pos in self.bridge.drain(..) {
            if Some(pos) != foot || !supported {
                if let Some(tile) = level.tile_mut(pos) {
                    tile.kind = 0;
                }
            } else {
                replace(level, pos, 1);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        data: &GameData,
        player: &mut Actor,
        level: &mut Level,
        env: &mut Environment,
        combat: &mut Combat,
        sounds: &mut Vec<i16>,
    ) -> Result<Transition, String> {
        // A fall out of the room also counts as defeating the guard. The
        // actor may already be gone by the time the Prince changes rooms.
        if combat.defeated && self.number != 0 {
            if self.number == 13 {
                self.defeated = true;
                sounds.push(5043);
            } else {
                sounds.push(5037);
            }
        }
        let changed = self.room != player.room;
        if changed {
            self.shadow = None;
            self.mouse = None;
            self.script_tick = 0;
            self.sheathed = false;
        }
        match (self.number, self.room, player.room) {
            (3, 7, 2) => self.checkpoint = Some(player.max_hp),
            (4, 11, 4) if player.row == 0 && env.exit_open && !self.cue_played => {
                self.cue_played = true;
                sounds.push(5025);
            }
            (6, 1, 3) | (12, _, 23) => return Ok(Transition::Next),
            (12, 18, 19) => replace(level, SWORD, 1),
            (13, 3, 1) if !self.defeated => {
                sounds.push(5029);
                combat.jaffar_delay = 28;
            }
            (13, 1, 3) if self.defeated => {
                env.press_plate(level, Position { room: 24, tile: 0 });
            }
            (14, _, 5) => return Ok(Transition::Complete),
            _ => {}
        }
        self.room = player.room;
        if self.number == 8 && player.room == 16 && !changed && env.exit_open {
            self.move_mouse(data, level, env, sounds)?;
        }
        if self.number == 12 {
            self.finish_bridge(data, player, level);
            if self.reunion > 0 {
                self.reunion -= 1;
                match self.reunion {
                    5 => sounds.push(5041),
                    0 => self.reunion = -1,
                    _ => {}
                }
            }
        }
        if changed {
            let record = match (self.number, player.room) {
                (5, 24) if level.tile(POTION).is_some_and(|t| t.kind == 10) => Some(0x5670),
                (6, 1) => {
                    if !self.cue_played {
                        self.cue_played = true;
                        sounds.push(5025);
                    }
                    Some(0x5678)
                }
                (12, 15)
                    if self.reunion == 0 && level.tile(SWORD).is_some_and(|t| t.kind != 22) =>
                {
                    Some(0x5668)
                }
                _ => None,
            };
            if let Some(offset) = record {
                let pose = data.animations.table(offset, 7);
                let mut actor = Actor::new(
                    Role::Shadow,
                    Position {
                        room: player.room,
                        tile: 0,
                    },
                    pose[3] != 0,
                    4,
                    data.animations
                        .start(if self.number == 12 { 7 } else { 2 })?,
                );
                actor.frame = pose[0];
                actor.x = pose[1].into();
                actor.y = i16::from(pose[2] as i8);
                actor.row = pose[5] as i8;
                actor.action = pose[6];
                self.active = self.number != 12;
                let mut duel = Duel::shadow(actor);
                if self.number == 12 {
                    duel.observe(&terrain(data, level, self.number), player);
                }
                self.shadow = Some(duel);
                return Ok(Transition::Stay);
            }
        }
        if self.number == 12 && self.shadow_meter().is_some_and(|s| s.hp == 0) {
            // CODE 3, $5800. The shadow's fall is fatal on the following
            // step, after the Prince has had his last movement.
            player.hp = 0;
        } else if self.shadow.is_some() {
            self.move_shadow(data, player, level, env, combat, sounds)?;
        }
        if self.number == 4 {
            self.mirror(data, player, level, sounds);
        }
        Ok(Transition::Stay)
    }

    fn mirror(
        &mut self,
        data: &GameData,
        player: &mut Actor,
        level: &mut Level,
        sounds: &mut Vec<i16>,
    ) {
        self.reflection = None;
        if player.room != 4 || player.row != 0 || player.hp == 0 {
            return;
        }
        let Some(mirror) = level
            .tile_mut(MIRROR)
            .filter(|t| t.kind == 13 && t.modifier != 86)
        else {
            return;
        };
        let foot = player.foot(&data.animations);
        let crossed = player.left
            && (39..=43).contains(&player.frame)
            && player.bounds(data, guard_bank(4)).hit_left() < 124
            && self
                .mirror_approach
                .as_ref()
                .is_some_and(|p| p.bounds(data, guard_bank(4)).hit_left() >= 124);
        let edge = edge_distance(foot, player.left);
        if !crossed && (column(foot) != 4 || if player.left { edge } else { 14 - edge } < 2) {
            return;
        }
        let mut reflected = player.clone();
        reflected.role = Role::Shadow;
        reflected.left = !player.left;
        reflected.x = 2 * 123 - player.x;
        if crossed {
            mirror.modifier = 86;
            reflected.hp = reflected.max_hp;
            player.hp = 1;
            self.shadow = Some(Duel::shadow(reflected));
            self.active = true;
            sounds.push(5045);
        } else {
            self.reflection = Some(reflected);
        }
    }

    fn move_mouse(
        &mut self,
        data: &GameData,
        level: &mut Level,
        env: &mut Environment,
        sounds: &mut Vec<i16>,
    ) -> Result<(), String> {
        let anim = &data.animations;
        self.mouse_delay = self.mouse_delay.saturating_add(1);
        let mut events = Vec::new();
        if self.mouse_delay == 150 {
            let mut mouse = Actor::new(
                Role::Mouse,
                Position { room: 16, tile: 9 },
                true,
                1,
                anim.start(105)?,
            );
            mouse.x = 200;
            mouse.animate(anim, false, &mut events)?;
            self.mouse = Some(mouse);
        }
        let Some(mouse) = self.mouse.as_mut() else {
            return Ok(());
        };
        if mouse.action != 0 && mouse.x < 166 {
            mouse.select(anim, 107)?;
            mouse.animate(anim, false, &mut events)?;
        } else if mouse.action == 0 && mouse.x >= 200 {
            self.mouse = None;
            return Ok(());
        }
        mouse.animate(anim, false, &mut events)?;
        if let Some(pos) = contact(mouse, &terrain(data, level, 8)) {
            env.contact(level, pos, sounds);
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn move_shadow(
        &mut self,
        data: &GameData,
        player: &mut Actor,
        level: &mut Level,
        env: &mut Environment,
        combat: &mut Combat,
        sounds: &mut Vec<i16>,
    ) -> Result<(), String> {
        let Some(mut duel) = self.shadow.take() else {
            return Ok(());
        };
        let anim = &data.animations;
        let mut events = Vec::new();
        let mut input = Input::default();
        let mut choice = None;
        let mut controls = Controls::default();
        let mut decide = true;
        let world = terrain(data, level, self.number);
        match self.number {
            4 => {
                if duel.guard.x < 80 || duel.guard.x > 255 {
                    return Ok(());
                }
                input.right = true;
            }
            5 => {
                if self.script_tick == 0
                    && level
                        .tile(Position { room: 24, tile: 1 })
                        .is_none_or(|t| t.modifier < 92)
                {
                    self.shadow = Some(duel);
                    return Ok(());
                }
                if duel.guard.x < 15 {
                    return Ok(());
                }
                self.script_tick = self.script_tick.saturating_add(1);
                input = script_input(anim.table(0x5660, 32), self.script_tick, duel.guard.left);
            }
            6 => {
                if player.frame == 43 && player.x < 128 {
                    input.right = true;
                    input.shift = true;
                }
            }
            12 => {
                if !duel.guard.sword {
                    duel.advance_timers(player);
                }
                if !self.active && player.x < 150 {
                    self.active = true;
                    decide = false;
                } else if duel.guard.sword {
                    decide = false;
                    combat.sync(env);
                    choice = duel.fight(&world, player, combat, self.sheathed);
                    combat.sync(env);
                } else {
                    let dist = distance(&duel.guard, player);
                    if player.sword || !self.sheathed {
                        self.sheathed = false;
                        if duel.visible() && dist < 90 {
                            // CODE 3, $3f02 and CODE 4, $0394. On frame 15
                            // the shadow explicitly draws. An automatic draw
                            // while recovering from a turn has a shorter reach.
                            if !matches!(duel.guard.action, 4 | 5)
                                && (duel.guard.frame == 15
                                    || dist >= -10 && matches!(duel.guard.frame, 50..=52))
                            {
                                choice = Some(55);
                                decide = false;
                            }
                        } else if dist < 0 {
                            input.left = !duel.guard.left;
                            input.right = duel.guard.left;
                        }
                    } else if dist < 10 {
                        let hp = (player.max_hp + 1).min(10);
                        *player = duel.guard;
                        player.role = Role::Prince;
                        player.max_hp = hp;
                        player.hp = hp;
                        self.reunion = 42;
                        return Ok(());
                    } else if duel.visible() && matches!(player.frame, 3..=14 | 127..=132) {
                        input.left = duel.guard.left;
                        input.right = !duel.guard.left;
                    }
                }
            }
            _ => return Ok(()),
        }
        let shadow = &mut duel.guard;
        if decide {
            let state = State {
                frame: shadow.frame,
                action: shadow.action,
                left: shadow.left,
                x: shadow.x,
                y: shadow.y,
                foot_x: shadow.foot(anim),
                bounds: shadow.bounds(data, guard_bank(self.number)),
                row: shadow.row,
                room: shadow.room,
                sword: shadow.sword,
                armed: false,
                exit_open: env.exit_open,
                level,
                extras: Extras::default(),
            };
            choice = controls.decide(&state, input);
            shadow.x += controls.offset_x;
        }
        if let Some(seq) = choice {
            shadow.select(anim, seq)?;
            match seq {
                55 => shadow.sword = true,
                87 | 92 => shadow.sword = false,
                _ => {}
            }
        }
        if self.active {
            if (44..211).contains(&shadow.x) {
                duel.physics
                    .advance(&world, shadow, input.shift, &mut events)?;
            } else {
                shadow.animate(anim, false, &mut events)?;
            }
        }
        if self.number == 12 {
            if shadow.action == 4 && shadow.y >= 211 {
                shadow.hp = 0;
            }
            if shadow.row == player.row && player.hp > 0 && self.active {
                let hp = shadow.hp;
                duel.resolve(&world, player, &mut events)?;
                player.hp = player.hp.saturating_sub(hp.saturating_sub(duel.guard.hp));
                if duel.guard.hp == 0 {
                    player.hp = 0;
                }
            }
            duel.observe(&world, player);
        }
        let pressure = contact(&duel.guard, &world);
        if let Some(pos) = controls.pickup {
            replace(level, pos, 1);
            if let Some(tile) = level.tile_mut(pos) {
                tile.modifier = 0;
            }
        }
        if let Some(pos) = pressure {
            env.contact(level, pos, sounds);
        }
        for event in events {
            match event {
                Event::Sound(id) => sounds.push(id),
                Event::Shake(direction) => env.queue_shake(direction),
                Event::StartChompers(room, row) => env.start_chompers(level, room, row),
                _ => {}
            }
        }
        self.shadow = Some(duel);
        Ok(())
    }
}

fn terrain<'a>(data: &'a GameData, level: &'a Level, number: u8) -> Terrain<'a> {
    Terrain {
        data,
        level,
        guard_bank: guard_bank(number),
        floating: false,
    }
}

fn replace(level: &mut Level, pos: Position, kind: u8) {
    if let Some(tile) = level.tile_mut(pos) {
        tile.kind = kind;
        tile.flags = 0;
    }
}

// Level 5 stores time and relative control as pairs of big-endian words.
// The interpreter consumes the initial neutral entry on the first tick.
fn script_input(script: &[u8], tick: u16, left: bool) -> Input {
    let action = script
        .as_chunks::<4>()
        .0
        .iter()
        .take(usize::from(tick))
        .take_while(|r| u16::from_be_bytes([r[0], r[1]]) <= tick)
        .last()
        .map_or(0, |r| u16::from_be_bytes([r[2], r[3]]));
    Input {
        left: matches!(action, 1 | 5) && left || action == 2 && !left,
        right: matches!(action, 1 | 5) && !left || action == 2 && left,
        up: matches!(action, 3 | 5),
        down: action == 4,
        shift: action == 6,
        ..Input::default()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture;

    struct Scene {
        data: GameData,
        level: Level,
        player: Actor,
        story: Story,
        env: Environment,
        combat: Combat,
        sounds: Vec<i16>,
    }

    impl Scene {
        fn new(number: u8, room: u8) -> Self {
            let data = fixture(&[15]);
            let mut level = data.levels[1].clone();
            let player = Actor::new(
                Role::Prince,
                Position { room, tile: 4 },
                true,
                5,
                data.animations.start(7).unwrap(),
            );
            let mut story = Story::new(number);
            story.room = room;
            Self {
                combat: Combat::new(&level, number),
                env: Environment::new(&mut level, number),
                player,
                level,
                story,
                data,
                sounds: Vec::new(),
            }
        }

        fn enter(&mut self, room: u8) -> Transition {
            self.story.before(&self.player, &mut self.level);
            self.player.room = room;
            self.story
                .step(
                    &self.data,
                    &mut self.player,
                    &mut self.level,
                    &mut self.env,
                    &mut self.combat,
                    &mut self.sounds,
                )
                .unwrap()
        }
    }

    #[test]
    fn checkpoint_remembers_capacity_only_on_the_outward_crossing() {
        let mut scene = Scene::new(3, 2);
        scene.enter(7);
        assert_eq!(scene.story.checkpoint, None);
        scene.player.hp = 1;
        scene.enter(2);
        assert_eq!(scene.story.checkpoint, Some(5));
    }

    #[test]
    fn crossing_the_mirror_splits_the_current_pose_once() {
        let mut scene = Scene::new(4, 4);
        replace(&mut scene.level, MIRROR, 13);
        scene.player.x = 126;
        scene.player.frame = 40;
        scene.enter(4);
        assert_eq!(scene.story.reflection().unwrap().x, 120);
        scene.story.before(&scene.player, &mut scene.level);
        scene.player.frame = 41;
        scene.player.x = 118;
        scene.story.mirror(
            &scene.data,
            &mut scene.player,
            &mut scene.level,
            &mut scene.sounds,
        );
        let shadow = scene.story.shadow().unwrap();
        assert_eq!((shadow.frame, shadow.x, shadow.hp), (41, 128, 5));
        assert!(!shadow.left);
        assert_eq!(scene.player.hp, 1);
        assert!(scene.story.reflection().is_none());
        assert_eq!(scene.level.tile(MIRROR).unwrap().modifier, 86);
        assert_eq!(scene.sounds, [5045]);
    }

    #[test]
    fn scripted_directions_are_relative_and_changes_take_one_tick_each() {
        let script = [0, 0, 0, 0, 0, 1, 0, 1, 0, 5, 0, 2, 0, 8, 0, 6];
        assert_eq!(script_input(&script, 1, false), Input::default());
        assert!(script_input(&script, 2, false).right);
        assert!(script_input(&script, 4, true).left);
        assert!(script_input(&script, 5, true).right);
        assert!(script_input(&script, 8, true).shift);
    }

    #[test]
    fn special_exits_require_the_correct_level_and_room() {
        assert_eq!(Scene::new(6, 1).enter(3), Transition::Next);
        assert_eq!(Scene::new(6, 2).enter(3), Transition::Stay);
        assert_eq!(Scene::new(12, 13).enter(23), Transition::Next);
        assert_eq!(Scene::new(13, 13).enter(23), Transition::Stay);
        assert_eq!(Scene::new(14, 1).enter(5), Transition::Complete);
    }

    #[test]
    fn redrawing_while_the_shadow_is_busy_cancels_the_reunion() {
        let mut scene = Scene::new(12, 15);
        for tile in 0..10 {
            replace(&mut scene.level, Position { room: 15, tile }, 1);
        }
        scene.player.frame = 15;
        scene.player.x = 94;
        let mut shadow = scene.player.clone();
        shadow.role = Role::Shadow;
        shadow.left = false;
        shadow.x = 92;
        shadow.frame = 210;
        shadow.sword = true;
        let mut duel = Duel::shadow(shadow);
        let world = terrain(&scene.data, &scene.level, 12);
        duel.observe(&world, &scene.player);
        scene.story.shadow = Some(duel);
        assert!(scene.story.blocker().is_none());
        scene.story.active = true;
        let guard = scene.story.blocker().unwrap();
        assert!(crate::combat::blocks_path(&scene.player, guard));

        scene.story.sheathe();
        let duel = scene.story.shadow.as_mut().unwrap();
        assert_eq!(
            duel.fight(&world, &scene.player, &mut scene.combat, true),
            None
        );
        duel.guard.frame = 158;
        assert_eq!(
            duel.clone()
                .fight(&world, &scene.player, &mut scene.combat, true),
            Some(92)
        );
        scene.player.sword = true;
        scene.story.before(&scene.player, &mut scene.level);
        assert!(!scene.story.sheathed);
        let world = terrain(&scene.data, &scene.level, 12);
        let duel = scene.story.shadow.as_mut().unwrap();
        assert_eq!(
            duel.fight(&world, &scene.player, &mut scene.combat, false),
            None
        );
    }

    #[test]
    fn a_shadow_lost_in_the_shaft_takes_the_prince_with_it_one_step_later() {
        let mut scene = Scene::new(12, 15);
        let mut shadow = scene.player.clone();
        shadow.role = Role::Shadow;
        shadow.action = 4;
        shadow.frame = 106;
        shadow.row = 3;
        shadow.y = 201;
        shadow.vy = 30;
        scene.story.shadow = Some(Duel::shadow(shadow));
        scene.story.active = true;
        scene.enter(15);
        assert!(scene.story.shadow().is_none());
        assert_eq!(scene.player.hp, 5);
        scene.enter(15);
        assert_eq!(scene.player.hp, 0);
    }

    #[test]
    fn reflected_damage_leaves_the_shadow_visible_for_one_more_step() {
        let mut scene = Scene::new(12, 15);
        let mut shadow = scene.player.clone();
        shadow.role = Role::Shadow;
        shadow.action = 5;
        shadow.hp = 3;
        scene.story.shadow = Some(Duel::shadow(shadow));
        scene.story.active = true;
        let world = terrain(&scene.data, &scene.level, 12);
        let mut events = Vec::new();
        assert!(!scene.story.after_death(&world, &mut events).unwrap());
        assert_eq!(scene.story.shadow().unwrap().hp, 0);
        assert!(scene.story.after_death(&world, &mut events).unwrap());
        assert!(scene.story.shadow().is_none());
        assert!(scene.story.shadow_meter().is_some());
        assert!(!scene.story.after_death(&world, &mut events).unwrap());
    }

    #[test]
    fn the_reunion_restores_health_and_delays_the_bridge() {
        let mut scene = Scene::new(12, 15);
        scene.player.hp = 1;
        let mut shadow = scene.player.clone();
        shadow.role = Role::Shadow;
        shadow.left = false;
        shadow.x += 1;
        scene.story.shadow = Some(Duel::shadow(shadow));
        scene.story.active = true;
        scene.story.sheathe();
        scene.enter(15);
        assert!(scene.story.shadow().is_none());
        assert_eq!(scene.player.role, Role::Prince);
        assert_eq!((scene.player.hp, scene.player.max_hp), (6, 6));
        assert!(scene.story.merging());
        assert!(scene.story.reunited());
        for _ in 0..41 {
            scene.enter(2);
            assert!(!scene.story.reunited());
            assert!(scene.story.reunion > 0);
        }
        scene.enter(2);
        assert_eq!(scene.sounds, [5041]);
        scene.story.before(&scene.player, &mut scene.level);
        for (room, tile, kind) in [(2, 0, 1), (13, 6, 1), (13, 5, 0)] {
            assert_eq!(
                scene.level.tile(Position { room, tile }).unwrap().kind,
                kind
            );
        }
        scene
            .story
            .finish_bridge(&scene.data, &scene.player, &mut scene.level);
        // No weight-bearing pose was supplied by this fixture.
        assert_eq!(
            scene
                .level
                .tile(Position { room: 2, tile: 0 })
                .unwrap()
                .kind,
            0
        );
    }

    #[test]
    fn the_jaffar_encounter_delays_the_draw_and_unlocks_the_remote_plate() {
        let mut scene = Scene::new(13, 3);
        let plate = Position { room: 24, tile: 0 };
        replace(&mut scene.level, plate, 15);
        scene.enter(1);
        assert_eq!(scene.combat.jaffar_delay, 28);
        scene.enter(3);
        assert!(!scene.env.pressed(plate));
        scene.enter(1);
        scene.combat.defeated = true;
        scene.enter(1);
        assert!(scene.story.frozen());
        scene.combat.defeated = false;
        scene.enter(3);
        assert!(scene.env.pressed(plate));
        assert_eq!(scene.sounds, [5029, 5029, 5043]);
    }
}
