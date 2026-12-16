//! Controllers through SDL's gamepad layout. Buttons reach the game as the
//! original keys, so nothing behaves differently from the keyboard.
use pop1mac::control::Input;
use sdl3::{
    GamepadSubsystem,
    gamepad::{Axis, Button, Gamepad},
    joystick::JoystickId,
    keyboard::{Keycode, Scancode},
};

/// The key a button stands for. In a menu or a dialog the bottom face
/// button chooses and the right one goes back, as on a console.
pub fn key_for(button: Button, choosing: bool) -> Option<(Keycode, Scancode)> {
    Some(match button {
        Button::South if choosing => (Keycode::Return, Scancode::Return),
        Button::East if choosing => (Keycode::Escape, Scancode::Escape),
        Button::South | Button::DPadUp => (Keycode::Up, Scancode::Up),
        Button::East | Button::DPadDown => (Keycode::Down, Scancode::Down),
        Button::DPadLeft => (Keycode::Left, Scancode::Left),
        Button::DPadRight => (Keycode::Right, Scancode::Right),
        Button::West | Button::RightShoulder => (Keycode::LShift, Scancode::LShift),
        Button::LeftShoulder => (Keycode::LCtrl, Scancode::LCtrl),
        Button::North => (Keycode::Space, Scancode::Space),
        Button::Start => (Keycode::Escape, Scancode::Escape),
        Button::Back => (Keycode::F10, Scancode::F10),
        _ => return None,
    })
}

// A stick held still near a threshold must not flicker, and up needs a
// firmer push than sideways so running does not turn into a jump.
const SIDE: (i16, i16) = (16_000, 11_000);
const UP: (i16, i16) = (21_000, 15_000);
const DOWN: (i16, i16) = (16_000, 11_000);
const TRIGGER: i16 = 16_000;

fn lean(held: bool, value: i16, (press, release): (i16, i16)) -> bool {
    value > if held { release } else { press }
}

pub struct Pads {
    subsystem: GamepadSubsystem,
    open: Vec<Gamepad>,
    stick: Input,
    /// The controller last used, which pauses the game if unplugged.
    pub used: Option<JoystickId>,
}

impl Pads {
    pub fn new(subsystem: GamepadSubsystem) -> Self {
        Self {
            subsystem,
            open: Vec::new(),
            stick: Input::default(),
            used: None,
        }
    }

    /// Return the controller's name for a notice.
    pub fn add(&mut self, id: JoystickId) -> Option<String> {
        if self.open.iter().any(|pad| pad.id().ok() == Some(id)) {
            return None;
        }
        let pad = self.subsystem.open(id).ok()?;
        let name = pad.name().unwrap_or_else(|| "Controller".into());
        self.open.push(pad);
        Some(name)
    }

    /// Return true when the controller in use went away.
    pub fn remove(&mut self, id: JoystickId) -> bool {
        self.open.retain(|pad| pad.id().ok() != Some(id));
        self.stick = Input::default();
        let was_used = self.used == Some(id);
        if was_used {
            self.used = None;
        }
        was_used
    }

    /// Add what the controllers hold to the keyboard's input.
    pub fn held(&mut self, mut input: Input) -> Input {
        let (mut x, mut y, mut trigger) = (0i16, 0i16, 0i16);
        let strongest = |a: i16, b: i16| {
            if b.unsigned_abs() > a.unsigned_abs() {
                b
            } else {
                a
            }
        };
        for pad in &self.open {
            x = strongest(x, pad.axis(Axis::LeftX));
            y = strongest(y, pad.axis(Axis::LeftY));
            trigger = trigger.max(pad.axis(Axis::TriggerRight));
            input.left |= pad.button(Button::DPadLeft);
            input.right |= pad.button(Button::DPadRight);
            input.up |= pad.button(Button::DPadUp) || pad.button(Button::South);
            input.down |= pad.button(Button::DPadDown) || pad.button(Button::East);
            input.shift |= pad.button(Button::West) || pad.button(Button::RightShoulder);
            let draw = pad.button(Button::LeftShoulder);
            input.shift |= draw;
            input.draw |= draw;
        }
        let stick = &mut self.stick;
        stick.left = lean(stick.left, x.saturating_neg(), SIDE);
        stick.right = lean(stick.right, x, SIDE);
        stick.up = lean(stick.up, y.saturating_neg(), UP);
        stick.down = lean(stick.down, y, DOWN);
        input.left |= stick.left;
        input.right |= stick.right;
        input.up |= stick.up;
        input.down |= stick.down;
        input.shift |= trigger > TRIGGER;
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_stand_for_the_original_keys() {
        assert_eq!(
            key_for(Button::South, false),
            Some((Keycode::Up, Scancode::Up))
        );
        assert_eq!(
            key_for(Button::South, true),
            Some((Keycode::Return, Scancode::Return))
        );
        assert_eq!(
            key_for(Button::East, true),
            Some((Keycode::Escape, Scancode::Escape))
        );
        assert_eq!(
            key_for(Button::West, false),
            Some((Keycode::LShift, Scancode::LShift))
        );
        assert_eq!(key_for(Button::Guide, false), None);
    }

    #[test]
    fn a_stick_near_its_threshold_does_not_flicker() {
        assert!(!lean(false, 15_000, SIDE));
        assert!(lean(false, 17_000, SIDE));
        assert!(lean(true, 12_000, SIDE));
        assert!(!lean(true, 10_000, SIDE));
        // The same push to the side would not yet jump.
        assert!(!lean(false, 17_000, UP));
    }
}
