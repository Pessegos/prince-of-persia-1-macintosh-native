//! Deterministic gameplay. A call to step consumes one sample of the controls.
//! No window, audio device or wall clock is involved here.

use crate::{
    actor::{Actor, Event, Role, baseline},
    combat::Combat,
    control::{self, Controls, Input, State, column, position},
    data::{GameData, guard_bank},
    environment::{self, Environment},
    level::{Level, Position},
    mixer::STOP,
    physics::{self, Physics, Terrain},
    save::SaveGame,
    story::{Story, Transition},
    timing::Clock,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Playing,
    Dead,
    TimeUp,
    Complete,
    ReturnToTitle,
}

#[derive(Clone, Copy, Debug)]
enum Item {
    Sword,
    Potion(u8),
}

#[derive(Clone, Debug)]
pub struct Game {
    pub number: u8,
    pub level: Level,
    pub environment: Environment,
    pub combat: Combat,
    pub story: Story,
    pub player: Actor,
    pub clock: Clock,
    pub status: Status,
    pub has_sword: bool,
    pub flipped: bool,
    pub sounds: Vec<i16>,
    pub kills: u16,
    pub deaths: u16,
    pub player_hurt: bool,
    pub guard_hurt: bool,
    pub steps: u32,
    death_age: Option<u8>,
    retry_timer: Option<u16>,
    controls: Controls,
    physics: Physics,
    item: Option<Item>,
    opening_cue: u8,
    room_delay: u8,
    grab_delay: u8,
    pending_exit: bool,
    expired_steps: u8,
    pub(crate) entry_seed: u32,
    floating: u16,
    starting_hp: u8,
}

impl Game {
    pub fn new(data: &GameData) -> Result<Self, String> {
        Self::start(data, 1, 3, Clock::default())
    }

    pub fn start(data: &GameData, number: u8, hp: u8, clock: Clock) -> Result<Self, String> {
        Self::start_seeded(data, number, hp, clock, 0x1234_5678)
    }

    fn dispatch(
        data: &GameData,
        number: u8,
        hp: u8,
        clock: Clock,
        seed: u32,
        checkpoint: bool,
    ) -> Result<Self, String> {
        // The level dispatcher always selects a bottle before loading the
        // next room, including on an ordinary level change or a retry.
        let mut next = seed;
        environment::random_step(&mut next, 14);
        let mut game = Self::initialize(data, number, hp, clock, next, checkpoint)?;
        game.entry_seed = seed;
        Ok(game)
    }

    pub fn start_seeded(
        data: &GameData,
        number: u8,
        hp: u8,
        clock: Clock,
        seed: u32,
    ) -> Result<Self, String> {
        Self::initialize(data, number, hp, clock, seed, false)
    }

    fn initialize(
        data: &GameData,
        number: u8,
        hp: u8,
        clock: Clock,
        seed: u32,
        checkpoint: bool,
    ) -> Result<Self, String> {
        let mut level = data
            .levels
            .get(usize::from(number))
            .ok_or("Missing level")?
            .clone();
        let mut story = Story::new(number);
        if checkpoint {
            story.retry_checkpoint(hp, &mut level);
        }
        let environment = Environment::seeded(&mut level, number, seed);
        let combat = Combat::new(&level, number);
        let entrance = match number {
            1 => 7,
            13 => 84,
            _ => 5,
        };
        let mut player = Actor::new(
            Role::Prince,
            level.start,
            level.direction == 0,
            hp,
            data.animations.start(entrance)?,
        );
        player.animate(&data.animations, false, &mut Vec::new())?;
        if number == 7 && player.room == 17 {
            player.room = level.room(17).ok_or("Missing entrance")?.down;
            player.y -= 189;
            player.row = -1;
        }
        Ok(Self {
            number,
            level,
            environment,
            combat,
            story,
            player,
            clock,
            status: Status::Playing,
            has_sword: number != 1,
            flipped: false,
            sounds: Vec::new(),
            kills: 0,
            deaths: 0,
            player_hurt: false,
            guard_hurt: false,
            steps: 0,
            death_age: None,
            retry_timer: None,
            controls: Controls::default(),
            physics: Physics::default(),
            item: None,
            opening_cue: if number == 1 { 2 } else { 0 },
            room_delay: 2,
            grab_delay: 0,
            pending_exit: false,
            expired_steps: 0,
            entry_seed: seed,
            floating: 0,
            starting_hp: hp,
        })
    }

