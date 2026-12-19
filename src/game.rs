//! Deterministic gameplay. A call to step consumes one sample of the controls.
//! No window, audio device or wall clock is involved here.

use crate::{
    actor::{Actor, Bounds, Event, Role, baseline},
    combat::Combat,
    control::{self, Controls, Extras, Input, State, column, position},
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

#[derive(Clone, Debug, Default)]
struct Flash {
    colour: usize,
    steps: u8,
}

impl Flash {
    fn start(&mut self, colour: usize, steps: u8) {
        *self = Self { colour, steps };
    }
}

/// F3's playtest switches, as in the PoP2 port. They last for the
/// session, through restarts, loads and level changes, and never touch
/// the demonstration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cheats {
    /// No guards: the level's opponents are hidden and still.
    pub peaceful: bool,
    /// Nothing takes the Prince's life.
    pub god: bool,
}

/// God mode's clock stops adding minutes here, as much as the Mac's
/// counter holds.
const MOST_MINUTES: u16 = 90;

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
    /// Port choices that change the controls, kept across levels.
    pub extras: Extras,
    cheats: Cheats,
    /// The last room the Prince stood in, for God mode's way back from a
    /// fall out of the level.
    last_room: u8,
    /// God mode's K waits for the next step, so its sound is heard.
    smite: bool,
    /// For each level, the room the Prince was in when it last began
    /// again: the F3 map's way back there.
    returns: [u8; 16],
    flash: Flash,
    death_age: Option<u8>,
    retry_timer: Option<u16>,
    controls: Controls,
    physics: Physics,
    item: Option<Item>,
    opening_cue: u8,
    room_delay: u8,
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

    pub(crate) fn dispatch(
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
            extras: Extras::default(),
            cheats: Cheats::default(),
            last_room: 0,
            smite: false,
            returns: [0; 16],
            flash: Flash::default(),
            death_age: None,
            retry_timer: None,
            controls: Controls::default(),
            physics: Physics::default(),
            item: None,
            opening_cue: if number == 1 { 2 } else { 0 },
            room_delay: 2,
            pending_exit: false,
            expired_steps: 0,
            entry_seed: seed,
            floating: 0,
            starting_hp: hp,
        })
    }

    pub(crate) fn replace(&mut self, mut next: Self) {
        next.environment.inherit_sounds(&self.environment);
        next.extras = self.extras;
        next.returns = self.returns;
        next.controls.hold_jump(self.controls.held_jump());
        next.set_cheats(self.cheats);
        *self = next;
    }

    pub fn cheats(&self) -> Cheats {
        self.cheats
    }

    /// Turn F3's switches on or off. They take effect at once.
    pub fn set_cheats(&mut self, cheats: Cheats) {
        self.cheats = cheats;
        self.sync_cheats();
    }

    /// A new Prince or a new level's guards take up the switches.
    fn sync_cheats(&mut self) {
        let playing = self.number != 0;
        self.combat.peaceful = self.cheats.peaceful && playing;
        self.player.god = self.cheats.god && playing;
    }

    /// The room to go back to on this level, if the Prince has been
    /// somewhere on it before it began again.
    pub fn return_room(&self, number: u8) -> Option<u8> {
        self.returns
            .get(usize::from(number))
            .copied()
            .filter(|&room| room != 0)
    }

    /// Remember where the Prince is, as a restart does.
    pub fn mark_return(&mut self) {
        let room = if self.player.room != 0 {
            self.player.room
        } else {
            self.last_room
        };
        if room != 0
            && self.number != 0
            && let Some(slot) = self.returns.get_mut(usize::from(self.number))
        {
            *slot = room;
        }
    }

    /// God mode's K: the opponent in the Prince's room falls on the next
    /// step.
    pub fn request_smite(&mut self) {
        self.smite = self.cheats.god && self.number != 0;
    }

    fn smite(&mut self, data: &GameData) -> Result<(), String> {
        if !self.cheats.god || self.number == 0 || self.status != Status::Playing {
            return Ok(());
        }
        let world = Terrain {
            data,
            level: &self.level,
            guard_bank: guard_bank(self.number),
            floating: false,
        };
        let mut events = Vec::new();
        if self.combat.smite(&world, &self.player, &mut events)? {
            self.kills = self.kills.saturating_add(1);
        }
        self.sounds
            .extend(events.into_iter().filter_map(|event| match event {
                Event::Sound(id) => Some(id),
                _ => None,
            }));
        Ok(())
    }

    /// God mode's + and -: a minute more or less on the clock, up to
    /// [`MOST_MINUTES`]. Taking one never ends the time by itself.
    pub fn add_minutes(&mut self, minutes: i16) -> bool {
        if !self.cheats.god || !(1..=15).contains(&self.number) || self.clock.expired() {
            return false;
        }
        let step = i32::from(crate::timing::STEPS_PER_MINUTE);
        let most = i32::from(MOST_MINUTES) * step;
        let now = i32::from(self.clock.steps());
        let next = (now + i32::from(minutes) * step).clamp(1, most.max(now));
        self.clock = Clock::from_steps(next as u16);
        next != now
    }

    /// God mode's Alt+Shift+T: heal one point, or when whole, one more
    /// point of life, up to ten.
    pub fn add_heart(&mut self) -> bool {
        let p = &mut self.player;
        if !self.cheats.god || self.number == 0 || p.hp == 0 || self.status != Status::Playing {
            return false;
        }
        if p.hp < p.max_hp {
            p.hp += 1;
        } else if p.max_hp < 10 {
            p.max_hp += 1;
            p.hp = p.max_hp;
        } else {
            return false;
        }
        true
    }

    pub(crate) fn skip_opening_cue(&mut self) {
        self.opening_cue = 0;
    }

    /// Show a room as the development map draws it: entered, with its
    /// guard at his post and the Prince out of the picture.
    pub(crate) fn overview(&mut self, data: &GameData, room: u8) -> Result<(), String> {
        self.player.room = room;
        self.environment
            .enter(&mut self.level, Position { room, tile: 30 });
        let world = Terrain {
            data,
            level: &self.level,
            guard_bank: guard_bank(self.number),
            floating: false,
        };
        self.combat.enter(&world, &self.player)
    }

    /// The development map begins the level in another room, with the
    /// Prince turning round on floor as he does at a level start. Each
    /// candidate is tried on a copy first. The best keeps him standing in
    /// that room, unhurt, for two seconds; the next best keeps him alive.
    pub(crate) fn place(&mut self, data: &GameData, room: u8) -> Result<(), String> {
        let mut best = None;
        for tile in crate::map::entries(&self.level, room) {
            let mut test = self.clone();
            // The trial judges the room itself, without God mode's help.
            test.cheats.god = false;
            test.put(data, Position { room, tile })?;
            let hp = test.player.hp;
            for _ in 0..24 {
                test.step(data, Input::default())?;
            }
            let p = &test.player;
            let rank = if test.status != Status::Playing || p.room != room {
                0
            } else if p.hp == hp && p.frame == 15 {
                2
            } else {
                1
            };
            if best.is_none_or(|(r, _)| rank > r) {
                best = Some((rank, tile));
            }
            if rank == 2 {
                break;
            }
        }
        let (_, tile) = best.ok_or("There is nowhere to stand")?;
        self.put(data, Position { room, tile })
    }

    fn put(&mut self, data: &GameData, pos: Position) -> Result<(), String> {
        let (hp, max_hp) = (self.player.hp, self.player.max_hp);
        let mut player = Actor::new(
            Role::Prince,
            pos,
            pos.tile % 10 < 5,
            max_hp,
            data.animations.start(5)?,
        );
        player.hp = hp;
        player.animate(&data.animations, false, &mut Vec::new())?;
        self.player = player;
        self.opening_cue = 0;
        self.environment.settle_start(&mut self.level);
        self.environment.enter(&mut self.level, pos);
        self.sync_cheats();
        Ok(())
    }

    pub fn retry(&mut self, data: &GameData) -> Result<(), String> {
        self.mark_return();
        let checkpoint = self.story.checkpoint;
        let opening_cue = self.opening_cue;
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
        // Restart preserves the opening cue's current phase, including
        // a restart while the music is still playing.
        self.opening_cue = opening_cue;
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

    /// Let the controls pick the Prince's next move. True if they did.
    fn choose(
        &mut self,
        data: &GameData,
        input: Input,
        audio_busy: bool,
        events: &mut Vec<Event>,
    ) -> Result<bool, String> {
        if self.player.frame == 109 && self.opening_cue > 0 {
            self.controls.buffer(input);
            if audio_busy {
                return Ok(false);
            }
            if self.opening_cue == 2 {
                self.sounds.push(5025);
            }
            self.opening_cue -= 1;
            return Ok(false);
        }
        let mut controls = std::mem::take(&mut self.controls);
        let selection = controls.decide(&self.state(data), input);
        self.controls = controls;
        let p = &mut self.player;
        if self.controls.hang_bump {
            events.push(Event::Sound(5008));
        }
        if self.controls.attack_requested {
            self.combat.attack_requested();
            self.story.attack_requested();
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
            tile.flags = 0;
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
        Ok(selection.is_some())
    }

    fn consume(&mut self) {
        let player = &mut self.player;
        match self.item.take() {
            Some(Item::Sword) => {
                self.has_sword = true;
                self.flash.start(11, 8);
                self.sounds.push(5037);
            }
            Some(Item::Potion(1)) if player.hp < player.max_hp => {
                player.hp += 1;
                self.flash.start(8, 2);
                self.sounds.extend([STOP, 5033]);
            }
            Some(Item::Potion(2)) => {
                player.max_hp = (player.max_hp + 1).min(10);
                player.hp = player.max_hp;
                self.flash.start(8, 4);
                self.sounds.extend([STOP, 5030]);
            }
            Some(Item::Potion(3)) => {
                self.floating = 200;
                self.flash.start(12, 3);
                self.sounds.extend([STOP, 5039]);
            }
            Some(Item::Potion(4)) => self.flipped = !self.flipped,
            Some(Item::Potion(5)) => {
                let damage = if player.god {
                    0
                } else if self.number == 15 {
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

    // Both actors can raise spikes. The Mac searches below their full
    // silhouettes, including the first floor across a room boundary.
    fn spikes(&mut self, room: u8, top: i8, bounds: Bounds) {
        let last = column(bounds.right);
        if last < 0 {
            return;
        }
        for col in column(bounds.left)..=last {
            for row in top..=3 {
                let Some(pos) = position(&self.level, room, col, row) else {
                    break;
                };
                let Some(tile) = self.level.tile(pos) else {
                    break;
                };
                if tile.kind == 2 {
                    self.environment
                        .spikes(&mut self.level, pos, &mut self.sounds);
                }
                if control::floor(tile.kind) || pos.room != room {
                    break;
                }
            }
        }
    }

    fn player_traps(&mut self, data: &GameData, events: &mut Vec<Event>) -> Result<(), String> {
        if let Some((_, bounds)) = self.physics.impact {
            let p = &mut self.player;
            let collision = self.physics.overlap().unwrap_or(bounds);
            for col in column(collision.hit_left())..=column(collision.hit_right()) + 1 {
                let jaw = 64 + 14 * col;
                if collision.hit_left() <= jaw
                    && collision.hit_right() > jaw
                    && !p.god
                    && let Some(pos) = position(&self.level, p.room, col, p.row)
                    && let Some(tile) = self.level.tile_mut(pos)
                    && tile.kind == 18
                    && tile.modifier & 127 == 2
                {
                    tile.modifier |= 128;
                    if p.room == pos.room && p.frame != 178 {
                        p.hp = 0;
                        p.x = jaw + p.facing() * 6;
                        p.y = baseline(p.row);
                        p.select(&data.animations, 54)?;
                        p.animate(&data.animations, false, events)?;
                        events.push(Event::Sound(5046));
                    }
                }
            }
            self.spikes(self.player.room, self.player.row, bounds);
        }
        Ok(())
    }

    pub fn step(&mut self, data: &GameData, input: Input) -> Result<(), String> {
        self.step_with_audio(data, input, false)
    }

    pub(crate) fn reset_controls(&mut self) {
        self.controls.reset();
    }

    /// The Prince stands still, or on guard, and a new key in `input` moves
    /// him, so with the prompt start the next step need not wait for its
    /// picture.
    pub fn ready_to_start(&self, data: &GameData, input: Input) -> bool {
        let p = &self.player;
        let rest = if p.sword {
            matches!(p.frame, 158 | 170 | 171)
        } else {
            p.frame == 15
        };
        self.number != 0
            && self.extras.prompt_start
            && self.status == Status::Playing
            && p.room != 0
            && p.hp > 0
            && rest
            && self.controls.fresh(input)
            && self.controls.starts(&self.state(data), input)
    }

    /// What the controls need to know to choose the Prince's next move.
    fn state<'a>(&'a self, data: &GameData) -> State<'a> {
        let p = &self.player;
        State {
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
            armed: self.has_sword,
            exit_open: self.environment.exit_open,
            level: &self.level,
            // The demonstration replays the Mac's own moves.
            extras: self.active_extras(),
        }
    }

    fn active_extras(&self) -> Extras {
        if self.number == 0 {
            Extras::default()
        } else {
            self.extras
        }
    }

    pub fn show_retry_prompt(&self) -> bool {
        self.retry_timer
            .is_some_and(|t| t > 0 && (t >= 120 || t % 12 <= 3))
    }

    /// Palette entry to display over the outgoing picture for one TickCount tick.
    pub fn flash_colour(&self) -> Option<usize> {
        (self.flash.steps != 0).then_some(self.flash.colour)
    }

    pub fn show_timeout(&self) -> bool {
        (1..=24).contains(&self.expired_steps)
    }

    fn after_death(
        &mut self,
        data: &GameData,
        pressed: bool,
        audio_busy: bool,
        time_up: bool,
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
        if self.player.room == 0
            || self.player.y >= 211
                && self
                    .level
                    .room(self.player.room)
                    .is_none_or(|r| r.down == 0)
        {
            self.player.frame = 185;
        }
        // CODE 4, $3182. A falling floor can dislodge the Prince from
        // spikes. The collision uses the column from before the impact.
        if self.player.frame == 177
            && let Some((col, _)) = self.physics.impact
        {
            let p = &mut self.player;
            if self
                .environment
                .hit_slabs(p.room, col, p.y, p.frame, p.action)
            {
                p.x -= 12 * p.facing();
                p.y = baseline(p.row);
                p.select(&data.animations, 22)?;
                p.animate(&data.animations, false, &mut events)?;
            }
        }
        if !matches!(self.player.frame, 177 | 178 | 185) {
            if matches!(self.player.frame, 15 | 158 | 166 | 171) {
                self.player.select(&data.animations, 71)?;
            }
            self.physics.advance_with_guard(
                &world,
                &mut self.player,
                false,
                self.combat.blocker(),
                &mut events,
            )?;
            let room = self.player.room;
            self.physics.transition(&world, &mut self.player);
            if self.player.room != room {
                self.combat.enter(&world, &self.player)?;
            }
        } else if self.number != 0 {
            if *age < 7 {
                *age += 1;
                if *age == 7 {
                    self.sounds.push(if self.story.shadow_meter().is_some() {
                        5032
                    } else if self.controls.engaged {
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
                    self.status = if self.clock.expired() && self.number <= 12 {
                        Status::TimeUp
                    } else {
                        Status::ReturnToTitle
                    };
                    return Ok(());
                }
                if time_up && self.retry_timer.is_none() {
                    self.status = Status::TimeUp;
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
        if self.story.after_death(&world, &mut events)? {
            self.flash.start(7, 5);
        }
        self.combat.sync(&mut self.environment);
        if let Some(pos) = physics::contact(&self.player, &world) {
            self.environment
                .hold_plate(&mut self.level, pos, &mut self.sounds);
        }
        self.environment
            .follow(&mut self.level, self.player.room, self.player.row);
        // The new pose can reach a second trap even after a fatal landing.
        if self.player.room != 0 {
            let bounds = self.player.bounds(data, guard_bank(self.number));
            self.spikes(self.player.room, self.player.row, bounds);
        }
        if let Some((_, bounds)) = self.combat.impact()
            && let Some(foe) = self.combat.foe()
        {
            self.spikes(foe.room, foe.row, bounds);
        }
        for event in events {
            match event {
                Event::Sound(id) => self.sounds.push(id),
                Event::Chomped(_) | Event::Impaled(_) | Event::StartChompers(_, _) => {
                    self.trap_event(event)
                }
                _ => {}
            }
        }
        // The campaign clock stops on death, but the message countdown
        // runs until the retry prompt replaces it or time runs out.
        if self.expired_steps != 0 {
            self.expired_steps = self.expired_steps.saturating_add(1);
        }
        if time_up && self.retry_timer.is_none() {
            self.status = Status::TimeUp;
        }
        Ok(())
    }

    fn trap_event(&mut self, event: Event) {
        match event {
            Event::StartChompers(room, row) => {
                self.environment.start_chompers(&mut self.level, room, row)
            }
            Event::Chomped(pos) | Event::Impaled(pos) => {
                if let Some(tile) = self.level.tile_mut(pos) {
                    tile.modifier |= if matches!(event, Event::Chomped(_)) {
                        128
                    } else {
                        255
                    };
                }
            }
            _ => {}
        }
    }

    pub fn step_with_audio(
        &mut self,
        data: &GameData,
        input: Input,
        audio_busy: bool,
    ) -> Result<(), String> {
        self.step_with_notice(data, input, audio_busy, self.expired_steps >= 24)
    }

    // The full game shares a countdown between text notices and timeout.
    // Standalone movement tests use the unopposed 24-step expiry notice.
    pub(crate) fn step_with_notice(
        &mut self,
        data: &GameData,
        mut input: Input,
        audio_busy: bool,
        notice_finished: bool,
    ) -> Result<(), String> {
        let time_up = notice_finished && self.clock.expired() && (1..=12).contains(&self.number);
        self.sync_cheats();
        self.sounds.clear();
        if std::mem::take(&mut self.smite) {
            self.smite(data)?;
        }
        self.player_hurt = false;
        self.guard_hurt = false;
        self.flash.steps = self.flash.steps.saturating_sub(1);
        self.steps = self.steps.wrapping_add(1);
        if self.status == Status::Dead {
            self.controls.hold_jump(input.jump);
            return self.after_death(data, input != Input::default(), audio_busy, time_up);
        }
        if self.status != Status::Playing {
            return Ok(());
        }
        // CODE 3, $4bf8. A missing room link is noticed on the step
        // following the crossing. There is no further falling animation.
        if self.player.room == 0 && self.player.god && self.last_room != 0 {
            // God mode: back where the Prince last stood, with his life.
            return self.place(data, self.last_room);
        }
        if self.player.room != 0 {
            self.last_room = self.player.room;
        }
        if self.player.room == 0 {
            self.player.hp = 0;
            self.player.frame = 185;
            self.status = Status::Dead;
            self.deaths = self.deaths.saturating_add(1);
            self.reset_controls();
            return self.after_death(data, false, audio_busy, time_up);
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
        if self.number == 0 && self.player.sword && (self.kills == 0 || self.combat.lethal_hit) {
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
            bones.flags = 0;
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
            if !p.god {
                p.hp = p.hp.saturating_sub(1);
            }
            if p.hp == 0 {
                p.select(&data.animations, 22)?;
            } else if p.frame != 109 {
                p.select(&data.animations, 52)?;
            }
        }
        let pose = p.frame;
        if p.hp > 0 {
            self.choose(data, input, audio_busy, &mut events)?;
        }
        self.story.before(&self.player, &mut self.level);
        let world = Terrain {
            data,
            level: &self.level,
            guard_bank: guard_bank(self.number),
            floating: self.floating > 0,
        };
        self.physics.advance_with_guard(
            &world,
            &mut self.player,
            input.shift,
            self.combat.blocker().or_else(|| self.story.blocker()),
            &mut events,
        )?;
        // The last move brought him to rest: take the next one now, so the
        // standing pose does not show between the two.
        if self.active_extras().chained_moves
            && pose != 15
            && self.player.frame == 15
            && self.player.hp > 0
            && !self.player.sword
            && self.controls.may_chain()
            && self.choose(data, input, audio_busy, &mut events)?
        {
            let world = Terrain {
                data,
                level: &self.level,
                guard_bank: guard_bank(self.number),
                floating: self.floating > 0,
            };
            self.physics.advance_with_guard(
                &world,
                &mut self.player,
                input.shift,
                self.combat.blocker().or_else(|| self.story.blocker()),
                &mut events,
            )?;
        }
        if events.contains(&Event::Sound(5009)) {
            self.controls.caught();
        }
        let contact = self.physics.contact;
        if let Some(pos) = contact {
            if self.level.tile(pos).is_some_and(|tile| tile.kind == 11) {
                events.push(Event::Noise);
            }
            if self.player.hp == 0 {
                self.environment
                    .hold_plate(&mut self.level, pos, &mut self.sounds);
            }
            self.environment
                .contact(&mut self.level, pos, &mut self.sounds);
        }
        // A newly pressed plate is audible to the guard, including one
        // struck by a slab earlier in the same step.
        if self.sounds.contains(&5003) {
            events.push(Event::Noise);
        }
        self.player_traps(data, &mut events)?;
        events.retain(|&event| {
            if let Event::Shake(direction) = event {
                self.environment.queue_shake(direction);
                return false;
            }
            true
        });
        self.environment
            .shake_after_movement(&mut self.level, self.player.room, self.player.row);
        let guard_world = Terrain {
            data,
            level: &self.level,
            guard_bank: guard_bank(self.number),
            floating: false,
        };
        self.combat.tick_with_impact(
            &guard_world,
            &mut self.player,
            self.physics.impact,
            &mut events,
        )?;
        self.combat.sync(&mut self.environment);
        if self.combat.lethal_hit {
            self.kills = self.kills.saturating_add(1);
        }
        let guard_contact = self.combat.floor_contact();
        if let Some((_, bounds)) = self.combat.impact()
            && let Some(foe) = self.combat.foe()
        {
            self.spikes(foe.room, foe.row, bounds);
        }
        if self.room_delay == 0 {
            let world = Terrain {
                data,
                level: &self.level,
                guard_bank: guard_bank(self.number),
                floating: false,
            };
            let room = self.player.room;
            self.physics.transition(&world, &mut self.player);
            if self.player.room != room {
                self.combat.enter(&world, &self.player)?;
                self.room_delay = 2;
            }
        } else {
            self.room_delay -= 1;
        }
        if self.combat.foe().is_some_and(|foe| foe.hp == 0)
            && let Some(pos) = guard_contact
        {
            self.environment
                .hold_plate(&mut self.level, pos, &mut self.sounds);
        }
        if let Some(pos) = guard_contact {
            self.environment
                .contact(&mut self.level, pos, &mut self.sounds);
        }
        self.environment
            .follow(&mut self.level, self.player.room, self.player.row);
        for event in events {
            match event {
                Event::Sound(id) => self.sounds.push(id),
                Event::Chomped(_) | Event::Impaled(_) | Event::StartChompers(_, _) => {
                    self.trap_event(event)
                }
                Event::Noise | Event::Pursuit(_) => {}
                Event::UseItem => self.consume(),
                Event::Shake(direction) => self.environment.queue_shake(direction),
                Event::ExitMusic => match self.number {
                    4 => self.sounds.push(5032),
                    13 | 15 => (),
                    _ => self.sounds.push(5041),
                },
                Event::NextLevel => self.pending_exit = true,
            }
        }
        if time_up {
            self.status = Status::TimeUp;
            self.expired_steps = 25;
            return Ok(());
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
        if self.story.reunited() || self.number == 13 && self.combat.defeated {
            self.flash.start(7, 18);
        }
        let split = self.number == 4
            && self.story.shadow().is_some()
            && (39..=43).contains(&self.player.frame);
        if self.player_hurt && !split {
            self.flash.start(9, 1);
        }
        self.guard_hurt = foe
            .zip(self.combat.foe())
            .is_some_and(|((room, hp), guard)| guard.room == room && guard.hp < hp);
        self.clock.advance(self.number, true, self.story.frozen());
        if self.clock.expired() && (1..=13).contains(&self.number) {
            self.expired_steps = self.expired_steps.saturating_add(1);
        }
        if self.player.hp == 0 {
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
    use crate::control::Jump;
    use crate::data::fixture;

    #[test]
    fn pickups_set_the_colour_and_duration_of_the_background_flash() {
        let data = fixture(&[102; 12]);
        for (item, colour, duration) in [
            (Item::Sword, 11, 8),
            (Item::Potion(1), 8, 2),
            (Item::Potion(2), 8, 4),
            (Item::Potion(3), 12, 3),
        ] {
            let mut game = Game::new(&data).unwrap();
            game.player.hp = 2;
            game.item = Some(item);
            game.consume();
            for _ in 0..duration {
                assert_eq!(game.flash_colour(), Some(colour));
                game.step(&data, Input::default()).unwrap();
            }
            assert_eq!(game.flash_colour(), None);
        }
    }

    #[test]
    fn a_finished_move_leads_into_the_next_without_a_standing_pose() {
        // Every sequence here plays the same script, so a turn shows 33.
        let data = fixture(&[33, 15, 15]);
        for (extras, turn, shown) in [
            (Extras::default(), true, 15),
            (Extras::ALL, false, 15),
            (Extras::ALL, true, 33),
        ] {
            let mut game = Game::new(&data).unwrap();
            game.extras = extras;
            assert_eq!(game.player.frame, 33);
            let input = Input {
                left: turn && !game.player.left,
                right: turn && game.player.left,
                ..Input::default()
            };
            game.step(&data, input).unwrap();
            assert_eq!(game.player.frame, shown, "{extras:?} {turn}");
            assert_eq!(game.steps, 1);
        }
    }

    #[test]
    fn a_falling_floor_can_knock_the_prince_off_spikes() {
        let data = fixture(&[185]);
        let mut game = Game::new(&data).unwrap();
        let slab = Position { room: 1, tile: 4 };
        game.level.tile_mut(slab).unwrap().kind = 11;
        game.environment.contact(&mut game.level, slab, &mut vec![]);
        game.status = Status::Dead;
        game.player.hp = 0;
        game.player.row = 1;
        game.player.y = baseline(1);
        game.player.x = 112;
        game.player.left = true;
        game.player.frame = 177;
        game.player.action = 1;
        game.physics.impact = Some((4, Bounds::default()));
        for _ in 0..15 {
            game.step(&data, Input::default()).unwrap();
        }
        assert_eq!((game.player.frame, game.player.x), (185, 124));
        assert_eq!(game.status, Status::Dead);
        assert_eq!(game.death_age, Some(7));
    }

    #[test]
    fn a_fatal_landing_leaves_neighbouring_spikes_free_to_rise() {
        let data = fixture(&[177]);
        let mut game = Game::new(&data).unwrap();
        let hit = Position { room: 1, tile: 14 };
        let adjacent = Position { room: 1, tile: 13 };
        for pos in [hit, adjacent] {
            game.level.tile_mut(pos).unwrap().kind = 2;
        }
        game.trap_event(Event::Impaled(hit));
        game.status = Status::Dead;
        game.player.hp = 0;
        game.player.row = 1;
        game.player.x = 110;
        game.step(&data, Input::default()).unwrap();
        assert_eq!(game.sounds, [5049]);
        game.step(&data, Input::default()).unwrap();
        assert_eq!(game.level.tile(hit).unwrap().modifier, 255);
        assert_eq!(game.level.tile(adjacent).unwrap().modifier, 1);
    }

    #[test]
    fn spikes_react_across_the_lower_room_edge_until_a_floor_intervenes() {
        let data = fixture(&[102]);
        let mut game = Game::new(&data).unwrap();
        let mut bytes = vec![0; 2304];
        bytes[1955] = 2;
        bytes[30..32].fill(2);
        bytes[21] = 1;
        bytes[2112..2115].copy_from_slice(&[1, 4, 255]);
        bytes[2136..2160].fill(30);
        game.level = Level::parse(&bytes).unwrap();
        game.spikes(
            1,
            2,
            Bounds {
                left: 75,
                right: 81,
                ..Bounds::default()
            },
        );
        assert_eq!(game.sounds, [5049]);
        game.environment
            .tick(&mut game.level, None, None, &mut game.sounds);
        assert_eq!(
            game.level
                .tile(Position { room: 2, tile: 0 })
                .unwrap()
                .modifier,
            1
        );
        assert_eq!(
            game.level
                .tile(Position { room: 2, tile: 1 })
                .unwrap()
                .modifier,
            0
        );
    }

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
    fn a_jump_that_starts_the_level_again_is_no_press_in_it() {
        let data = fixture(&[102]);
        let mut game = Game::new(&data).unwrap();
        game.status = Status::Dead;
        game.player.frame = 177;
        game.player.hp = 0;
        let jump = Input {
            jump: Some(Jump::Forward),
            ..Input::default()
        };
        for _ in 0..8 {
            game.step_with_audio(&data, jump, true).unwrap();
        }
        assert_eq!(game.status, Status::Playing);
        assert_eq!(game.controls.held_jump(), Some(Jump::Forward));
        assert!(!game.controls.fresh(jump));
        // Nor is one held while the player restarts from the menu.
        game.step(&data, jump).unwrap();
        game.retry(&data).unwrap();
        assert!(!game.controls.fresh(jump));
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
    fn the_duel_death_music_follows_the_engagement_not_the_sword_in_hand() {
        let data = fixture(&[102]);
        for (engaged, sword, cue) in [(true, false, 5028), (false, true, 5024)] {
            let mut game = Game::new(&data).unwrap();
            game.status = Status::Dead;
            game.player.frame = 177;
            game.player.hp = 0;
            game.player.sword = sword;
            game.controls.engaged = engaged;
            for _ in 0..7 {
                game.step(&data, Input::default()).unwrap();
            }
            assert!(game.sounds.contains(&cue), "{engaged} {sword}");
        }
    }

    #[test]
    fn restarting_does_not_replay_the_opening_music() {
        let data = fixture(&[109; 6]);
        let mut game = Game::new(&data).unwrap();
        for phase in (0..=2).rev() {
            game.retry(&data).unwrap();
            assert_eq!(game.opening_cue, phase);
            if phase == 0 {
                break;
            }
            game.step(&data, Input::default()).unwrap();
            assert_eq!(game.sounds.contains(&5025), phase == 2);
        }
    }

    #[test]
    fn a_new_retry_prompt_can_displace_timeout_but_a_held_key_cannot() {
        let data = fixture(&[185]);
        let mut game = Game::new(&data).unwrap();
        game.status = Status::Dead;
        game.player.hp = 0;
        game.death_age = Some(7);
        game.clock = Clock::from_steps(0);
        game.expired_steps = 24;
        let held = Input {
            shift: true,
            ..Input::default()
        };
        let mut busy = game.clone();
        busy.step_with_audio(&data, held, true).unwrap();
        assert_eq!(busy.status, Status::TimeUp);
        game.step_with_audio(&data, held, false).unwrap();
        assert!(game.show_retry_prompt());
        for _ in 0..432 {
            game.step(&data, Input::default()).unwrap();
        }
        assert_eq!(game.status, Status::TimeUp);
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
    fn falling_past_a_missing_link_keeps_the_last_room_until_retry() {
        let data = fixture(&[106; 8]);
        let mut game = Game::new(&data).unwrap();
        game.room_delay = 0;
        game.player.row = 3;
        game.player.action = 4;
        game.player.y = 205;
        game.player.vy = 30;
        game.step(&data, Input::default()).unwrap();
        assert_eq!(
            (game.player.room, game.player.y, game.player.hp),
            (0, 238, 3)
        );
        assert_eq!(game.environment.visible_room(), 1);
        game.step(&data, Input::default()).unwrap();
        assert_eq!(
            (game.player.frame, game.player.y, game.player.hp),
            (185, 238, 0)
        );
        assert_eq!((game.status, game.deaths), (Status::Dead, 1));
        for _ in 0..7 {
            game.step(&data, Input::default()).unwrap();
        }
        assert!(game.show_retry_prompt());
        game.retry(&data).unwrap();
        assert_eq!((game.player.room, game.deaths), (1, 1));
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

    fn god() -> Cheats {
        Cheats {
            peaceful: false,
            god: true,
        }
    }

    #[test]
    fn the_switches_last_through_a_restart_and_spare_the_demo() {
        let data = fixture(&[106; 8]);
        let mut game = Game::new(&data).unwrap();
        assert_eq!(game.cheats(), Cheats::default());
        assert!(!game.player.god && !game.combat.peaceful);
        game.set_cheats(Cheats {
            peaceful: true,
            god: true,
        });
        assert!(game.player.god && game.combat.peaceful);
        game.retry(&data).unwrap();
        assert!(game.player.god && game.combat.peaceful);
        game.number = 0;
        game.set_cheats(game.cheats());
        assert!(!game.player.god && !game.combat.peaceful);
    }

    #[test]
    fn god_mode_brings_the_prince_back_from_a_fall_out_of_the_level() {
        let data = fixture(&[106; 8]);
        let mut game = Game::new(&data).unwrap();
        game.set_cheats(god());
        game.step(&data, Input::default()).unwrap();
        game.room_delay = 0;
        game.player.row = 3;
        game.player.action = 4;
        game.player.y = 205;
        game.player.vy = 30;
        game.step(&data, Input::default()).unwrap();
        assert_eq!(game.player.room, 0);
        game.step(&data, Input::default()).unwrap();
        assert_eq!((game.player.room, game.player.hp), (1, 3));
        assert_eq!((game.status, game.deaths), (Status::Playing, 0));
    }

    #[test]
    fn god_mode_drinks_poison_unharmed_and_adds_life_up_to_ten() {
        let data = fixture(&[102; 12]);
        let mut game = Game::new(&data).unwrap();
        assert!(!game.add_heart());
        game.set_cheats(god());
        game.item = Some(Item::Potion(5));
        game.consume();
        assert_eq!(game.player.hp, 3);
        game.player.hp = 2;
        assert!(game.add_heart());
        assert_eq!((game.player.hp, game.player.max_hp), (3, 3));
        while game.add_heart() {}
        assert_eq!((game.player.hp, game.player.max_hp), (10, 10));
        // A restart takes back the life added on this level.
        game.retry(&data).unwrap();
        assert_eq!(game.player.max_hp, 3);
    }

    #[test]
    fn god_mode_moves_the_clock_by_whole_minutes_within_bounds() {
        let data = fixture(&[102; 12]);
        let mut game = Game::new(&data).unwrap();
        assert!(!game.add_minutes(1));
        game.set_cheats(god());
        assert!(game.add_minutes(1));
        assert_eq!(game.clock.minutes(), 61);
        assert!(game.add_minutes(100));
        assert_eq!(game.clock.minutes(), MOST_MINUTES);
        assert!(!game.add_minutes(1));
        assert!(game.add_minutes(-200));
        assert!(!game.clock.expired());
    }

    #[test]
    fn a_restart_remembers_the_room_for_the_map_to_return_to() {
        let data = fixture(&[106; 8]);
        let mut game = Game::new(&data).unwrap();
        assert_eq!(game.return_room(1), None);
        game.player.room = 2;
        game.retry(&data).unwrap();
        assert_eq!(game.return_room(1), Some(2));
        assert_eq!(game.player.room, game.level.start.room);
    }
}
