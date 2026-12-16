//! Deterministic gameplay. A call to step consumes one sample of the controls.
//! No window, audio device or wall clock is involved here.

use crate::{
    actor::{Actor, Event, Role, baseline},
    combat::Combat,
    control::{self, Controls, Input, State, column, position},
    data::{GameData, guard_bank},
    environment::Environment,
    level::{Level, Position},
    physics::{self, Physics, Terrain},
    story::{Story, Transition},
    timing::Clock,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Playing,
    Dead,
    TimeUp,
    Complete,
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
    controls: Controls,
    physics: Physics,
    item: Option<Item>,
    opening_cue: u8,
    room_delay: u8,
    floating: u16,
    starting_hp: u8,
}

impl Game {
    pub fn new(data: &GameData) -> Result<Self, String> {
        Self::start(data, 1, 3, Clock::default())
    }

    pub fn start(data: &GameData, number: u8, hp: u8, clock: Clock) -> Result<Self, String> {
        let mut level = data
            .levels
            .get(usize::from(number))
            .ok_or("Missing level")?
            .clone();
        let environment = Environment::new(&mut level, number);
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
            story: Story::new(number),
            player,
            clock,
            status: Status::Playing,
            has_sword: number != 1,
            flipped: false,
            sounds: Vec::new(),
            controls: Controls::default(),
            physics: Physics::default(),
            item: None,
            opening_cue: if number == 1 { 2 } else { 0 },
            room_delay: 2,
            floating: 0,
            starting_hp: hp,
        })
    }

    pub fn retry(&mut self, data: &GameData) -> Result<(), String> {
        let checkpoint = self.story.checkpoint;
        *self = Self::start(data, self.number, self.starting_hp, self.clock)?;
        if let Some(hp) = checkpoint {
            self.story.retry_checkpoint(
                hp,
                data,
                &mut self.player,
                &mut self.level,
                &mut self.environment,
            )?;
        }
        Ok(())
    }

    fn advance_level(&mut self, data: &GameData) -> Result<(), String> {
        if self.number == 14 {
            self.status = Status::Complete;
            return Ok(());
        }
        let health = self.player.hp;
        *self = Self::start(data, self.number + 1, self.player.max_hp, self.clock)?;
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
            row: p.row,
            room: p.room,
            sword: p.sword,
            exit_open: self.environment.exit_open,
            level: &self.level,
        };
        let selection = self.controls.decide(&state, input);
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
                self.sounds.push(5033);
            }
            Some(Item::Potion(2)) => {
                player.max_hp = (player.max_hp + 1).min(10);
                player.hp = player.max_hp;
                self.sounds.push(5030);
            }
            Some(Item::Potion(3)) => {
                self.floating = 200;
                self.sounds.push(5039);
            }
            Some(Item::Potion(4)) => self.flipped = !self.flipped,
            Some(Item::Potion(5)) => {
                player.hp = player.hp.saturating_sub(1);
                self.sounds.push(5013);
            }
            Some(Item::Potion(6)) => self.environment.contact(
                &mut self.level,
                Position { room: 8, tile: 0 },
                &mut self.sounds,
            ),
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

    pub fn step_with_audio(
        &mut self,
        data: &GameData,
        input: Input,
        audio_busy: bool,
    ) -> Result<(), String> {
        self.sounds.clear();
        if self.status == Status::Dead {
            self.environment
                .tick(&mut self.level, None, None, &mut self.sounds);
            return Ok(());
        }
        if self.status != Status::Playing {
            return Ok(());
        }
        let mut events = Vec::new();
        self.environment
            .tick(&mut self.level, None, None, &mut self.sounds);
        self.floating = self.floating.saturating_sub(1);
        self.combat.exit_open = self.environment.exit_open;
        let world = Terrain {
            data,
            level: &self.level,
            guard_bank: guard_bank(self.number),
            floating: false,
        };
        let was_raised = self.combat.skeleton_raised;
        self.controls.opponent = self.combat.prepare(&world, &self.player, self.has_sword);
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
        self.physics
            .advance(&world, &mut self.player, input.shift, &mut events)?;
        let contact = physics::contact(&self.player, &world);
        let guard_world = Terrain {
            floating: false,
            ..world
        };
        self.combat
            .tick(&guard_world, &mut self.player, &mut events)?;
        let guard_contact = self
            .combat
            .foe()
            .and_then(|guard| physics::contact(guard, &guard_world));
        if self.room_delay == 0 {
            let room = self.player.room;
            self.physics.transition(&world, &mut self.player);
            if self.player.room != room {
                self.room_delay = 2;
            }
        } else {
            self.room_delay -= 1;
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
                Event::UseItem => self.consume(),
                Event::Shake(room, row) => self.environment.shake(&mut self.level, room, row),
                Event::ExitMusic => match self.number {
                    4 => self.sounds.push(5032),
                    13 | 15 => (),
                    _ => self.sounds.push(5041),
                },
                Event::NextLevel => return self.advance_level(data),
            }
        }
        match self.story.step(
            data,
            &mut self.player,
            &mut self.level,
            &mut self.environment,
            &mut self.combat,
            &mut self.sounds,
        )? {
            Transition::Next => return self.advance_level(data),
            Transition::Complete => self.status = Status::Complete,
            Transition::Stay => (),
        }
        self.clock
            .advance(self.number, self.player.hp > 0, self.story.frozen());
        if self.player.hp == 0 {
            self.status = Status::Dead;
        } else if self.clock.expired() {
            self.status = Status::TimeUp;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture;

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
}
