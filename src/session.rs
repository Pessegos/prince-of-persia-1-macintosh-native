//! Title, demonstration and campaign flow on the Macintosh 60 Hz clock.
use crate::{
    chapters::{Chapter, Chapters},
    cinema::{Cinema, Scene},
    control::Input,
    data::GameData,
    demo::Demo,
    font::Hud,
    game::{Game, Status},
    graphics::ColourCycle,
    mixer::Mixer,
    save::{HighScores, SaveGame, Score},
    scenery::Fill,
    screen::{FULL, Screen},
    timing::{Clock, Pacer, Speed},
    trial::Trial,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Cinema(Scene),
    Demo,
    Playing,
    EnterName,
}

// Centres of the buttons in the name dialog, widened for the game font.
const NAME_BUTTONS: [(i16, &str, bool); 2] = [(242, "Cancel", false), (392, "OK", true)];

pub struct Session {
    pub game: Game,
    pub mode: Mode,
    pub hud: Hud,
    pub mixer: Mixer,
    pub paused: bool,
    pub saved: bool,
    pub sounds: bool,
    pub music: bool,
    /// The port can leave out the manual challenge after the first level.
    pub challenge: bool,
    pub scores: HighScores,
    pub name: String,
    /// The scenes this game has shown, for the Cutscene Viewer. The
    /// window keeps them across games.
    pub chapters: Chapters,
    /// The status strip leaves out the game's own words, as the PoP2 port's
    /// does while a menu covers the game or the window says something there.
    pub quiet_strip: bool,
    defeat_time: u32,
    cinema: Cinema,
    demo: Demo,
    pacer: Pacer,
    speed: Speed,
    ticks: u64,
    trial: Option<Trial>,
    trial_level: Option<u8>,
    colours: ColourCycle,
}

impl Session {
    pub fn new(data: &GameData, scores: HighScores) -> Result<Self, String> {
        Self::seeded(data, scores, 0x1234_5678)
    }

    /// Start as the Mac does at launch. CODE 2 $1da4 seeds DATA with
    /// 0x12345678 and draws 200 + (TickCount & 4095) times, then CODE 3
    /// $001a draws once more before the title appears.
    pub fn boot(data: &GameData, scores: HighScores, tick_count: u32) -> Result<Self, String> {
        Self::seeded(data, scores, title_seed(tick_count))
    }

    /// Start at the title with the random sequence already at `seed`.
    pub fn seeded(data: &GameData, scores: HighScores, seed: u32) -> Result<Self, String> {
        let mut cinema = Cinema::start(Scene::Opening);
        cinema.seed = seed;
        cinema.enable_scores(!scores.visible().is_empty());
        Ok(Self {
            game: Game::new(data)?,
            mode: Mode::Cinema(Scene::Opening),
            hud: Hud::default(),
            mixer: Mixer::default(),
            paused: false,
            saved: true,
            sounds: true,
            music: true,
            challenge: true,
            scores,
            name: String::new(),
            chapters: Chapters::default(),
            quiet_strip: false,
            defeat_time: 0,
            cinema,
            demo: Demo::default(),
            pacer: Pacer::default(),
            speed: Speed::Macintosh,
            ticks: 0,
            trial: None,
            trial_level: Some(2),
            colours: ColourCycle::default(),
        })
    }

    pub fn audio(&mut self, sounds: bool, music: bool) {
        self.sounds = sounds;
        self.game.environment.muted = !sounds;
        self.music = music;
        self.mixer.set_enabled(sounds, music);
    }

    pub fn speed(&self) -> Speed {
        self.speed
    }

    /// Takes effect from the next picture, including a scene in progress.
    pub fn set_speed(&mut self, speed: Speed) {
        self.speed = speed;
        self.cinema.speed = speed;
    }

    pub fn active(&self) -> bool {
        matches!(
            self.mode,
            Mode::Playing | Mode::Cinema(Scene::Interlude { .. })
        )
    }

    pub fn needs_save(&self) -> bool {
        self.active() && !self.saved && (2..=14).contains(&self.game.number)
    }

