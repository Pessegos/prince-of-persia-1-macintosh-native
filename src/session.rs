//! Title, demonstration and campaign flow on the Macintosh 60 Hz clock.
use crate::{
    cinema::{Cinema, Scene},
    control::Input,
    data::GameData,
    demo::Demo,
    font::Hud,
    game::{Game, Status},
    mixer::Mixer,
    save::{HighScores, SaveGame, Score},
    screen::Screen,
    timing::{Clock, Pacer},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Cinema(Scene),
    Demo,
    Playing,
    EnterName,
}

pub struct Session {
    pub game: Game,
    pub mode: Mode,
    pub hud: Hud,
    pub mixer: Mixer,
    pub paused: bool,
    pub saved: bool,
    pub sounds: bool,
    pub music: bool,
    pub scores: HighScores,
    pub name: String,
    cinema: Cinema,
    demo: Demo,
    pacer: Pacer,
    ticks: u64,
}

impl Session {
    pub fn new(data: &GameData, scores: HighScores) -> Result<Self, String> {
        let mut cinema = Cinema::start(Scene::Opening);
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
            scores,
            name: String::new(),
            cinema,
            demo: Demo::default(),
            pacer: Pacer::default(),
            ticks: 0,
        })
    }

    pub fn audio(&mut self, sounds: bool, music: bool) {
        self.sounds = sounds;
        self.music = music;
        self.mixer.set_enabled(sounds, music);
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

    fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.ticks = 0;
        self.pacer = Pacer::default();
        self.paused = false;
        self.mixer.stop();
        if let Mode::Cinema(scene) = mode {
            self.cinema = Cinema::start(scene);
            self.cinema.enable_scores(!self.scores.visible().is_empty());
        }
    }

    pub fn title(&mut self) {
        self.set_mode(Mode::Cinema(Scene::Opening));
    }

    pub fn new_game(&mut self, data: &GameData) -> Result<(), String> {
        self.game = Game::new(data)?;
        self.hud.enter(&self.game);
        self.saved = false;
        self.set_mode(Mode::Playing);
        Ok(())
    }

    pub fn open(&mut self, data: &GameData, save: SaveGame) -> Result<(), String> {
        self.game = Game::restore(data, save)?;
        self.hud.enter(&self.game);
        self.saved = true;
        self.set_mode(Mode::Playing);
        Ok(())
    }

    pub fn retry(&mut self, data: &GameData) -> Result<(), String> {
        if self.mode == Mode::Playing && !self.game.clock.expired() {
            self.game.retry(data)?;
            self.hud.enter(&self.game);
            self.set_mode(Mode::Playing);
        }
        Ok(())
    }

    pub fn skip(&mut self, data: &GameData) -> Result<(), String> {
        match self.mode {
            Mode::Cinema(Scene::Opening) | Mode::Demo => self.new_game(data)?,
            Mode::Cinema(Scene::Interlude { .. }) => self.set_mode(Mode::Playing),
            Mode::Cinema(Scene::Victory) => self.finish(),
            Mode::Cinema(Scene::TimeUp) => self.title(),
            _ => (),
        }
        Ok(())
    }

    fn finish(&mut self) {
        if self.scores.qualifies(self.game.clock.steps()) {
            self.name.clear();
            self.set_mode(Mode::EnterName);
        } else {
            self.title();
        }
    }

    pub fn score(&self) -> Result<Score, String> {
        let mut save = self.game.snapshot();
        save.hp = self.game.player.max_hp;
        Score::new(self.name.trim(), &save, self.sounds, self.music)
    }

    /// Advance one TickCount tick. Return true when the picture changes.
    pub fn tick(&mut self, data: &GameData, input: Input) -> Result<bool, String> {
        if self.paused || self.mode == Mode::EnterName {
            return Ok(false);
        }
        if let Mode::Cinema(scene) = self.mode {
            let done = self.cinema.tick(data, self.mixer.busy())?;
            for sound in self.cinema.sounds.drain(..) {
                self.mixer.play(data, sound);
            }
            if done {
                match scene {
                    Scene::Opening => {
                        self.game = Game::start(data, 0, 4, Clock::default())?;
                        self.demo = Demo::default();
                        self.set_mode(Mode::Demo);
                    }
                    Scene::Interlude { .. } => self.set_mode(Mode::Playing),
                    Scene::TimeUp => self.title(),
                    Scene::Victory => self.finish(),
                }
            }
            return Ok(true);
        }
        self.ticks += 1;
        if !self.pacer.ready_tick(self.ticks, self.game.player.sword) {
            return Ok(false);
        }
        if self.mode == Mode::Demo {
            if self.demo.tick(data, &mut self.game, self.mixer.busy())? {
                self.title();
            } else {
                self.mixer.trigger(data, &self.game.sounds);
            }
            return Ok(true);
        }
        let previous = self.game.number;
        self.game.step_with_audio(data, input, self.mixer.busy())?;
        self.mixer.trigger(data, &self.game.sounds);
        self.hud.step(&self.game);
        match self.game.status {
            Status::Complete => self.set_mode(Mode::Cinema(Scene::Victory)),
            Status::TimeUp => self.set_mode(Mode::Cinema(Scene::TimeUp)),
            Status::ReturnToTitle => self.title(),
            Status::Playing if previous != self.game.number => {
                self.saved = false;
                if let Some(scene) = Scene::before(self.game.number, self.game.clock.minutes()) {
                    self.set_mode(Mode::Cinema(scene));
                }
            }
            _ => (),
        }
        Ok(true)
    }

    pub fn render(&self, data: &GameData, screen: &mut Screen) {
        match self.mode {
            Mode::Cinema(_) => {
                self.cinema.render(data, screen);
                if self.cinema.show_scores() {
                    for (i, score) in self.scores.visible().iter().enumerate() {
                        let time = format!("{:>2}:{:02}", score.minutes, score.seconds);
                        let y = 190 + i as i16 * 20;
                        data.font.draw(screen, 145, y, &score.name, 0);
                        data.font
                            .draw(screen, 495 - data.font.width(&time), y, &time, 0);
                    }
                }
            }
            Mode::Demo => screen.render(data, &self.game),
            Mode::Playing => {
                screen.render(data, &self.game);
                self.hud.render(screen, data, &self.game, self.paused);
            }
            Mode::EnterName => {
                screen.palette = data.palette;
                screen.pixels.fill(1);
                data.font.center(screen, 182, "Enter your name", 0);
                data.font.center(screen, 212, &format!("{}_", self.name), 0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture;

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
