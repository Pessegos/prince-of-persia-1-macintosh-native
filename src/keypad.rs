//! Shift with the keypad on Windows. While Num Lock is on, Windows answers
//! Shift and a keypad digit with that digit's arrow: it lets go of Shift as
//! the digit goes down and presses it again once the digit is up. The game
//! would lose a careful step with Shift and Num 4 to a run, so here Shift
//! stays held through the digit, as it is under the player's finger.
use sdl3::{
    event::{Event, WindowEvent},
    keyboard::{Mod, Scancode},
};

/// How far apart Windows puts the two, in nanoseconds. Its clock can move on
/// between them, by some 16 ms at a time.
const TOGETHER: u64 = 20_000_000;

#[derive(Default)]
pub struct HeldShift {
    /// The Shifts that came up last, with nothing else since, and when.
    lifted: Vec<(Scancode, u64)>,
    /// Those that came up for a digit.
    held: Vec<Scancode>,
    /// The digits that are down with them.
    digits: Vec<Scancode>,
    /// When the last digit came up, and the Shifts Windows presses again.
    returning: (u64, Vec<Scancode>),
}

impl HeldShift {
    /// The Shifts that count as down although Windows let go of them.
    pub fn held(&self) -> impl Iterator<Item = Scancode> {
        self.held.iter().copied()
    }

    /// Follow the keys. True for a Shift that Windows only presses again,
    /// which is no new press.
    pub fn follow(&mut self, event: &Event) -> bool {
        match *event {
            Event::KeyUp {
                scancode: Some(code),
                timestamp,
                ..
            } if shift(code) => self.lifted.push((code, timestamp)),
            Event::KeyDown {
                scancode: Some(code),
                timestamp,
                ..
            } if shift(code) => {
                self.lifted.clear();
                let (since, returning) = &mut self.returning;
                let soon = timestamp.abs_diff(*since) <= TOGETHER;
                let again = self.held.contains(&code) || soon && returning.contains(&code);
                self.held.retain(|&held| held != code);
                returning.retain(|&held| held != code);
                return again;
            }
            Event::KeyDown {
                scancode: Some(code),
                timestamp,
                keymod,
                ..
            } => {
                let lifted = std::mem::take(&mut self.lifted);
                if !digit(code) {
                    return false;
                }
                if keymod.contains(Mod::NUMMOD) {
                    let together = |&(_, at): &(_, u64)| timestamp.abs_diff(at) <= TOGETHER;
                    let lifted = lifted.into_iter().filter(together);
                    self.held.extend(lifted.map(|(shift, _)| shift));
                }
                if !self.held.is_empty() && !self.digits.contains(&code) {
                    self.digits.push(code);
                }
            }
            Event::KeyUp {
                scancode: Some(code),
                timestamp,
                ..
            } => {
                self.lifted.clear();
                let before = self.digits.len();
                self.digits.retain(|&down| down != code);
                if before > 0 && self.digits.is_empty() {
                    self.returning = (timestamp, std::mem::take(&mut self.held));
                }
            }
            Event::Window {
                win_event: WindowEvent::FocusLost,
                ..
            } => *self = Self::default(),
            _ => (),
        }
        false
    }
}

fn shift(code: Scancode) -> bool {
    matches!(code, Scancode::LShift | Scancode::RShift)
}

/// The keys Num Lock changes.
fn digit(code: Scancode) -> bool {
    (Scancode::Kp1.to_i32()..=Scancode::KpPeriod.to_i32()).contains(&code.to_i32())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Scancode::*;

    const MS: u64 = 1_000_000;

    fn down(code: Scancode, at: u64, keymod: Mod) -> Event {
        Event::KeyDown {
            timestamp: at * MS,
            window_id: 0,
            keycode: None,
            scancode: Some(code),
            keymod,
            repeat: false,
            which: 0,
            raw: 0,
        }
    }

    fn up(code: Scancode, at: u64) -> Event {
        Event::KeyUp {
            timestamp: at * MS,
            window_id: 0,
            keycode: None,
            scancode: Some(code),
            keymod: Mod::NOMOD,
            repeat: false,
            which: 0,
            raw: 0,
        }
    }

    fn held(shift: &HeldShift) -> Vec<Scancode> {
        shift.held().collect()
    }

    #[test]
    fn shift_stays_held_through_a_digit_and_is_no_new_press_after_it() {
        for code in [LShift, RShift] {
            let mut shift = HeldShift::default();
            assert!(!shift.follow(&down(code, 100, Mod::NUMMOD)));
            for at in [200, 400] {
                assert!(!shift.follow(&up(code, at)));
                assert!(!shift.follow(&down(Kp4, at, Mod::NUMMOD)));
                assert_eq!(held(&shift), [code]);
                assert!(!shift.follow(&up(Kp4, at + 90)));
                assert!(shift.follow(&down(code, at + 90, Mod::NUMMOD)));
                assert_eq!(held(&shift), []);
            }
            // Let go and pressed again, it is a press as any other.
            assert!(!shift.follow(&up(code, 600)));
            assert!(!shift.follow(&down(code, 601, Mod::NUMMOD)));
        }
    }

    #[test]
    fn shift_let_go_by_the_player_is_let_go() {
        let start = || {
            let mut shift = HeldShift::default();
            shift.follow(&down(LShift, 100, Mod::NUMMOD));
            shift.follow(&up(LShift, 200));
            shift
        };
        // Well before the digit, with another key between, or with Num Lock
        // off, when Windows leaves Shift alone.
        let mut shift = start();
        shift.follow(&down(Kp4, 240, Mod::NUMMOD));
        assert_eq!(held(&shift), []);
        let mut shift = start();
        shift.follow(&down(Left, 200, Mod::NUMMOD));
        shift.follow(&down(Kp4, 200, Mod::NUMMOD));
        assert_eq!(held(&shift), []);
        let mut shift = start();
        shift.follow(&down(Kp4, 200, Mod::NOMOD));
        assert_eq!(held(&shift), []);
        // During the digit nothing tells, so it ends with it, and a later
        // Shift is a new press.
        let mut shift = start();
        shift.follow(&down(Kp4, 200, Mod::NUMMOD));
        shift.follow(&up(Kp4, 300));
        assert_eq!(held(&shift), []);
        assert!(!shift.follow(&down(LShift, 400, Mod::NUMMOD)));
    }

    #[test]
    fn shift_stays_held_until_the_last_of_several_digits() {
        let mut shift = HeldShift::default();
        shift.follow(&up(LShift, 200));
        shift.follow(&down(Kp4, 200, Mod::NUMMOD));
        shift.follow(&down(Kp8, 250, Mod::NUMMOD));
        shift.follow(&up(Kp4, 300));
        assert_eq!(held(&shift), [LShift]);
        shift.follow(&up(Kp8, 350));
        assert_eq!(held(&shift), []);
        assert!(shift.follow(&down(LShift, 350, Mod::NUMMOD)));
        // Pressed again with a digit still down, it is down for SDL too.
        shift.follow(&up(LShift, 400));
        shift.follow(&down(Kp4, 400, Mod::NUMMOD));
        shift.follow(&down(Kp8, 450, Mod::NUMMOD));
        shift.follow(&up(Kp4, 500));
        assert!(shift.follow(&down(LShift, 500, Mod::NUMMOD)));
        assert_eq!(held(&shift), []);
        shift.follow(&up(Kp8, 550));
        assert!(!shift.follow(&up(LShift, 600)));
        assert!(!shift.follow(&down(LShift, 610, Mod::NUMMOD)));
    }
}