    fn seed(&self) -> u32 {
        match self.mode {
            Mode::Cinema(_) | Mode::EnterName => self.cinema.seed,
            _ => self.game.environment.seed,
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        let seed = match mode {
            Mode::Cinema(Scene::Interlude { .. }) => self.game.entry_seed,
            _ => self.seed(),
        };
        if matches!(self.mode, Mode::Cinema(_) | Mode::EnterName) {
            self.colours = self.cinema.colours;
        }
        self.mode = mode;
        self.ticks = 0;
        self.pacer = Pacer::default();
        self.resume();
        self.mixer.stop();
        if let Mode::Cinema(scene) = mode {
            // A scene counts as seen once it begins, even if skipped.
            if let Some(chapter) = Chapter::at(scene, 0) {
                self.chapters.see(chapter);
            }
            self.cinema = Cinema::start(scene);
            self.cinema.seed = seed;
            self.cinema.speed = self.speed;
            self.cinema.colours = self.colours;
            self.cinema.enable_scores(match scene {
                Scene::Victory => self.scores.qualifies(self.game.clock.steps()),
                _ => !self.scores.visible().is_empty(),
            });
        }
    }

    pub fn title(&mut self) {
        self.trial = None;
        self.set_mode(Mode::Cinema(Scene::Opening));
    }

    pub fn new_game(&mut self, data: &GameData) -> Result<(), String> {
        // CODE 2 $1f5e draws once before every level, including New Game.
        let game = Game::dispatch(data, 1, 3, Clock::default(), self.seed(), false)?;
        if self.challenge && self.trial_level == Some(1) {
            self.begin_trial(data, game.snapshot(), game.entry_seed)?;
        } else {
            self.game.replace(game);
            self.trial = None;
        }
        self.defeat_time = 0;
        self.hud.enter(&self.game);
        self.saved = false;
        self.set_mode(Mode::Playing);
        Ok(())
    }

    fn begin_trial(
        &mut self,
        data: &GameData,
        destination: SaveGame,
        seed: u32,
    ) -> Result<(), String> {
        let (trial, game) = Trial::begin(data, destination, seed)?;
        // CODE 2 keeps this level across defeat and New Game. Opening a
        // different file moves the challenge until the first successful exit.
        self.trial_level = Some(destination.level);
        self.trial = Some(trial);
        self.game.replace(game);
        Ok(())
    }

    pub fn open(&mut self, data: &GameData, save: SaveGame) -> Result<(), String> {
        save.encode()?;
        let seed = self.seed();
        if self.challenge && self.trial_level.is_some() {
            self.begin_trial(data, save, seed)?;
        } else {
            self.game.replace(Game::restore_seeded(data, save, seed)?);
        }
        self.defeat_time = 0;
        self.hud.enter(&self.game);
        self.saved = true;
        self.set_mode(Mode::Playing);
        Ok(())
    }

    pub fn retry(&mut self, data: &GameData) -> Result<(), String> {
        if self.mode == Mode::Playing && self.trial.is_none() {
            self.game.retry(data)?;
            self.defeat_time = 0;
            self.hud.enter(&self.game);
            self.set_mode(Mode::Playing);
        }
        Ok(())
    }

    /// Development map: start a level in any room. A campaign in progress
    /// keeps its clock, health and tally; otherwise a fresh one begins.
    /// The level is set up afresh as on a level change, without a save.
    pub fn teleport(&mut self, data: &GameData, number: u8, room: u8) -> Result<(), String> {
        if !crate::map::reachable(data, number, room) {
            return Err(format!("Level {number}, room {room} has nowhere to stand"));
        }
        let playing = self.mode == Mode::Playing && self.trial.is_none();
        let current = &self.game;
        let (max_hp, clock) = if playing {
            (current.player.max_hp, current.clock)
        } else {
            (3, Clock::default())
        };
        let hp = if playing && current.player.hp > 0 {
            current.player.hp
        } else {
            max_hp
        };
        let stats = if playing {
            (current.kills, current.deaths)
        } else {
            (0, 0)
        };
        let sword = playing && current.number == number && current.has_sword;
        let mut game = Game::dispatch(data, number, max_hp, clock, self.seed(), false)?;
        game.player.hp = hp;
        (game.kills, game.deaths) = stats;
        // Only level one starts without the sword. Past its first room
        // the Prince would meet a guard unarmed.
        game.has_sword |= sword;
        if room != game.level.start.room {
            game.has_sword = true;
            game.place(data, room)?;
        }
        self.game.replace(game);
        self.trial = None;
        self.defeat_time = 0;
        self.hud.enter(&self.game);
        self.saved = false;
        self.set_mode(Mode::Playing);
        Ok(())
    }

    /// God mode's + and -: the clock shows the new time.
    pub fn add_minutes(&mut self, minutes: i16) {
        if self.mode == Mode::Playing && self.trial.is_none() && self.game.add_minutes(minutes) {
            self.hud.show_time(&self.game);
        }
    }

    /// Leave a pause or a single step and give the sound channels back.
    pub fn resume(&mut self) {
        self.paused = false;
        self.mixer.resume();
    }

    /// Return true when the sound device should drop an interrupted effect.
    pub fn toggle_pause(&mut self) -> bool {
        if self.paused {
            self.resume();
            false
        } else {
            self.paused = true;
            self.mixer.pause()
        }
    }

    pub fn in_trial(&self) -> bool {
        self.trial.is_some()
    }

    pub fn prompt(&self) -> bool {
        self.trial.as_ref().is_some_and(Trial::prompt)
    }

    pub fn dismiss(&mut self) {
        if let Some(trial) = &mut self.trial {
            trial.dismiss();
        }
    }

    fn start_demo(&mut self, data: &GameData) -> Result<(), String> {
        let seed = self.seed();
        self.game
            .replace(Game::dispatch(data, 0, 4, Clock::default(), seed, false)?);
        self.demo = Demo::default();
        self.set_mode(Mode::Demo);
        Ok(())
    }

    fn finish_interlude(&mut self, data: &GameData) -> Result<(), String> {
        // Room setup on the Mac follows the interlude. Recreate the entry
        // state with the random sequence left by the last displayed frame.
        self.game.replace(Game::restore_seeded(
            data,
            self.game.snapshot(),
            self.cinema.seed,
        )?);
        self.hud.enter(&self.game);
        self.set_mode(Mode::Playing);
        Ok(())
    }

    pub fn skip(&mut self, data: &GameData) -> Result<(), String> {
        // Skipping the opening passes over its chapters, as in the PoP2 port.
        if self.mode == Mode::Cinema(Scene::Opening) {
            self.chapters.see(Chapter::Ultimatum);
        }
        match self.mode {
            Mode::Cinema(Scene::Opening) | Mode::Demo => self.new_game(data)?,
            Mode::Cinema(Scene::Interlude { .. }) => self.finish_interlude(data)?,
            Mode::Cinema(Scene::TimeUp) => self.title(),
            _ => (),
        }
        Ok(())
    }

    /// Keep the victory scene and its music in place across the modal dialog.
    pub fn resume_victory(&mut self) {
        if self.mode == Mode::EnterName {
            self.name.clear();
            self.mode = Mode::Cinema(Scene::Victory);
        }
    }

    /// Return true for OK and false for Cancel.
    pub fn name_button(&self, x: i16, y: i16) -> Option<bool> {
        if self.mode != Mode::EnterName || !(226..246).contains(&y) {
            return None;
        }
        NAME_BUTTONS.into_iter().find_map(|(centre, _, submit)| {
            (centre - 36..centre + 36).contains(&x).then_some(submit)
        })
    }

    pub fn score(&self) -> Result<Score, String> {
        let mut save = self.game.snapshot();
        save.hp = self.game.player.max_hp;
        Score::at(
            self.name.trim(),
            &save,
            self.sounds,
            self.music,
            self.defeat_time,
        )
    }

    /// Advance one TickCount tick. Return true when the picture changes.
    pub fn tick(&mut self, data: &GameData, input: Input) -> Result<bool, String> {
        if self.paused || self.mode == Mode::EnterName {
            return Ok(false);
        }
        if !matches!(self.mode, Mode::Cinema(_)) {
            self.ticks += 1;
            if !self
                .pacer
                .ready_tick(self.ticks, self.game.player.sword, self.speed)
                && !(self.prompt_start(data, input) && self.pacer.hurry(self.ticks))
            {
                return Ok(false);
            }
        }
        self.advance(data, input, self.mixer.busy())
    }

    /// A move from rest starts without waiting for its picture.
    fn prompt_start(&self, data: &GameData, input: Input) -> bool {
        self.mode == Mode::Playing
            && self.trial.as_ref().is_none_or(|trial| !trial.prompt())
            && self.game.ready_to_start(data, input)
    }

    /// Tab runs one picture and stays paused. Return true when the sound
    /// device should drop the remainder of an interrupted effect.
    pub fn single_step(&mut self, data: &GameData, input: Input) -> Result<bool, String> {
        if self.mode == Mode::EnterName || self.in_trial() {
            return Ok(false);
        }
        self.paused = true;
        self.ticks = 0;
        self.pacer = Pacer::default();
        let interrupted = self.mixer.pause_for_step();
        // CODE 2, $104a. Suspended music reports idle for this step.
        self.advance(data, input, false)?;
        Ok(interrupted)
    }

    fn advance(&mut self, data: &GameData, input: Input, audio_busy: bool) -> Result<bool, String> {
        if let Mode::Cinema(scene) = self.mode {
            let done = self.cinema.tick(data, audio_busy)?;
            if let Some(chapter) = self.cinema.showing() {
                self.chapters.see(chapter);
            }
            for sound in self.cinema.sounds.drain(..) {
                self.mixer.play(data, sound);
            }
            if self.cinema.take_name_prompt() {
                self.name.clear();
                self.mode = Mode::EnterName;
            } else if done {
                match scene {
                    Scene::Opening => self.start_demo(data)?,
                    Scene::Interlude { .. } => self.finish_interlude(data)?,
                    Scene::TimeUp | Scene::Victory => self.title(),
                }
            }
            return Ok(true);
        }
        if self.mode == Mode::Demo {
            if self.demo.tick(data, &mut self.game, audio_busy)? {
                self.title();
            } else {
                self.mixer.trigger(data, &self.game.sounds);
                self.colours
                    .advance(&data.palette, &mut self.game.environment.seed);
            }
            return Ok(true);
        }
        if let Some(trial) = self.trial.as_mut() {
            if trial.prompt() {
                return Ok(false);
            }
            trial.step(data, &mut self.game, input, audio_busy)?;
            self.mixer.trigger(data, &self.game.sounds);
            trial.after_audio(self.mixer.busy());
            match self.game.status {
                Status::Complete => {
                    self.game
                        .replace(trial.resume_seeded(data, self.game.environment.seed)?);
                    self.trial = None;
                    self.trial_level = None;
                    self.hud.enter(&self.game);
                    let scene = Scene::before(self.game.number, self.game.clock.minutes());
                    self.set_mode(scene.map_or(Mode::Playing, Mode::Cinema));
                }
                Status::ReturnToTitle => self.title(),
                _ => self
                    .colours
                    .advance(&data.palette, &mut self.game.environment.seed),
            }
            return Ok(true);
        }
        let previous = self.game.number;
        self.game
            .step_with_notice(data, input, audio_busy, self.hud.idle())?;
        self.mixer.trigger(data, &self.game.sounds);
        if self.game.number == 13 && self.game.combat.defeated {
            // CODE 3 $565e freezes the clock, requests the time display
            // and stamps the record when Jaffar's defeat is announced.
            self.defeat_time = Score::timestamp();
            self.hud.show_time(&self.game);
        }
        self.hud.step(&self.game);
        match self.game.status {
            Status::Complete => self.set_mode(Mode::Cinema(Scene::Victory)),
            Status::TimeUp => self.set_mode(Mode::Cinema(Scene::TimeUp)),
            Status::ReturnToTitle => self.title(),
            Status::Playing if previous != self.game.number => {
                self.saved = false;
                if self.challenge && self.trial_level == Some(self.game.number) {
                    self.begin_trial(data, self.game.snapshot(), self.game.entry_seed)?;
                    self.set_mode(Mode::Playing);
                } else if let Some(scene) =
                    Scene::before(self.game.number, self.game.clock.minutes())
                {
                    self.set_mode(Mode::Cinema(scene));
                }
            }
            _ if self.game.steps > 0 => self
                .colours
                .advance(&data.palette, &mut self.game.environment.seed),
            _ => (),
        }
        Ok(true)
    }

    pub fn render(&self, data: &GameData, screen: &mut Screen) {
        match self.mode {
            Mode::Cinema(_) | Mode::EnterName => {
                self.cinema.render(data, screen);
                if self.cinema.show_scores() {
                    let clip = self.cinema.picture_clip();
                    for (i, score) in self.scores.visible().iter().enumerate() {
                        let time = format!("{:>2}:{:02}", score.minutes, score.seconds);
                        let time_x = 495 - data.font.width(&time);
                        let y = 190 + i as i16 * 20;
                        // Keep a space before the time. A long row can use
                        // the left margin without shifting the other names.
                        let name_clip = crate::occlusion::Clip {
                            right: clip.right.min(time_x - 4),
                            ..clip
                        };
                        let name_x = (time_x - 4 - data.font.width(&score.name)).clamp(32, 145);
                        data.font
                            .draw_clipped(screen, name_x, y, &score.name, 0, name_clip);
                        data.font.draw_clipped(screen, time_x, y, &time, 0, clip);
                    }
                }
                if self.mode == Mode::EnterName {
                    self.draw_name_dialog(data, screen);
                }
            }
            Mode::Demo => {
                screen.render(data, &self.game);
                self.colours.apply(&mut screen.palette);
            }
            Mode::Playing => {
                if let Some(trial) = &self.trial {
                    trial.render(data, &self.game, screen);
                } else {
                    screen.render(data, &self.game);
                    if !self.quiet_strip {
                        self.hud.render(screen, data, &self.game, self.paused);
                    }
                }
                self.colours.apply(&mut screen.palette);
            }
        }
    }

    fn draw_name_dialog(&self, data: &GameData, screen: &mut Screen) {
        // DLOG 1002 and DITL 2002. Reflow the system text for FONT 25616.
        let panel = |screen: &mut Screen, x, y, width, height| {
            screen.fill(
                Fill {
                    x,
                    y,
                    width,
                    height,
                    colour: 1,
                },
                FULL,
            );
            screen.fill(
                Fill {
                    x: x + 1,
                    y: y + 1,
                    width: width - 2,
                    height: height - 2,
                    colour: 0,
                },
                FULL,
            );
        };
        panel(screen, 150, 133, 340, 134);
        panel(screen, 152, 135, 336, 130);
        let font = &data.font;
        font.center(screen, 155, "Hail, Prince!", 1);
        font.center(screen, 172, "Please enter your name", 1);
        font.center(screen, 189, "for the historical record:", 1);
        panel(screen, 172, 195, 296, 21);
        // Text input appends at the end. Scroll the field with the caret
        // without changing the name stored in the score record.
        let field = crate::occlusion::Clip {
            left: 177,
            top: 196,
            right: 463,
            bottom: 215,
        };
        let width = font.width(&self.name);
        let start = field.left.min(field.right - width);
        font.draw_clipped(screen, start, 211, &self.name, 1, field);
        screen.fill(
            Fill {
                x: start + width,
                y: 198,
                width: 1,
                height: 15,
                colour: 1,
            },
            FULL,
        );
        for (x, label, submit) in NAME_BUTTONS {
            if submit {
                panel(screen, x - 39, 223, 78, 26);
            }
            panel(screen, x - 36, 226, 72, 20);
            font.draw(screen, x - font.width(label) / 2, 242, label, 1);
        }
    }
}

fn title_seed(tick_count: u32) -> u32 {
    let mut seed = 0x1234_5678;
    for _ in 0..201 + (tick_count & 4095) {
        crate::environment::random_step(&mut seed, 1);
    }
    seed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture;

    fn trial_data() -> GameData {
        let mut data = crate::trial::tests::challenge(1);
        let mut globals = data.animations.table(0x69e8, 0x69e8).to_vec();
        // The second frame of the synthetic entrance reaches the stairs.
        let offset = globals.len() - 0x800;
        globals[offset..offset + 3].copy_from_slice(&[102, 0xf1, 102]);
        let runs = globals
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|w| **w == [0, 0])
            .count();
        data.animations = crate::sequence::Animations::parse(&globals, &vec![0; 2 * runs]).unwrap();
        data
    }

