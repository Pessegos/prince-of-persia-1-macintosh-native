//! The manual challenge is a playable room sequence in LEVL 15. Its
//! questions, bottle positions and letter choices come from the Mac game.
use crate::{
    control::Input,
    data::GameData,
    environment::random_step,
    game::{Game, Status},
    level::Position,
    save::SaveGame,
    scenery::Fill,
    screen::{FULL, Screen},
    sequence::Animations,
    timing::Clock,
};

const LEVEL: u8 = 15;
const BOTTLES: usize = 14;
// DITL 2001 places OK at (118, 80) inside the centred 288 × 108 dialog.
const OK_BUTTON: (i16, i16, i16, i16) = (294, 226, 58, 20);
pub(crate) const EXIT_PLATE: Position = Position { room: 8, tile: 0 };

struct Label {
    position: Position,
    letter: char,
}

struct Question {
    page: u8,
    line: u8,
    word: u8,
    labels: [Label; BOTTLES],
}

impl Question {
    fn choose(globals: &Animations, seed: &mut u32) -> Result<(Self, Position), String> {
        // CODE 2 draws the bottle index before requesting the question
        // from CODE 3. Keep the two draws in the same order.
        let selected = usize::from(random_step(seed, BOTTLES as u32));
        let index = random_step(seed, 40);
        let adjustment = ((index & 7) << 4) | (3 - (index & 3));
        let field = |offset, mask: u8| {
            (globals.table(offset, 40)[usize::from(index)] ^ mask).wrapping_sub(adjustment)
        };
        let page = field(0x6190, 0x55);
        let line = field(0x6168, 0xa3);
        let word = field(0x6140, 0x7c);
        let initial = field(0x6118, 0x69);
        if !(1..=26).contains(&initial) || [page, line, word].iter().any(|n| !(1..=99).contains(n))
        {
            return Err("Invalid manual question".into());
        }
        let rooms = globals.table(0x57d0, BOTTLES);
        let tiles = globals.table(0x57c2, BOTTLES);
        let mut used = [false; 27];
        used[usize::from(initial)] = true;
        let labels = std::array::from_fn(|i| {
            let letter = if i == selected {
                initial
            } else {
                // On a collision the Mac advances through the alphabet,
                // wrapping at Z without consuming another random number.
                let mut candidate = 1 + random_step(seed, 26);
                while used[usize::from(candidate)] {
                    candidate = candidate % 26 + 1;
                }
                used[usize::from(candidate)] = true;
                candidate
            };
            Label {
                position: Position {
                    room: rooms[i],
                    tile: tiles[i],
                },
                letter: char::from(b'A' + letter - 1),
            }
        });
        let position = labels[selected].position;
        Ok((
            Self {
                page,
                line,
                word,
                labels,
            },
            position,
        ))
    }

    fn reference(&self) -> String {
        format!(
            "Page {:>2}, Line {:>2}, Word {:>2}",
            self.page, self.line, self.word
        )
    }

    fn draw(&self, data: &GameData, room: u8, screen: &mut Screen) {
        for label in &self.labels {
            if label.position.room != room {
                continue;
            }
            let col = i16::from(label.position.tile % 10);
            let row = i16::from(label.position.tile / 10);
            data.font.draw(
                screen,
                2 * (32 * col + 26),
                2 * (63 * row + 28),
                &label.letter.to_string(),
                0,
            );
        }
    }