    pub(crate) fn replace(&mut self, mut next: Self) {
        next.environment.inherit_sounds(&self.environment);
        *self = next;
    }

    pub fn retry(&mut self, data: &GameData) -> Result<(), String> {
        let checkpoint = self.story.checkpoint;
        let stats = (self.kills, self.deaths);
        self.replace(Self::dispatch(
            data,
            self.number,
            checkpoint.unwrap_or(self.starting_hp),
            self.clock,
            self.environment.seed,
            checkpoint.is_some(),
        )?);
        (self.kills, self.deaths) = stats;
        Ok(())
    }

    /// Macintosh saves resume at the start of the level or at its checkpoint.
    pub fn snapshot(&self) -> SaveGame {
        SaveGame {
            level: self.number,
            hp: self.story.checkpoint.unwrap_or(self.starting_hp),
            checkpoint: self.story.checkpoint.is_some(),
            kills: self.kills,
            deaths: self.deaths,
            remaining: self.clock.steps(),
        }
    }

    pub fn restore(data: &GameData, save: SaveGame) -> Result<Self, String> {
        Self::restore_seeded(data, save, 0x1234_5678)
    }

    pub(crate) fn restore_seeded(
        data: &GameData,
        save: SaveGame,
        seed: u32,
    ) -> Result<Self, String> {
        save.encode()?;
        let mut game = Self::dispatch(
            data,
            save.level,
            save.hp,
            Clock::from_steps(save.remaining),
            seed,
            save.checkpoint,
        )?;
        game.kills = save.kills;
        game.deaths = save.deaths;
        Ok(game)
    }

    fn advance_level(&mut self, data: &GameData) -> Result<(), String> {
        self.clock.advance(self.number, true, self.story.frozen());
        if matches!(self.number, 14 | 15) {
            self.status = Status::Complete;
            return Ok(());
        }
        let health = self.player.hp;
        let stats = (self.kills, self.deaths);
        self.replace(Self::dispatch(
            data,
            self.number + 1,
            self.player.max_hp,
            self.clock,
            self.environment.seed,
            false,
        )?);
        (self.kills, self.deaths) = stats;
        if self.number == 13 {
            self.player.hp = health;
        }
        Ok(())
    }

    fn choose(
        &mut self,
        data: &GameData,
        input: Input,
        audio_busy: bool,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        let p = &mut self.player;
        if p.frame == 109 && self.opening_cue > 0 {
            if audio_busy {
                return Ok(());
            }
            if self.opening_cue == 2 {
                self.sounds.push(5025);
            }
            self.opening_cue -= 1;
            return Ok(());
        }
        let state = State {
            frame: p.frame,
            action: p.action,
            left: p.left,
            x: p.x,
            y: p.y,
            foot_x: p.foot(&data.animations),
            bounds: p.bounds(data, guard_bank(self.number)),
            row: p.row,
            room: p.room,
            sword: p.sword,
            exit_open: self.environment.exit_open,
            level: &self.level,
        };
        let selection = self.controls.decide(&state, input);
        if self.controls.attack_requested {
            self.combat.attack_requested();
        }
        p.x += self.controls.offset_x;
        p.left |= self.controls.face_left;
        if let Some(pos) = self.controls.pickup
            && let Some(tile) = self.level.tile_mut(pos)
        {
            self.item = Some(if tile.kind == 22 {
                Item::Sword
            } else {
                Item::Potion(tile.modifier >> 5)
            });
            tile.kind = 1;
            tile.modifier = 0;
        }
        if let Some(sequence) = selection {
            p.select(&data.animations, sequence)?;
            if self.controls.quick_parry {
                p.animate(&data.animations, false, events)?;
            }
            match sequence {
                55 | 89 => {
                    p.sword = true;
                    self.sounds.push(5019);
                }
                92 | 93 => {
                    if sequence == 93 {
                        self.story.sheathe();
                        self.combat.sheathe();
                    }
                    p.sword = false;
                }
                _ => (),
            }
        }
        Ok(())
    }