    /// Level one with a second room to the right of the first, floored
    /// along its middle row, and a third room of solid wall below it.
    fn map_data() -> GameData {
        let mut data = fixture(&[15]);
        let mut bytes = vec![0; 2304];
        bytes[10..30].fill(1);
        bytes[40..50].fill(1);
        bytes[60..90].fill(20);
        bytes[1952..1956].copy_from_slice(&[0, 2, 0, 0]);
        bytes[1956..1960].copy_from_slice(&[1, 0, 0, 3]);
        bytes[1960..1964].copy_from_slice(&[0, 0, 2, 0]);
        bytes[2112..2115].copy_from_slice(&[1, 4, 255]);
        bytes[2136..2160].fill(30);
        let level = crate::level::Level::parse(&bytes).unwrap();
        data.levels = vec![level.clone(), level];
        data
    }

    #[test]
    fn the_map_starts_a_level_in_the_chosen_room() {
        let data = map_data();
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        assert!(session.teleport(&data, 1, 3).is_err());
        assert!(session.teleport(&data, 2, 1).is_err());
        assert_eq!(session.mode, Mode::Cinema(Scene::Opening));
        session.teleport(&data, 1, 2).unwrap();
        assert_eq!(session.mode, Mode::Playing);
        let game = &session.game;
        assert_eq!((game.number, game.player.room, game.player.row), (1, 2, 1));
        assert!(game.has_sword);
        assert!(!session.saved);
        // A campaign in progress keeps its clock, health and tally.
        session.game.player.max_hp = 5;
        session.game.player.hp = 2;
        session.game.kills = 4;
        session.game.clock = Clock::from_steps(1234);
        session.paused = true;
        session.teleport(&data, 1, 1).unwrap();
        let game = &session.game;
        assert_eq!(
            (game.player.room, game.player.hp, game.player.max_hp),
            (1, 2, 5)
        );
        assert_eq!((game.kills, game.clock.steps()), (4, 1234));
        assert!(!session.paused);
        // The first room is the level's own start. The sword he found
        // on this level stays with him; a fresh start is without it.
        assert!(game.has_sword);
        assert_eq!(game.player.x, 72 + 14 * 4);
        session.title();
        session.teleport(&data, 1, 1).unwrap();
        assert!(!session.game.has_sword);
        assert_eq!(session.game.player.max_hp, 3);
    }