    fn dialog(&self, data: &GameData, screen: &mut Screen) {
        // The original uses a 288 x 108 dialog. Reflow its text to fit the
        // game's bitmap capitals on the colour display.
        let mut rect = |x, y, width, height, colour| {
            screen.fill(
                Fill {
                    x,
                    y,
                    width,
                    height,
                    colour,
                },
                FULL,
            );
        };
        rect(174, 144, 294, 114, 1);
        rect(175, 145, 290, 110, 0);
        rect(177, 147, 286, 106, 1);
        rect(178, 148, 284, 104, 0);
        let (x, y, width, height) = OK_BUTTON;
        rect(x, y, width, height, 1);
        rect(x + 2, y + 2, width - 4, height - 4, 0);
        let lines = [
            "Drink the potion matching".to_owned(),
            format!("the first letter of word {}", self.word),
            format!("on line {} of page {}", self.line, self.page),
            "of the manual.".to_owned(),
        ];
        for (i, text) in lines.iter().enumerate() {
            data.font.center(screen, 166 + 17 * i as i16, text, 1);
        }
        let label_x = x + (width - data.font.width("OK")) / 2;
        data.font.draw(screen, label_x, y + 16, "OK", 1);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Closing,
    WaitingForSound,
    Prompt,
    Playing,
    Passed,
}

pub struct Trial {
    destination: SaveGame,
    question: Question,
    phase: Phase,
    show_reference: bool,
    opening_cue_consumed: bool,
    death_age: u8,
    timeout: Option<u8>,
}

impl Trial {
    /// Hold the destination and its campaign clock until the Prince has
    /// actually climbed the exit stairs.
    pub fn begin(
        data: &GameData,
        destination: SaveGame,
        mut seed: u32,
    ) -> Result<(Self, Game), String> {
        let (question, position) = Question::choose(&data.animations, &mut seed)?;
        let mut game = Game::start_seeded(
            data,
            LEVEL,
            destination.hp,
            Clock::from_steps(destination.remaining),
            seed,
        )?;
        for (i, label) in question.labels.iter().enumerate() {
            if question.labels[..i]
                .iter()
                .any(|l| l.position == label.position)
                || !game
                    .level
                    .tile(label.position)
                    .is_some_and(|t| t.kind == 10 && t.modifier >> 5 == 5)
            {
                return Err("Invalid manual challenge potion layout".into());
            }
        }
        // Both types have identical artwork. The normal drinking animation
        // dispatches the effect, including the remote plate in room eight.
        game.level
            .tile_mut(position)
            .ok_or("Missing manual challenge potion")?
            .modifier = 6 << 5;
        game.kills = destination.kills;
        game.deaths = destination.deaths;
        let trial = Self {
            destination,
            question,
            phase: Phase::Closing,
            show_reference: true,
            opening_cue_consumed: false,
            death_age: 0,
            timeout: None,
        };
        Ok((trial, game))
    }

    pub fn prompt(&self) -> bool {
        self.phase == Phase::Prompt
    }

    pub fn ok_button(x: i16, y: i16) -> bool {
        let (left, top, width, height) = OK_BUTTON;
        (left..left + width).contains(&x) && (top..top + height).contains(&y)
    }

    pub fn dismiss(&mut self) {
        if self.prompt() {
            self.phase = Phase::Playing;
        }
    }

    /// The Mac checks for the end of the entrance sound *after* submitting
    /// this step's effects. Muting effects therefore shows the dialog sooner.
    pub fn after_audio(&mut self, audio_busy: bool) {
        if self.phase == Phase::WaitingForSound && !audio_busy {
            self.phase = Phase::Prompt;
        }
    }