    fn consume(&mut self) {
        let player = &mut self.player;
        match self.item.take() {
            Some(Item::Sword) => {
                self.has_sword = true;
                self.sounds.push(5037);
            }
            Some(Item::Potion(1)) if player.hp < player.max_hp => {
                player.hp += 1;
                self.sounds.extend([STOP, 5033]);
            }
            Some(Item::Potion(2)) => {
                player.max_hp = (player.max_hp + 1).min(10);
                player.hp = player.max_hp;
                self.sounds.extend([STOP, 5030]);
            }
            Some(Item::Potion(3)) => {
                self.floating = 200;
                self.sounds.extend([STOP, 5039]);
            }
            Some(Item::Potion(4)) => self.flipped = !self.flipped,
            Some(Item::Potion(5)) => {
                let damage = if self.number == 15 {
                    player.max_hp.saturating_sub(1)
                } else {
                    1
                };
                player.hp = player.hp.saturating_sub(damage);
                self.sounds.extend([STOP, 5013]);
            }
            Some(Item::Potion(6)) => self
                .environment
                .press_plate(&mut self.level, crate::trial::EXIT_PLATE),
            _ => (),
        }
    }

    fn traps(&mut self, data: &GameData, events: &mut Vec<Event>) -> Result<(), String> {
        let p = &mut self.player;
        let bounds = p.bounds(data, guard_bank(self.number));
        for col in column(bounds.left)..=column(bounds.right) {
            for row in p.row..=2 {
                let Some(pos) = position(&self.level, p.room, col, row) else {
                    break;
                };
                let Some(tile) = self.level.tile(pos) else {
                    break;
                };
                if tile.kind == 2 {
                    self.environment
                        .spikes(&mut self.level, pos, &mut self.sounds);
                    if p.frame == 177 {
                        self.level.tile_mut(pos).unwrap().modifier = 255;
                    }
                }
                if tile.kind == 18
                    && tile.modifier & 127 == 2
                    && bounds.hit_left() < 65 + 14 * col
                    && bounds.hit_right() > 64 + 14 * col
                    && row == p.row
                    && pos.room == p.room
                {
                    self.level.tile_mut(pos).unwrap().modifier |= 128;
                    p.hp = 0;
                    p.x = 64 + col * 14 + p.facing() * 6;
                    p.y = baseline(p.row);
                    p.select(&data.animations, 54)?;
                    p.animate(&data.animations, false, events)?;
                    self.sounds.push(5046);
                    break;
                }
                if control::floor(tile.kind) || tile.kind == 20 {
                    break;
                }
            }
        }
        Ok(())
    }

    pub fn step(&mut self, data: &GameData, input: Input) -> Result<(), String> {
        self.step_with_audio(data, input, false)
    }

    pub(crate) fn reset_controls(&mut self) {
        self.controls = Controls::default();
    }

    pub fn show_retry_prompt(&self) -> bool {
        self.retry_timer
            .is_some_and(|t| t > 0 && (t >= 120 || t % 12 <= 3))
    }

    pub fn show_timeout(&self) -> bool {
        (1..=24).contains(&self.expired_steps)
    }