    #[test]
    fn scenes_open_their_chapters_as_they_begin_and_the_map_opens_none() {
        use crate::chapters::{Chapter, Chapters};
        let data = map_data();
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        session.challenge = false;
        assert!(session.chapters.is_empty());
        session.tick(&data, Input::default()).unwrap();
        assert_eq!(
            session.chapters.iter().collect::<Vec<_>>(),
            [Chapter::Title]
        );
        // Skipping the opening passes over the ultimatum too.
        session.skip(&data).unwrap();
        assert_eq!(session.chapters.to_string(), "title, ultimatum");
        session.chapters = Chapters::default();
        session.teleport(&data, 1, 2).unwrap();
        assert!(session.chapters.is_empty());
        session.set_mode(Mode::Cinema(Scene::Interlude {
            level: 12,
            minutes: 3,
        }));
        assert!(session.chapters.contains(Chapter::LastMinutes));
        assert!(session.chapters.contains(Chapter::Messenger));
        assert!(!session.chapters.contains(Chapter::FinalHour));
    }

    fn one_step(session: &mut Session, data: &GameData) {
        for _ in 0..6 {
            session.tick(data, Input::default()).unwrap();
        }
    }

    #[test]
    fn a_failed_challenge_keeps_the_level_but_new_game_resets_the_destination() {
        let data = trial_data();
        for level in [1, 5] {
            let mut session = Session::new(&data, HighScores::default()).unwrap();
            let save = SaveGame {
                level,
                hp: 6,
                remaining: 1200,
                kills: 12,
                deaths: 5,
                checkpoint: false,
            };
            session.open(&data, save).unwrap();
            assert!(session.in_trial());
            session.game.status = Status::Dead;
            session.game.player.frame = 185;
            session.game.player.hp = 0;
            for _ in 0..44 {
                one_step(&mut session, &data);
            }
            assert_eq!(session.mode, Mode::Cinema(Scene::Opening));
            session.new_game(&data).unwrap();
            for n in 1..level {
                assert_eq!(session.game.number, n);
                assert!(!session.in_trial());
                one_step(&mut session, &data);
                session.skip(&data).unwrap();
            }
            assert!(session.in_trial());
            assert!(!session.saved);
            one_step(&mut session, &data);
            assert_eq!(session.game.number, level);
            assert_eq!(session.game.player.hp, 3);
            assert_eq!(session.game.kills, 0);
            assert_eq!(session.game.deaths, 0);
            assert_eq!(
                session.game.clock.steps(),
                Clock::default().steps() - u16::from(level - 1)
            );
            session.open(&data, save).unwrap();
            assert!(!session.in_trial());
            assert_eq!(session.game.snapshot(), save);
        }
    }