    pub fn step(
        &mut self,
        data: &GameData,
        game: &mut Game,
        input: Input,
        audio_busy: bool,
    ) -> Result<(), String> {
        if self.prompt() || self.phase == Phase::Passed {
            game.sounds.clear();
            return Ok(());
        }
        // In this level the death pose has a short silent countdown. There
        // is no retry prompt or death music.
        if game.status == Status::Dead && matches!(game.player.frame, 177 | 178 | 185) {
            game.sounds.clear();
            game.steps = game.steps.wrapping_add(1);
            game.environment
                .tick(&mut game.level, None, None, &mut game.sounds);
            self.death_age = self.death_age.saturating_add(1);
            if self.death_age > 7 && !audio_busy && self.timeout.is_none() {
                self.timeout = Some(36);
            }
            if let Some(timer) = &mut self.timeout {
                // CODE 3 checks the result before updating the display timer.
                // An input ends the trial now, expiry on the following step.
                if *timer == 0 || input != Input::default() {
                    game.status = Status::ReturnToTitle;
                } else {
                    *timer -= 1;
                }
            }
            return Ok(());
        }

        // Opening a level 1 save arms its music before the trial. CODE 4
        // $0320 clears the cue silently on a crouch in any other level.
        if self.destination.level == 1
            && game.player.frame == 109
            && !matches!(game.player.action, 4 | 5)
        {
            self.opening_cue_consumed = true;
        }
        game.step_with_audio(data, input, audio_busy)?;
        if game.status == Status::Complete {
            self.phase = Phase::Passed;
        } else if game.status == Status::Playing {
            if self.phase == Phase::Closing && game.sounds.contains(&5014) {
                self.phase = Phase::WaitingForSound;
            }
            if game.environment.pressed(EXIT_PLATE) {
                self.show_reference = false;
            }
        }
        Ok(())
    }

    pub fn render(&self, data: &GameData, game: &Game, screen: &mut Screen) {
        // CODE 3, $1438 draws the letters behind the Prince, including
        // the frames where he bends down to pick up a bottle.
        screen.render_scene(data, game, |screen| {
            self.question.draw(data, game.player.room, screen);
        });
        // CODE 4 gives this status line a much longer life than a level title.
        if self.show_reference && game.steps < 30_000 {
            data.font.center(screen, 399, &self.question.reference(), 0);
        }
        if self.prompt() {
            self.question.dialog(data, screen);
        }
    }

    pub fn resume(&self, data: &GameData) -> Result<Game, String> {
        self.resume_seeded(data, 0x1234_5678)
    }

    pub(crate) fn resume_seeded(&self, data: &GameData, seed: u32) -> Result<Game, String> {
        if self.phase != Phase::Passed {
            return Err("Manual challenge is still active".into());
        }
        let mut game = Game::restore_seeded(data, self.destination, seed)?;
        if self.opening_cue_consumed {
            game.skip_opening_cue();
        }
        Ok(game)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::data::fixture;

    pub(crate) fn challenge(initial: u8) -> GameData {
        let mut data = fixture(&[102]);
        let mut globals = data.animations.table(0x69e8, 0x69e8).to_vec();
        let end = globals.len();
        globals[end - 0x74 + 5] = 1;
        data.levels.resize(16, data.levels[1].clone());
        for i in 0..BOTTLES {
            globals[end - 0x57d0 + i] = 2;
            globals[end - 0x57c2 + i] = i as u8;
            let position = Position {
                room: 2,
                tile: i as u8,
            };
            let tile = data.levels[15].tile_mut(position).unwrap();
            tile.kind = 10;
            tile.modifier = 5;
        }
        // Every slot encodes the same invented question.
        for i in 0..40 {
            let adjustment = (i % 8 * 16 + 3 - i % 4) as u8;
            globals[end - 0x6190 + i] = (12 + adjustment) ^ 0x55;
            globals[end - 0x6168 + i] = (8 + adjustment) ^ 0xa3;
            globals[end - 0x6140 + i] = (3 + adjustment) ^ 0x7c;
            globals[end - 0x6118 + i] = (initial + adjustment) ^ 0x69;
        }
        let zeros = globals
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|w| **w == [0, 0])
            .count();
        data.animations = Animations::parse(&globals, &vec![0; 2 * zeros]).unwrap();
        data
    }

    fn destination() -> SaveGame {
        SaveGame {
            level: 2,
            hp: 4,
            remaining: 41000,
            kills: 1,
            deaths: 2,
            checkpoint: false,
        }
    }