    fn after_death(
        &mut self,
        data: &GameData,
        pressed: bool,
        audio_busy: bool,
    ) -> Result<(), String> {
        self.environment
            .tick(&mut self.level, None, None, &mut self.sounds);
        let world = Terrain {
            data,
            level: &self.level,
            guard_bank: guard_bank(self.number),
            floating: false,
        };
        let mut events = Vec::new();
        let first = self.death_age.is_none();
        if first {
            self.environment.player_died();
        }
        self.combat.prepare_after_death(&world, &self.player, first);
        let age = self.death_age.get_or_insert(0);
        if first && self.number == 0 && self.player.sword {
            self.combat.sync(&mut self.environment);
            self.combat.demo_input(&world, &self.player);
            self.combat.sync(&mut self.environment);
        }
        // A fall out of the map has no floor on which to finish the
        // animation. CODE 3, $4bf8 sets the terminal pose directly.
        if self.player.y >= 211
            && self
                .level
                .room(self.player.room)
                .is_none_or(|r| r.down == 0)
        {
            self.player.frame = 185;
        }
        if !matches!(self.player.frame, 177 | 178 | 185) {
            if matches!(self.player.frame, 15 | 158 | 166 | 171) {
                self.player.select(&data.animations, 71)?;
            }
            self.physics
                .advance(&world, &mut self.player, false, &mut events)?;
            let room = self.player.room;
            self.physics.transition(&world, &mut self.player);
            if self.player.room != room {
                self.combat.enter(&world, &self.player)?;
            }
        } else if self.number != 0 {
            if *age < 7 {
                *age += 1;
                if *age == 7 {
                    self.sounds.push(if self.story.shadow().is_some() {
                        5032
                    } else if self.player.sword {
                        5028
                    } else {
                        5024
                    });
                }
            } else {
                // CODE 3, $4c72 and $040e. A key can interrupt the music.
                // The short lockout starts when the prompt actually appears.
                if !audio_busy && self.retry_timer.is_none() {
                    self.retry_timer = Some(432);
                    self.expired_steps = 0;
                }
                if self.retry_timer == Some(0) {
                    self.status = Status::ReturnToTitle;
                    return Ok(());
                }
                if pressed && self.retry_timer.is_none_or(|t| t < 420) {
                    self.retry(data)?;
                    self.sounds.push(STOP);
                    return Ok(());
                }
                if let Some(timer) = &mut self.retry_timer {
                    *timer -= 1;
                    if *timer < 120 && *timer % 12 == 3 {
                        self.sounds.push(5038);
                    }
                }
            }
        }
        self.combat.sync(&mut self.environment);
        self.combat.tick(&world, &mut self.player, &mut events)?;
        self.combat.sync(&mut self.environment);
        if let Some(pos) = physics::contact(&self.player, &world) {
            self.environment.hold_plate(&mut self.level, pos);
        }
        for event in events {
            if let Event::Sound(id) = event {
                self.sounds.push(id);
            }
        }
        // The campaign clock stops on death, but the message countdown
        // runs until the retry prompt replaces it or time runs out.
        if self.expired_steps != 0 {
            self.expired_steps = self.expired_steps.saturating_add(1);
            if self.expired_steps > 24 && self.number <= 12 {
                self.status = Status::TimeUp;
            }
        }
        Ok(())
    }