    #[test]
    fn without_the_manual_challenge_the_second_level_follows_the_first() {
        let data = trial_data();
        for challenge in [true, false] {
            let mut session = Session::new(&data, HighScores::default()).unwrap();
            session.challenge = challenge;
            session.new_game(&data).unwrap();
            assert!(!session.in_trial());
            one_step(&mut session, &data);
            session.skip(&data).unwrap();
            assert_eq!(session.in_trial(), challenge);
            assert_eq!(session.game.number, if challenge { 15 } else { 2 });
            let save = SaveGame {
                level: 5,
                hp: 6,
                remaining: 1200,
                kills: 12,
                deaths: 5,
                checkpoint: false,
            };
            session.open(&data, save).unwrap();
            assert_eq!(session.in_trial(), challenge);
            if !challenge {
                assert_eq!(session.game.snapshot(), save);
            }
        }
    }

    #[test]
    fn reopening_a_save_after_failure_keeps_the_saved_destination() {
        let data = trial_data();
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        let save = SaveGame {
            level: 5,
            hp: 6,
            remaining: 1200,
            kills: 12,
            deaths: 5,
            checkpoint: false,
        };
        session.open(&data, SaveGame { level: 1, ..save }).unwrap();
        session.title();
        let seed = session.seed();
        session.open(&data, save).unwrap();
        assert_eq!(session.trial_level, Some(5));
        let (_, expected) = Trial::begin(&data, save, seed).unwrap();
        assert_eq!(session.game.environment.seed, expected.environment.seed);
        one_step(&mut session, &data);
        assert_eq!(session.trial_level, None);
        assert_eq!(session.game.snapshot(), save);
        assert!(session.saved);
    }