    #[test]
    fn ok_button_matches_the_dialog_item_bounds() {
        assert!(Trial::ok_button(294, 226));
        assert!(Trial::ok_button(351, 245));
        for (x, y) in [(293, 235), (352, 235), (320, 225), (320, 246)] {
            assert!(!Trial::ok_button(x, y));
        }
    }

    #[test]
    fn labels_are_distinct_and_match_the_potions() {
        let data = challenge(26);
        let mut slots = [false; BOTTLES];
        for seed in 0..128 {
            let (trial, game) = Trial::begin(&data, destination(), seed).unwrap();
            assert_eq!(trial.question.reference(), "Page 12, Line  8, Word  3");
            let mut letters = std::collections::BTreeSet::new();
            for label in &trial.question.labels {
                assert!(label.letter.is_ascii_uppercase() && letters.insert(label.letter));
                let kind = game.level.tile(label.position).unwrap().modifier >> 5;
                if label.letter == 'Z' {
                    slots[usize::from(label.position.tile)] = true;
                    assert_eq!(kind, 6);
                } else {
                    assert_eq!(kind, 5);
                }
            }
        }
        assert!(slots.iter().all(|&s| s));
    }

    #[test]
    fn invalid_question_or_missing_bottle_prevents_entry() {
        assert!(Trial::begin(&challenge(0), destination(), 7).is_err());
        let mut data = challenge(1);
        data.levels[15]
            .tile_mut(Position { room: 2, tile: 4 })
            .unwrap()
            .kind = 0;
        assert!(Trial::begin(&data, destination(), 7).is_err());
    }

    #[test]
    fn prompt_waits_for_sound_then_freezes_the_room() {
        let data = challenge(1);
        let (mut trial, mut game) = Trial::begin(&data, destination(), 1).unwrap();
        trial.phase = Phase::WaitingForSound;
        trial.after_audio(true);
        assert!(!trial.prompt());
        trial.after_audio(false);
        assert!(trial.prompt());
        trial
            .step(
                &data,
                &mut game,
                Input {
                    left: true,
                    ..Input::default()
                },
                false,
            )
            .unwrap();
        assert_eq!(game.steps, 0);
        trial.dismiss();
        assert!(!trial.prompt());
        assert!(trial.resume(&data).is_err());
        trial.phase = Phase::Passed;
        assert_eq!(trial.resume(&data).unwrap().snapshot(), destination());
    }

    #[test]
    fn a_crouch_in_the_challenge_consumes_the_level_one_opening_cue() {
        let data = challenge(1);
        let down = Input {
            down: true,
            ..Input::default()
        };
        let save = SaveGame {
            level: 1,
            ..destination()
        };
        for crouched in [false, true] {
            let (mut trial, mut game) = Trial::begin(&data, save, 1).unwrap();
            if crouched {
                game.player.frame = 109;
                trial.step(&data, &mut game, down, false).unwrap();
                assert!(!game.sounds.contains(&5025));
            }
            trial.phase = Phase::Passed;
            let mut resumed = trial.resume(&data).unwrap();
            resumed.player.frame = 109;
            resumed.step(&data, down).unwrap();
            assert_eq!(resumed.sounds.contains(&5025), !crouched);
        }
    }

    #[test]
    fn terminal_pose_waits_seven_steps_then_a_short_countdown_without_retry_music() {
        let data = challenge(1);
        let (mut trial, mut game) = Trial::begin(&data, destination(), 1).unwrap();
        game.status = Status::Dead;
        game.player.frame = 185;
        for _ in 0..43 {
            trial
                .step(&data, &mut game, Input::default(), false)
                .unwrap();
            assert_eq!(game.status, Status::Dead);
            assert!(game.sounds.is_empty());
        }
        trial
            .step(&data, &mut game, Input::default(), false)
            .unwrap();
        assert_eq!(game.status, Status::ReturnToTitle);
        assert_eq!(game.clock.steps(), destination().remaining);
        assert!(trial.resume(&data).is_err());
    }
}