    pub fn step_with_audio(
        &mut self,
        data: &GameData,
        mut input: Input,
        audio_busy: bool,
    ) -> Result<(), String> {
        self.sounds.clear();
        self.player_hurt = false;
        self.guard_hurt = false;
        self.steps = self.steps.wrapping_add(1);
        if self.status == Status::Dead {
            return self.after_death(data, input != Input::default(), audio_busy);
        }
        if self.status != Status::Playing {
            return Ok(());
        }
        let hp = self.player.hp;
        let foe = self.combat.foe().map(|g| (g.room, g.hp));
        let mut events = Vec::new();
        self.environment
            .tick(&mut self.level, None, None, &mut self.sounds);
        self.combat.sync(&mut self.environment);
        if self.floating != 1 || !audio_busy {
            self.floating = self.floating.saturating_sub(1);
        }
        self.combat.exit_open = self.environment.exit_open;
        let world = Terrain {
            data,
            level: &self.level,
            guard_bank: guard_bank(self.number),
            floating: false,
        };
        let was_raised = self.combat.skeleton_raised;
        self.controls.opponent = self.combat.prepare(&world, &self.player, self.has_sword);
        if self.number == 0 && self.player.sword && self.kills == 0 {
            input = self.combat.demo_input(&world, &self.player);
        }
        if let Some(opponent) = self.story.opponent(&self.player) {
            self.controls.opponent = Some(opponent);
        }
        if !was_raised
            && self.combat.skeleton_raised
            && let Some(bones) = self.level.tile_mut(Position { room: 1, tile: 15 })
        {
            bones.kind = 1;
            bones.modifier = 0;
        }
        let p = &mut self.player;
        self.grab_delay = self.grab_delay.saturating_sub(1);
        if self.grab_delay > 0 && (87..=99).contains(&p.frame) {
            input.up = false;
        }
        if self.environment.hit_slabs(
            p.room,
            column(p.foot(&data.animations)),
            p.y,
            p.frame,
            p.action,
        ) {
            p.y = baseline(p.row);
            p.hp = p.hp.saturating_sub(1);
            if p.hp == 0 {
                p.select(&data.animations, 22)?;
            } else if p.frame != 109 {
                p.select(&data.animations, 52)?;
            }
        } else {
            self.choose(data, input, audio_busy, &mut events)?;
        }
        self.story.before(&self.player, &mut self.level);
        let world = Terrain {
            data,
            level: &self.level,
            guard_bank: guard_bank(self.number),
            floating: self.floating > 0,
        };
        let falling = matches!(self.player.action, 3 | 4);
        self.physics.advance_with_guard(
            &world,
            &mut self.player,
            input.shift,
            self.combat.blocker(),
            &mut events,
        )?;
        if falling && self.player.frame == 80 {
            self.grab_delay = 12;
        }
        let contact = self.physics.contact;
        let guard_world = Terrain {
            floating: false,
            ..world
        };
        self.combat
            .tick(&guard_world, &mut self.player, &mut events)?;
        self.combat.sync(&mut self.environment);
        if self.combat.lethal_hit {
            self.kills = self.kills.saturating_add(1);
        }
        let guard_contact = self.combat.floor_contact();
        if self.room_delay == 0 {
            let room = self.player.room;
            self.physics.transition(&world, &mut self.player);
            if self.player.room != room {
                self.combat.enter(&guard_world, &self.player)?;
                self.room_delay = 2;
            }
        } else {
            self.room_delay -= 1;
        }
        if self.combat.foe().is_some_and(|foe| foe.hp == 0)
            && let Some(pos) = guard_contact
        {
            self.environment.hold_plate(&mut self.level, pos);
        }
        for pos in [contact, guard_contact].into_iter().flatten() {
            self.environment
                .contact(&mut self.level, pos, &mut self.sounds);
        }
        self.traps(data, &mut events)?;
        let pos = Position {
            room: self.player.room,
            tile: self.player.row.clamp(0, 2) as u8 * 10,
        };
        self.environment.enter(&mut self.level, pos);
        for event in events {
            match event {
                Event::Sound(id) => self.sounds.push(id),
                Event::Noise => {}
                Event::UseItem => self.consume(),
                Event::Shake(room, row) => self.environment.shake(&mut self.level, room, row),
                Event::ExitMusic => match self.number {
                    4 => self.sounds.push(5032),
                    13 | 15 => (),
                    _ => self.sounds.push(5041),
                },
                Event::NextLevel => self.pending_exit = true,
            }
        }
        if self.pending_exit && !audio_busy {
            return self.advance_level(data);
        }
        match self.story.step(
            data,
            &mut self.player,
            &mut self.level,
            &mut self.environment,
            &mut self.combat,
            &mut self.sounds,
        )? {
            Transition::Next => {
                self.advance_level(data)?;
                self.sounds.push(STOP);
                return Ok(());
            }
            Transition::Complete => self.status = Status::Complete,
            Transition::Stay => (),
        }
        if self.player.frame == 167
            || self
                .combat
                .foe()
                .or(self.story.shadow())
                .is_some_and(|p| p.frame == 167)
        {
            self.sounds.push(5010);
        }
        self.player_hurt = self.player.hp < hp;
        self.guard_hurt = foe
            .zip(self.combat.foe())
            .is_some_and(|((room, hp), guard)| guard.room == room && guard.hp < hp);
        self.clock.advance(self.number, true, self.story.frozen());
        if self.clock.expired() && (1..=13).contains(&self.number) {
            self.expired_steps = self.expired_steps.saturating_add(1);
        }
        if self.expired_steps > 24 && self.number <= 12 {
            self.status = Status::TimeUp;
        } else if self.player.hp == 0 {
            self.status = Status::Dead;
            self.reset_controls();
            self.deaths = self.deaths.saturating_add(1);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture;

    #[test]
    fn a_parry_clangs_once_and_the_last_hit_precedes_the_victory_cue() {
        let data = fixture(&[102, 167, 102, 102]);
        let mut game = Game::new(&data).unwrap();
        game.step(&data, Input::default()).unwrap();
        assert_eq!(game.sounds, [5010]);
        game.combat.lethal_hit = true;
        game.step(&data, Input::default()).unwrap();
        assert_eq!(game.sounds, [5037]);
        game.step(&data, Input::default()).unwrap();
        assert!(game.sounds.is_empty());
    }

    #[test]
    fn remote_plate_opens_silently_without_cutting_off_the_current_sound() {
        let data = fixture(&[102]);
        let mut game = Game::new(&data).unwrap();
        let plate = crate::trial::EXIT_PLATE;
        game.level.tile_mut(plate).unwrap().kind = 15;
        game.item = Some(Item::Potion(6));
        game.consume();
        assert!(game.environment.pressed(plate));
        assert!(game.sounds.is_empty());
    }

    #[test]
    fn expiry_message_lasts_twenty_four_steps_before_the_cutscene() {
        let data = fixture(&[102; 40]);
        let mut game = Game::new(&data).unwrap();
        game.clock = Clock::from_steps(1);
        for _ in 0..24 {
            game.step(&data, Input::default()).unwrap();
            assert!(game.show_timeout());
            assert_eq!(game.status, Status::Playing);
        }
        game.step(&data, Input::default()).unwrap();
        assert!(!game.show_timeout());
        assert_eq!(game.status, Status::TimeUp);
    }

    #[test]
    fn the_stair_command_survives_the_final_notes_of_the_exit_cue() {
        let data = fixture(&[102, 0xf1, 0, 0, 0]);
        let mut game = Game::new(&data).unwrap();
        game.number = 15;
        for _ in 0..2 {
            game.step_with_audio(&data, Input::default(), true).unwrap();
            assert_eq!(game.status, Status::Playing);
        }
        game.step(&data, Input::default()).unwrap();
        assert_eq!(game.status, Status::Complete);
    }

    #[test]
    fn retry_and_opening_a_save_initialize_only_the_checkpoint_room() {
        let mut data = fixture(&[102, 103]);
        let mut level = data.levels[1].clone();
        let entrance = Position { room: 9, tile: 24 };
        let slab = Position { room: 7, tile: 4 };
        level.start = entrance;
        level.tile_mut(entrance).unwrap().kind = 16;
        level.tile_mut(Position { room: 9, tile: 27 }).unwrap().kind = 19;
        level.tile_mut(Position { room: 2, tile: 2 }).unwrap().kind = 19;
        level.tile_mut(slab).unwrap().kind = 11;
        data.levels.resize(4, level);

        let mut game = Game::start(&data, 3, 3, Clock::from_steps(1000)).unwrap();
        game.story.checkpoint = Some(5);
        game.deaths = 1;
        let save = game.snapshot();
        let seed = game.environment.seed;
        let mut expected = seed;
        environment::random_step(&mut expected, 14); // Dispatcher
        environment::random_step(&mut expected, 9); // One torch
        game.retry(&data).unwrap();
        let restored = Game::restore_seeded(&data, save, seed).unwrap();
        for mut resumed in [game, restored] {
            assert_eq!(resumed.snapshot(), save);
            assert_eq!(resumed.player.room, 2);
            assert_eq!((resumed.player.hp, resumed.player.max_hp), (5, 5));
            assert_eq!(resumed.level.tile(slab).unwrap().kind, 0);
            assert_eq!(resumed.level.tile(entrance).unwrap().modifier, 0);
            assert_eq!(resumed.environment.seed, expected);
            assert_eq!(resumed.steps, 0);
            resumed.step(&data, Input::default()).unwrap();
            assert_eq!(resumed.clock.steps(), 999);
            assert!(resumed.sounds.is_empty());
        }
    }

    #[test]
    fn falling_accelerates_and_retry_restores_the_original_room() {
        let data = fixture(&[0xf9, 3, 102, 0xf8, 2, 6, 0xf9, 4, 106, 106, 106]);
        let mut game = Game::new(&data).unwrap();
        let start = (game.player.x, game.player.y);
        let before = game.clock;
        game.step(&data, Input::default()).unwrap();
        assert_eq!((game.player.vx, game.player.vy), (2, 9));
        assert_eq!((game.player.x, game.player.y), (start.0 + 2, start.1 + 9));
        game.step(&data, Input::default()).unwrap();
        assert_eq!(game.player.y, start.1 + 9 + 12);
        let floor = Position { room: 1, tile: 12 };
        game.level.tile_mut(floor).unwrap().kind = 0;
        game.has_sword = true;
        game.player.hp = 0;
        game.status = Status::Dead;
        let clock = game.clock;
        assert_ne!(before, clock);
        game.retry(&data).unwrap();
        assert_eq!(game.status, Status::Playing);
        assert_eq!(game.player.hp, 3);
        assert_eq!((game.player.x, game.player.y), start);
        assert_eq!(game.level.tile(floor).unwrap().kind, 1);
        assert!(!game.has_sword);
        assert_eq!(game.clock, clock);
    }

    #[test]
    fn fall_speed_is_limited_by_the_feather_potion() {
        let data = fixture(&[0xf9, 3, 102, 0xf8, 0, 9, 0xf9, 4, 106, 106]);
        let mut game = Game::new(&data).unwrap();
        game.item = Some(Item::Potion(3));
        game.consume();
        game.step(&data, Input::default()).unwrap();
        assert_eq!(game.player.vy, 4);
        assert_eq!(game.player.y, 59);
    }

    #[test]
    fn a_held_key_interrupts_the_death_music_but_the_prompt_has_a_short_lockout() {
        let data = fixture(&[102]);
        let mut game = Game::new(&data).unwrap();
        game.status = Status::Dead;
        game.player.frame = 177;
        game.player.hp = 0;
        let key = Input {
            left: true,
            ..Input::default()
        };
        for i in 1..=7 {
            game.step(&data, key).unwrap();
            assert_eq!(game.sounds.contains(&5024), i == 7);
            assert_eq!(game.status, Status::Dead);
        }
        let mut held = game.clone();
        held.step_with_audio(&data, key, true).unwrap();
        assert_eq!(held.status, Status::Playing);
        assert_eq!(held.sounds, [STOP]);
        assert_eq!(held.clock, Clock::default());
        for _ in 0..15 {
            game.step_with_audio(&data, Input::default(), true).unwrap();
            assert!(!game.show_retry_prompt());
            assert_eq!(game.status, Status::Dead);
        }
        for _ in 0..13 {
            game.step(&data, key).unwrap();
            assert!(game.show_retry_prompt());
            assert_eq!(game.status, Status::Dead);
        }
        game.step(&data, key).unwrap();
        assert_eq!(game.status, Status::Playing);
        assert_eq!(game.clock, Clock::default());
    }

    #[test]
    fn retry_prompt_blinks_and_beeps_ten_times_before_returning_to_the_title() {
        let data = fixture(&[102]);
        let mut game = Game::new(&data).unwrap();
        game.status = Status::Dead;
        game.player.hp = 0;
        game.player.frame = 178;
        for _ in 0..7 {
            game.step(&data, Input::default()).unwrap();
        }
        let mut beeps = 0;
        for remaining in (0..432).rev() {
            game.step(&data, Input::default()).unwrap();
            assert_eq!(game.status, Status::Dead);
            if game.sounds.contains(&5038) {
                beeps += 1;
                assert!(game.show_retry_prompt());
            }
            match remaining {
                120 | 111 | 1 => assert!(game.show_retry_prompt()),
                119 | 112 | 0 => assert!(!game.show_retry_prompt()),
                _ => (),
            }
        }
        assert_eq!(beeps, 10);
        game.step(&data, Input::default()).unwrap();
        assert_eq!(game.status, Status::ReturnToTitle);
    }

    #[test]
    fn the_expiry_message_can_finish_during_the_death_music() {
        let data = fixture(&[102]);
        let mut game = Game::new(&data).unwrap();
        game.status = Status::Dead;
        game.player.hp = 0;
        game.player.frame = 185;
        game.clock = Clock::from_steps(0);
        game.expired_steps = 1;
        for _ in 0..23 {
            game.step_with_audio(&data, Input::default(), true).unwrap();
            assert_eq!(game.status, Status::Dead);
            assert!(game.show_timeout());
        }
        game.step_with_audio(&data, Input::default(), true).unwrap();
        assert_eq!(game.status, Status::TimeUp);
        assert!(!game.show_retry_prompt());
    }

    #[test]
    fn falling_out_of_the_last_room_reaches_the_retry_prompt() {
        let data = fixture(&[106]);
        let mut game = Game::new(&data).unwrap();
        game.status = Status::Dead;
        game.player.hp = 0;
        game.player.y = 215;
        for _ in 0..8 {
            game.step(&data, Input::default()).unwrap();
            assert_eq!(game.player.frame, 185);
        }
        assert!(game.show_retry_prompt());
    }
}