    fn after_draw(mut seed: u32) -> u32 {
        crate::environment::random_step(&mut seed, 14);
        seed
    }

    #[test]
    fn launch_ticks_select_the_title_seed() {
        // CODE 2 $1da4 and CODE 3 $001a on the Mac.
        for (ticks, seed) in [
            (0, 0x4225_c983),
            (153, 0x37b0_d137),
            (234, 0x1634_9d54),
            (4096 + 234, 0x1634_9d54),
        ] {
            assert_eq!(title_seed(ticks), seed);
        }
    }

    #[test]
    fn new_game_and_demo_each_draw_once_before_the_level() {
        let data = fixture(&[102; 80]);
        // Title and dispatched seeds recorded from the Mac at launch.
        for (ticks, new) in [(0, 0x5d91_fa8e), (153, 0x4f7f_0955), (234, 0x5de3_66b2)] {
            let mut session = Session::boot(&data, HighScores::default(), ticks).unwrap();
            let title = session.seed();
            session.new_game(&data).unwrap();
            assert_eq!(session.game.entry_seed, title);
            assert_eq!(after_draw(title), new);
            let expected = Game::start_seeded(&data, 1, 3, Clock::default(), new).unwrap();
            assert_eq!(session.game.environment.seed, expected.environment.seed);
        }
        // The automatic demo after the opening with music, TickCount 0.
        assert_eq!(after_draw(0x581c_16b1), 0x3f42_56af);
        let mut session = Session::boot(&data, HighScores::default(), 0).unwrap();
        let title = session.seed();
        session.start_demo(&data).unwrap();
        assert_eq!(session.mode, Mode::Demo);
        assert_eq!(session.game.entry_seed, title);
        let expected = Game::start_seeded(&data, 0, 4, Clock::default(), after_draw(title));
        assert_eq!(
            session.game.environment.seed,
            expected.unwrap().environment.seed
        );
    }

    #[test]
    fn time_up_waits_for_the_level_heading_or_the_final_second_reminder() {
        let data = fixture(&[102; 80]);
        for (left, expected) in [(0, 49), (1, 49), (12, 49), (13, 37), (35, 59)] {
            let mut session = Session::new(&data, HighScores::default()).unwrap();
            session.new_game(&data).unwrap();
            session.game.clock = Clock::from_steps(left);
            session.hud.enter(&session.game);
            for _ in 1..expected * 6 {
                session.tick(&data, Input::default()).unwrap();
                assert_eq!(session.mode, Mode::Playing);
            }
            session.tick(&data, Input::default()).unwrap();
            assert_eq!(session.mode, Mode::Cinema(Scene::TimeUp));
        }
    }

    #[test]
    fn restarting_with_no_time_left_still_shows_the_level_before_timeout() {
        let data = fixture(&[102; 60]);
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        session.new_game(&data).unwrap();
        session.game.clock = Clock::from_steps(0);
        session.paused = true;
        session.retry(&data).unwrap();
        assert!(session.game.clock.expired());
        assert!(!session.paused);
        for _ in 0..48 * 6 {
            session.tick(&data, Input::default()).unwrap();
        }
        assert_eq!(session.mode, Mode::Playing);
        for _ in 0..6 {
            session.tick(&data, Input::default()).unwrap();
        }
        assert_eq!(session.mode, Mode::Cinema(Scene::TimeUp));
    }

