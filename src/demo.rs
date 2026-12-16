//! The title demonstration plays level zero with controls from DATA. Its
//! final duel is live, so either the Prince or the guard can win.
use crate::{
    control::Input,
    data::GameData,
    game::{Game, Status},
};

#[derive(Clone, Debug, Default)]
pub struct Demo {
    time: u16,
    next: usize,
    held: Input,
    death_age: u8,
}

impl Demo {
    /// Returns true when the demonstration should give way to the title.
    pub fn tick(
        &mut self,
        data: &GameData,
        game: &mut Game,
        audio_busy: bool,
    ) -> Result<bool, String> {
        if game.number != 0 || game.player.room == 24 {
            return Ok(true);
        }
        let player = &game.player;
        let input = match game.status {
            Status::Playing if game.kills > 0 => Input {
                left: player.left,
                right: !player.left,
                ..Input::default()
            },
            // Combat decisions run after the room's mechanisms advance.
            Status::Playing if player.sword => Input::default(),
            Status::Playing => self.script(data.animations.table(0x5640, 100), player.left),
            Status::Dead => {
                if matches!(player.frame, 177 | 178 | 185) && (self.death_age != 7 || !audio_busy) {
                    self.death_age = self.death_age.saturating_add(1);
                }
                Input::default()
            }
            _ => return Ok(true),
        };
        game.reset_controls();
        game.step_with_audio(data, input, audio_busy)?;
        Ok(game.player.room == 24 || self.death_age >= 44)
    }

    /// The script is a sequence of (time, command) words. The interpreter
    /// advances at most one entry per tick. Directions are relative to the
    /// character and stay held across commands until an explicit release.
    fn script(&mut self, bytes: &[u8], left: bool) -> Input {
        self.time = self.time.saturating_add(1);
        let entries = bytes.as_chunks::<4>().0;
        if let Some([hi, lo, _, _]) = entries.get(self.next)
            && u16::from_be_bytes([*hi, *lo]) <= self.time
        {
            self.next += 1;
        }
        if let Some([_, _, hi, lo]) = entries.get(self.next.saturating_sub(1)) {
            let code = u16::from_be_bytes([*hi, *lo]);
            match code {
                0 => self.held = Input::default(),
                1 | 2 | 5 => {
                    self.held.left = code != 2;
                    self.held.right = code == 2;
                    if code == 5 {
                        self.held.up = true;
                        self.held.down = false;
                    }
                }
                3 | 4 => {
                    self.held.up = code == 3;
                    self.held.down = code == 4;
                }
                6 | 7 => self.held.shift = code == 6,
                _ => {}
            }
        }
        let mut input = self.held;
        if !left {
            std::mem::swap(&mut input.left, &mut input.right);
        }
        input
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{data::fixture, timing::Clock};

    #[test]
    fn neutral_entry_precedes_a_forward_command_even_when_both_are_due() {
        let bytes = [0, 0, 0, 0, 0, 1, 0, 1, 0, 4, 0, 0];
        let mut demo = Demo::default();
        assert_eq!(demo.script(&bytes, false), Input::default());
        assert!(demo.script(&bytes, false).right);
        assert!(demo.script(&bytes, true).left);
        assert_eq!(demo.script(&bytes, true), Input::default());
    }

    #[test]
    fn catching_a_ledge_keeps_the_jump_held_until_the_release() {
        let bytes = [0, 1, 0, 5, 0, 2, 0, 6, 0, 3, 0, 3, 0, 4, 0, 7, 0, 5, 0, 0];
        let mut demo = Demo::default();
        let jump = Input {
            left: true,
            up: true,
            ..Input::default()
        };
        assert_eq!(demo.script(&bytes, true), jump);
        let grab = Input {
            shift: true,
            ..jump
        };
        assert_eq!(demo.script(&bytes, true), grab);
        assert_eq!(demo.script(&bytes, true), grab);
        assert_eq!(demo.script(&bytes, true), jump);
        assert_eq!(demo.script(&bytes, true), Input::default());
    }

    #[test]
    fn a_defeat_waits_for_the_current_sound_then_returns_without_a_retry_prompt() {
        let data = fixture(&[15]);
        let mut game = Game::start(&data, 1, 3, Clock::default()).unwrap();
        game.number = 0;
        game.player.hp = 0;
        game.player.frame = 185;
        game.status = Status::Dead;
        let mut demo = Demo::default();
        for _ in 0..15 {
            assert!(!demo.tick(&data, &mut game, true).unwrap());
        }
        assert_eq!(demo.death_age, 7);
        for _ in 0..36 {
            assert!(!demo.tick(&data, &mut game, false).unwrap());
        }
        assert!(demo.tick(&data, &mut game, false).unwrap());
    }
}