    fn victory_data() -> GameData {
        let mut data = fixture(&[1; 128]);
        let mut globals = data.animations.table(0x69e8, 0x69e8).to_vec();
        // All of the chamber actors can use the same stationary sequence.
        let sequences = globals.len() - 0x74;
        globals[sequences..].fill(1);
        let runs = globals
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|w| **w == [0, 0])
            .count();
        data.animations = crate::sequence::Animations::parse(&globals, &vec![0; 2 * runs]).unwrap();
        data
    }

    #[test]
    fn a_wide_name_scrolls_in_the_field_and_stops_before_the_time() {
        let mut data = victory_data();
        // A 16-pixel solid bar in the registered symbol slot. Other
        // characters advance ten pixels without drawing any ink.
        let strike = [
            0x9000u16, 93, 93, 16, 0, 0, 16, 1, 9, 1, 0, 0, 1, 0xffff, 0, 16, 16, 16, 10,
        ];
        data.font = crate::font::Font::decode(strike.map(u16::to_be_bytes).as_flattened()).unwrap();
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        session.set_mode(Mode::Cinema(Scene::Victory));
        session.skip(&data).unwrap();
        for _ in 0..3000 {
            session.tick(&data, Input::default()).unwrap();
            if session.mode == Mode::EnterName {
                break;
            }
        }
        assert_eq!(session.mode, Mode::EnterName);
        session.name = "®".repeat(20);
        let mut screen = Screen::new(data.palette);
        session.render(&data, &mut screen);
        let field = &screen.pixels[210 * 640..211 * 640];
        assert_eq!(field[173..177], [0; 4]);
        assert_eq!(field[177..464], [1; 287]);
        assert_eq!(field[464..467], [0; 3]);
        assert_eq!(screen.pixels[198 * 640 + 463], 1);

        assert!(session.scores.insert(session.score().unwrap()).unwrap());
        session.name = "®".into();
        assert!(session.scores.insert(session.score().unwrap()).unwrap());
        session.resume_victory();
        session.render(&data, &mut screen);
        assert_eq!(session.scores.visible()[0].name, "®".repeat(20));
        let row = &screen.pixels[189 * 640..190 * 640];
        assert_eq!(row[121..441], [0; 320]);
        assert_eq!(row[441..495], [16; 54]);
        let next = &screen.pixels[209 * 640..210 * 640];
        assert_eq!(next[121..145], [16; 24]);
        assert_eq!(next[145..161], [0; 16]);
    }

    #[test]
    fn a_first_victory_interrupts_the_score_card_once_and_resumes_after_ok_or_cancel() {
        let data = victory_data();
        for submit in [false, true] {
            let mut session = Session::new(&data, HighScores::default()).unwrap();
            session.defeat_time = 3_900_000_000;
            session.set_mode(Mode::Cinema(Scene::Victory));
            session.skip(&data).unwrap();
            assert_eq!(session.mode, Mode::Cinema(Scene::Victory));
            for _ in 0..3000 {
                session.tick(&data, Input::default()).unwrap();
                if session.mode == Mode::EnterName {
                    break;
                }
            }
            assert_eq!(session.mode, Mode::EnterName);
            assert!(session.cinema.show_scores());
            assert_eq!(session.name_button(242, 236), Some(false));
            assert_eq!(session.name_button(392, 236), Some(true));
            assert_eq!(session.name_button(320, 236), None);
            assert!(!session.tick(&data, Input::default()).unwrap());

            session.name = "Príncipe".into();
            if submit {
                let score = session.score().unwrap();
                assert_eq!(score.timestamp, session.defeat_time);
                assert!(session.scores.insert(score).unwrap());
            }
            session.resume_victory();
            assert_eq!(session.name_button(392, 236), None);
            assert!(session.cinema.show_scores());
            assert!(session.name.is_empty());
            for _ in 0..1500 {
                session.tick(&data, Input::default()).unwrap();
                assert_ne!(session.mode, Mode::EnterName);
                if session.mode == Mode::Cinema(Scene::Opening) {
                    break;
                }
            }
            assert_eq!(session.mode, Mode::Cinema(Scene::Opening));
            assert_eq!(session.scores.visible().len(), usize::from(submit));
        }
    }

    #[test]
    fn a_tie_for_sixth_skips_the_victory_card_and_name_dialog() {
        let data = victory_data();
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        let score = Score::new("Prince", &session.game.snapshot(), true, true).unwrap();
        for _ in 0..6 {
            assert!(session.scores.insert(score.clone()).unwrap());
        }
        session.set_mode(Mode::Cinema(Scene::Victory));
        for _ in 0..3500 {
            session.tick(&data, Input::default()).unwrap();
            assert!(!session.cinema.show_scores());
            assert_ne!(session.mode, Mode::EnterName);
            if session.mode == Mode::Cinema(Scene::Opening) {
                break;
            }
        }
        assert_eq!(session.mode, Mode::Cinema(Scene::Opening));
    }

    #[test]
    fn a_quiet_strip_leaves_out_the_games_words_and_keeps_the_rest() {
        let mut data = fixture(&[102, 103, 104, 105]);
        // One row; every letter but ']' is the missing one, inked.
        let strike = [
            0x9000u16, 93, 93, 16, 0, 0, 16, 1, 9, 1, 0, 0, 1, 0xffff, 0, 8, 16, 8, 8,
        ];
        data.font = crate::font::Font::decode(strike.map(u16::to_be_bytes).as_flattened()).unwrap();
        let mut s = Session::new(&data, HighScores::default()).unwrap();
        s.skip(&data).unwrap();
        let picture = |s: &Session| {
            let mut screen = Screen::new(data.palette);
            s.render(&data, &mut screen);
            screen.pixels
        };
        // A new level's name, then the pause.
        let named = picture(&s);
        s.paused = true;
        let paused = picture(&s);
        assert_ne!(paused, named);
        s.quiet_strip = true;
        let quiet = picture(&s);
        s.paused = false;
        assert_eq!(picture(&s), quiet, "neither is written");
        assert_ne!(quiet, named);
        let room = usize::from(crate::screen::VIEW.bottom.unsigned_abs()) * crate::screen::WIDTH;
        assert_eq!(quiet[..room], named[..room], "the room is as it was");
    }

    #[test]
    fn skipping_the_opening_starts_a_fresh_game_and_pause_freezes_both_clocks() {
        let data = fixture(&[102, 103, 104, 105]);
        let mut s = Session::new(&data, HighScores::default()).unwrap();
        assert_eq!(s.mode, Mode::Cinema(Scene::Opening));
        s.skip(&data).unwrap();
        assert_eq!(s.mode, Mode::Playing);
        s.paused = true;
        for _ in 0..60 {
            assert!(!s.tick(&data, Input::default()).unwrap());
        }
        s.paused = false;
        for _ in 0..5 {
            assert!(!s.tick(&data, Input::default()).unwrap());
        }
        assert_eq!(s.game.clock, Clock::default());
        assert!(s.tick(&data, Input::default()).unwrap());
        assert_eq!(s.game.steps, 1);
    }

    #[test]
    fn tab_advances_one_pose_then_waits_for_a_full_step_on_resume() {
        let data = fixture(&[102, 103, 104, 105, 106]);
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        session.new_game(&data).unwrap();
        let start = session.game.clock.steps();
        for expected in [1, 2] {
            for _ in 0..5 {
                assert!(!session.tick(&data, Input::default()).unwrap());
            }
            session.single_step(&data, Input::default()).unwrap();
            assert!(session.paused);
            assert_eq!(session.game.steps, expected);
            assert_eq!(session.game.clock.steps(), start - expected as u16);
        }
        session.paused = false;
        for _ in 0..5 {
            assert!(!session.tick(&data, Input::default()).unwrap());
        }
        assert!(session.tick(&data, Input::default()).unwrap());
        assert_eq!(session.game.steps, 3);
    }

    #[test]
    fn an_arrow_at_rest_moves_at_the_next_tick_only_with_the_extra() {
        use crate::control::Extras;
        let data = map_data();
        let right = Input {
            right: true,
            ..Input::default()
        };
        for extras in [Extras::default(), Extras::ALL] {
            let mut session = Session::new(&data, HighScores::default()).unwrap();
            session.teleport(&data, 1, 2).unwrap();
            session.game.extras = extras;
            while !session.tick(&data, Input::default()).unwrap() {}
            session.game.player.frame = 15;
            // A single tick after a picture is too soon, even from rest.
            assert!(!session.tick(&data, right).unwrap());
            let steps = session.game.steps;
            assert_eq!(session.tick(&data, right).unwrap(), extras.prompt_start);
            if !extras.prompt_start {
                continue;
            }
            assert_eq!(session.game.steps, steps + 1);
            // The pace starts again from the move, and a held arrow is old.
            session.game.player.frame = 15;
            for _ in 0..5 {
                assert!(!session.tick(&data, right).unwrap());
            }
            assert!(session.tick(&data, right).unwrap());
        }
        // Never in the demonstration.
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        session.mode = Mode::Demo;
        session.game.extras = Extras::ALL;
        session.game.player.frame = 15;
        assert!(!session.prompt_start(&data, right));
    }

    #[test]
    fn dos_speed_shortens_steps_and_scene_pictures_by_one_tick() {
        let data = fixture(&[102, 103, 104]);
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        session.set_speed(Speed::Dos);
        assert_eq!(session.cinema.speed, Speed::Dos);
        session.new_game(&data).unwrap();
        for step in 1..=3 {
            for _ in 0..4 {
                assert!(!session.tick(&data, Input::default()).unwrap());
            }
            assert!(session.tick(&data, Input::default()).unwrap());
            assert_eq!(session.game.steps, step);
        }
        session.title();
        assert_eq!(session.cinema.speed, Speed::Dos);
    }

    #[test]
    fn window_redraws_do_not_change_guard_decisions_or_palette_timing() {
        let data = fixture(&[102, 103, 104]);
        let mut session = Session::new(&data, HighScores::default()).unwrap();
        session.skip(&data).unwrap();
        let mut expected = session.game.clone();
        expected.step(&data, Input::default()).unwrap();
        let mut seed = expected.environment.seed;
        ColourCycle::default().advance(&data.palette, &mut seed);
        for _ in 0..6 {
            session.tick(&data, Input::default()).unwrap();
        }
        assert_eq!(session.game.environment.seed, seed);
        let mut screen = Screen::new(data.palette);
        for _ in 0..3 {
            session.render(&data, &mut screen);
        }
        assert_eq!(session.game.environment.seed, seed);
    }

    #[test]
    fn opening_a_save_restarts_the_level_and_preserves_its_clock_and_counters() {
        let data = fixture(&[102, 103]);
        let mut s = Session::new(&data, HighScores::default()).unwrap();
        let save = SaveGame {
            level: 1,
            hp: 4,
            remaining: 7,
            kills: 12,
            deaths: 5,
            checkpoint: false,
        };
        s.trial_level = None;
        s.open(&data, save).unwrap();
        assert_eq!(s.game.snapshot(), save);
        assert!(s.saved);
        assert_eq!(s.game.player.hp, 4);
        assert!(s.open(&data, SaveGame { hp: 0, ..save }).is_err());
        assert_eq!(s.game.snapshot(), save);
        s.title();
        s.skip(&data).unwrap();
        assert_eq!(s.game.clock, Clock::default());
        assert_eq!(s.game.deaths, 0);
    }
}
