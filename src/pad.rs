//! Controllers through SDL's gamepad layout. The buttons the player chose
//! stand for the game's keys, so nothing behaves differently from the
//! keyboard. In the menus the bottom face button chooses and the right one
//! goes back, as on a console.
use crate::bindings::{BUTTON_SLOTS, Buttons, PAD_ACTS, Pad, Style};
use pop1mac::control::Input;
use sdl3::{
    GamepadSubsystem,
    gamepad::{Axis, Button, Gamepad},
    joystick::JoystickId,
    keyboard::{Keycode, Scancode},
};
use std::time::{Duration, Instant};

/// The key a button stands for in the menus, the map and the game's own
/// dialogs. Menu (Start) opens and closes the game menu, as F1 does, and
/// the shoulder buttons turn pages, as in the PoP2 port.
pub fn menu_key(button: Button) -> Option<(Keycode, Scancode)> {
    Some(match button {
        Button::South => (Keycode::Return, Scancode::Return),
        Button::East => (Keycode::Escape, Scancode::Escape),
        Button::LeftShoulder => (Keycode::PageUp, Scancode::PageUp),
        Button::RightShoulder => (Keycode::PageDown, Scancode::PageDown),
        Button::DPadUp => (Keycode::Up, Scancode::Up),
        Button::DPadDown => (Keycode::Down, Scancode::Down),
        Button::DPadLeft => (Keycode::Left, Scancode::Left),
        Button::DPadRight => (Keycode::Right, Scancode::Right),
        Button::Start => (Keycode::F1, Scancode::F1),
        _ => return None,
    })
}

/// Keep a button pressed between two steps of the game, as a key is.
pub fn latch(pad: Pad, buttons: &Buttons, input: &mut Input) {
    match pad {
        Pad::Button(Button::DPadLeft) => input.left = true,
        Pad::Button(Button::DPadRight) => input.right = true,
        Pad::Button(Button::DPadUp) => input.up = true,
        Pad::Button(Button::DPadDown) => input.down = true,
        _ => {
            if let Some(act) = buttons.action(pad) {
                act.hold(input);
            }
        }
    }
}

/// What a button does in the Hall of Fame's name dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Naming {
    Edit,
    Submit,
    Cancel,
}

/// The letters a controller writes, in the order Up goes through them.
const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 .-'";

/// The buttons that write a name, and so act again while held.
pub fn writes(button: Button) -> bool {
    matches!(
        button,
        Button::DPadUp | Button::DPadDown | Button::DPadLeft | Button::DPadRight | Button::West
    )
}

/// Write a name with the D-pad, one letter at a time as on an arcade
/// machine: Up and Down change the last letter, Right adds one, Left or X
/// takes one away. A or Menu chooses OK and B Cancel.
pub fn name_button(button: Button, name: &mut String, limit: usize) -> Option<Naming> {
    let step = |c: char, by: isize| {
        let letters: Vec<char> = LETTERS.chars().collect();
        let count = letters.len() as isize;
        letters.iter().position(|&l| l == c).map_or('A', |at| {
            letters[(at as isize + by).rem_euclid(count) as usize]
        })
    };
    match button {
        Button::South | Button::Start => return Some(Naming::Submit),
        Button::East => return Some(Naming::Cancel),
        Button::DPadUp | Button::DPadDown => {
            let by = if button == Button::DPadUp { 1 } else { -1 };
            match name.pop() {
                Some(last) => name.push(step(last, by)),
                None => name.push('A'),
            }
        }
        Button::DPadRight => {
            if name.chars().count() < limit {
                // A name goes on in small letters after its capital.
                let next = match name.chars().last() {
                    Some(last) if last.is_ascii_alphabetic() => 'a',
                    _ => 'A',
                };
                name.push(next);
            }
        }
        Button::DPadLeft | Button::West => {
            name.pop();
        }
        _ => return None,
    }
    Some(Naming::Edit)
}

/// A direction held in a menu moves again after a pause, then quickly, as
/// in the PoP2 port.
const REPEAT_DELAY: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(80);

/// The direction held in a menu and when it moves again.
#[derive(Default)]
pub struct Repeat(Option<(Button, Instant)>);

impl Repeat {
    /// A press in a menu: a direction will repeat while it is held.
    pub fn start(&mut self, button: Button, now: Instant) {
        self.0 = D_PAD
            .contains(&button)
            .then_some((button, now + REPEAT_DELAY));
    }

    pub fn stop(&mut self) {
        self.0 = None;
    }

    /// Whether a direction was still held at the last look.
    pub fn holding(&self) -> bool {
        self.0.is_some()
    }

    /// The direction to move again now, if it is still `held`.
    pub fn due(&mut self, now: Instant, held: impl Fn(Button) -> bool) -> Option<Button> {
        let (button, at) = self.0?;
        if !held(button) {
            self.0 = None;
            return None;
        }
        if now < at {
            return None;
        }
        self.0 = Some((button, now + REPEAT_EVERY));
        Some(button)
    }
}

/// Clicking both sticks at once starts the level again.
const CLICKS: [Button; 2] = [Button::LeftStick, Button::RightStick];
const RESTART_AFTER: Duration = Duration::from_millis(500);

/// Both sticks of one controller held in, which starts the level again
/// after half a second, as in the PoP2 port.
#[derive(Default)]
pub struct RestartHold {
    /// The controllers that held both at the last look: each hold counts
    /// once, and only from a press made while the level can start again.
    held: Vec<JoystickId>,
    since: Option<(JoystickId, Instant)>,
}

impl RestartHold {
    /// How far the hold has come, in percent: at 100 the level starts again.
    /// `clicked` are the controllers with both sticks in.
    pub fn update(&mut self, clicked: Vec<JoystickId>, ready: bool, now: Instant) -> Option<u8> {
        let fresh = clicked.iter().find(|id| !self.held.contains(id)).copied();
        self.since = match self.since {
            _ if !ready => None,
            Some((id, at)) if clicked.contains(&id) => Some((id, at)),
            _ => fresh.map(|id| (id, now)),
        };
        self.held = clicked;
        let (_, at) = self.since?;
        let held = now.saturating_duration_since(at);
        let percent = (held.as_millis() * 100 / RESTART_AFTER.as_millis()).min(100);
        if percent == 100 {
            self.since = None;
        }
        Some(percent as u8)
    }
}

// A stick held still near a threshold must not flicker, and up needs a
// firmer push than sideways so running does not turn into a jump.
const SIDE: (i16, i16) = (16_000, 11_000);
const UP: (i16, i16) = (21_000, 15_000);
const DOWN: (i16, i16) = (16_000, 11_000);
const TRIGGER: (i16, i16) = (16_000, 11_000);

fn lean(held: bool, value: i16, (press, release): (i16, i16)) -> bool {
    value > if held { release } else { press }
}

/// Whether a stick leans the way of a D-pad direction.
fn leans(stick: Input, button: Button) -> bool {
    match button {
        Button::DPadLeft => stick.left,
        Button::DPadRight => stick.right,
        Button::DPadUp => stick.up,
        Button::DPadDown => stick.down,
        _ => false,
    }
}

fn leans_pad(stick: Input, chosen: Pad) -> bool {
    matches!(chosen, Pad::Button(button) if leans(stick, button))
}

const D_PAD: [Button; 4] = [
    Button::DPadLeft,
    Button::DPadRight,
    Button::DPadUp,
    Button::DPadDown,
];

/// Whether a controller holds a button down or a trigger pulled.
fn down(pad: &Gamepad, chosen: Pad) -> bool {
    match chosen {
        Pad::Button(button) => pad.button(button),
        Pad::LeftTrigger => pad.axis(Axis::TriggerLeft) > TRIGGER.0,
        Pad::RightTrigger => pad.axis(Axis::TriggerRight) > TRIGGER.0,
    }
}

/// The trigger a movement pulls past its threshold, if any.
pub fn pulled(axis: Axis, value: i16) -> Option<Pad> {
    match axis {
        Axis::TriggerLeft if value > TRIGGER.0 => Some(Pad::LeftTrigger),
        Axis::TriggerRight if value > TRIGGER.0 => Some(Pad::RightTrigger),
        _ => None,
    }
}

/// Forget the inputs in `spent` that are no longer held.
pub fn let_go<T: PartialEq>(spent: &mut Vec<T>, held: impl Fn(&T) -> bool) {
    spent.retain(held);
}

/// Note an input that must not reach the game until it is let go.
pub fn spend<T: PartialEq>(spent: &mut Vec<T>, input: T) {
    if !spent.contains(&input) {
        spent.push(input);
    }
}

/// The controllers as they are held now, for the drawn one to follow: their
/// buttons, and each stick and trigger pushed furthest, from -1 to 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    pub buttons: Vec<Button>,
    pub sticks: [(f32, f32); 2],
    pub triggers: [f32; 2],
}

pub struct Pads {
    subsystem: GamepadSubsystem,
    open: Vec<Gamepad>,
    stick: Input,
    /// The left stick as the menus see it, from its movements.
    aim: Input,
    /// The left and right triggers, pulled past their threshold.
    triggers: [bool; 2],
    /// The controller last used, which pauses the game if unplugged.
    pub used: Option<JoystickId>,
}

impl Pads {
    pub fn new(subsystem: GamepadSubsystem) -> Self {
        Self {
            subsystem,
            open: Vec::new(),
            stick: Input::default(),
            aim: Input::default(),
            triggers: [false; 2],
            used: None,
        }
    }

    /// Whose letters the controller's buttons carry.
    pub fn style(&self) -> Style {
        self.open.first().map_or(Style::Xbox, |pad| {
            Style::of(pad.r#type(), &pad.name().unwrap_or_default())
        })
    }

    /// The D-pad direction the left stick has just been pushed to, for the
    /// menus. The stick moves the Prince through `held` instead.
    pub fn aim(&mut self, axis: Axis, value: i16) -> Option<Button> {
        let aim = &mut self.aim;
        let (towards, away, forward, back) = match axis {
            Axis::LeftX => (
                &mut aim.right,
                &mut aim.left,
                Button::DPadRight,
                Button::DPadLeft,
            ),
            Axis::LeftY => (&mut aim.down, &mut aim.up, Button::DPadDown, Button::DPadUp),
            _ => return None,
        };
        let was = (*towards, *away);
        *towards = lean(*towards, value, SIDE);
        *away = lean(*away, value.saturating_neg(), SIDE);
        if *towards && !was.0 {
            Some(forward)
        } else if *away && !was.1 {
            Some(back)
        } else {
            None
        }
    }

    /// Whether a D-pad direction is held, on the pad or with the stick.
    pub fn holds(&self, button: Button) -> bool {
        self.open.iter().any(|pad| pad.button(button)) || leans(self.aim, button)
    }

    /// The controllers with both sticks clicked in.
    pub fn clicked(&self) -> Vec<JoystickId> {
        let both = |pad: &&Gamepad| CLICKS.iter().all(|&click| pad.button(click));
        let clicked = self.open.iter().filter(both);
        clicked.filter_map(|pad| pad.id().ok()).collect()
    }

    /// Whether this press is the second stick's of a restart, and so does
    /// nothing else.
    pub fn completes_restart(&self, pressed: Pad) -> bool {
        matches!(pressed, Pad::Button(button) if CLICKS.contains(&button))
            && !self.clicked().is_empty()
    }

    /// The name of a controller still connected, for the Controls page.
    pub fn name(&self) -> Option<String> {
        let pad = self.open.first()?;
        Some(pad.name().unwrap_or_else(|| "Controller".into()))
    }

    /// A trigger pulled past its threshold counts as a button pressed.
    pub fn trigger(&mut self, axis: Axis, value: i16) -> Option<Pad> {
        let (index, pad) = match axis {
            Axis::TriggerLeft => (0, Pad::LeftTrigger),
            Axis::TriggerRight => (1, Pad::RightTrigger),
            _ => return None,
        };
        let was = self.triggers[index];
        self.triggers[index] = lean(was, value, TRIGGER);
        (self.triggers[index] && !was).then_some(pad)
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
        self.aim = Input::default();
        self.triggers = [false; 2];
        let was_used = self.used == Some(id);
        if was_used {
            self.used = None;
        }
        was_used
    }

    /// Everything held now, on any controller.
    pub fn state(&self) -> Held {
        let buttons = Pad::every().filter_map(|pad| match pad {
            Pad::Button(button) => Some(button),
            _ => None,
        });
        let axis = |axis| {
            let values = self.open.iter().map(|pad| pad.axis(axis));
            let strongest = values.max_by_key(|value| value.unsigned_abs());
            (f32::from(strongest.unwrap_or(0)) / f32::from(i16::MAX)).max(-1.0)
        };
        Held {
            buttons: buttons
                .chain(D_PAD)
                .chain([Button::Guide])
                .filter(|&button| self.open.iter().any(|pad| pad.button(button)))
                .collect(),
            sticks: [
                (axis(Axis::LeftX), axis(Axis::LeftY)),
                (axis(Axis::RightX), axis(Axis::RightY)),
            ],
            triggers: [axis(Axis::TriggerLeft), axis(Axis::TriggerRight)],
        }
    }

    /// Every button and trigger held down now, on any controller, with
    /// the stick as the D-pad.
    pub fn pressed(&self) -> Vec<Pad> {
        let every = D_PAD.into_iter().map(Pad::Button).chain(Pad::every());
        every
            .filter(|&chosen| {
                self.open.iter().any(|pad| down(pad, chosen)) || leans_pad(self.stick, chosen)
            })
            .collect()
    }

    /// Add what the controllers hold to the keyboard's input: the D-pad and
    /// the left stick move, the other buttons do what the player chose.
    /// Buttons in `spent` were pressed for a menu or a scene: they count
    /// again only once let go.
    /// A stick pushed in a menu counts as its D-pad direction there.
    pub fn held(&mut self, mut input: Input, buttons: &Buttons, spent: &mut Vec<Pad>) -> Input {
        let (mut x, mut y) = (0i16, 0i16);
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
        }
        let stick = &mut self.stick;
        stick.left = lean(stick.left, x.saturating_neg(), SIDE);
        stick.right = lean(stick.right, x, SIDE);
        stick.up = lean(stick.up, y.saturating_neg(), UP);
        stick.down = lean(stick.down, y, DOWN);
        let stick = self.stick;
        let holds =
            |chosen: Pad| self.open.iter().any(|pad| down(pad, chosen)) || leans_pad(stick, chosen);
        let_go(spent, |&chosen| holds(chosen));
        let pressed = |chosen: Pad| !spent.contains(&chosen) && holds(chosen);
        input.left |= pressed(Pad::Button(Button::DPadLeft));
        input.right |= pressed(Pad::Button(Button::DPadRight));
        input.up |= pressed(Pad::Button(Button::DPadUp));
        input.down |= pressed(Pad::Button(Button::DPadDown));
        for act in PAD_ACTS {
            if (0..BUTTON_SLOTS).any(|slot| buttons.get(act, slot).is_some_and(pressed)) {
                act.hold(&mut input);
            }
        }
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::Act;
    use pop1mac::control::Jump;

    #[test]
    fn menu_buttons_choose_go_back_and_close_the_menu() {
        assert_eq!(
            menu_key(Button::South),
            Some((Keycode::Return, Scancode::Return))
        );
        assert_eq!(
            menu_key(Button::East),
            Some((Keycode::Escape, Scancode::Escape))
        );
        assert_eq!(menu_key(Button::Start), Some((Keycode::F1, Scancode::F1)));
        assert_eq!(menu_key(Button::Guide), None);
    }

    #[test]
    fn chosen_buttons_and_the_d_pad_latch_the_original_keys() {
        let buttons = Buttons::default();
        let mut input = Input::default();
        latch(Pad::Button(Button::South), &buttons, &mut input);
        latch(Pad::Button(Button::DPadLeft), &buttons, &mut input);
        latch(Pad::RightTrigger, &buttons, &mut input);
        assert_eq!(
            input,
            Input {
                up: true,
                left: true,
                shift: true,
                ..Input::default()
            }
        );
        latch(Pad::Button(Button::West), &buttons, &mut input);
        assert!(input.draw);
        let mut buttons = buttons;
        let south = Pad::Button(Button::South);
        assert!(buttons.set(Act::JumpForward, 0, south).is_ok());
        let mut input = Input::default();
        latch(Pad::Button(Button::South), &buttons, &mut input);
        assert!(input.jump == Some(Jump::Forward) && !input.up);
    }

    #[test]
    fn the_d_pad_writes_a_name_letter_by_letter() {
        let mut name = String::new();
        let mut press = |button| name_button(button, &mut name, 4);
        assert_eq!(press(Button::DPadUp), Some(Naming::Edit));
        press(Button::DPadUp);
        press(Button::DPadRight);
        press(Button::DPadDown);
        assert_eq!(name, "BZ");
        let mut name = String::from("A");
        name_button(Button::DPadDown, &mut name, 4);
        assert_eq!(name, "'", "Down from A goes round to the last letter");
        let mut name = String::from("Pr");
        for button in [Button::DPadRight, Button::DPadRight, Button::DPadRight] {
            name_button(button, &mut name, 4);
        }
        assert_eq!(name, "Praa", "a name stops at its limit");
        name_button(Button::West, &mut name, 4);
        name_button(Button::DPadLeft, &mut name, 4);
        assert_eq!(name, "Pr");
        name.push('é');
        name_button(Button::DPadUp, &mut name, 4);
        assert_eq!(
            name, "PrA",
            "a letter typed on the keyboard starts again at A"
        );
        assert_eq!(
            name_button(Button::South, &mut name, 4),
            Some(Naming::Submit)
        );
        assert_eq!(
            name_button(Button::Start, &mut name, 4),
            Some(Naming::Submit)
        );
        assert_eq!(
            name_button(Button::East, &mut name, 4),
            Some(Naming::Cancel)
        );
        assert_eq!(name_button(Button::North, &mut name, 4), None);
    }

    #[test]
    fn a_direction_held_in_a_menu_repeats_after_a_pause() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut repeat = Repeat::default();
        repeat.start(Button::DPadDown, start);
        let held = |button| button == Button::DPadDown;
        assert_eq!(repeat.due(at(300), held), None);
        assert_eq!(repeat.due(at(350), held), Some(Button::DPadDown));
        assert_eq!(repeat.due(at(400), held), None);
        assert_eq!(repeat.due(at(430), held), Some(Button::DPadDown));
        assert_eq!(repeat.due(at(1000), |_| false), None);
        assert_eq!(repeat.due(at(1000), held), None, "a release ends it");
        repeat.start(Button::South, start);
        assert_eq!(
            repeat.due(at(1000), |_| true),
            None,
            "only directions repeat"
        );
    }

    #[test]
    fn both_sticks_held_for_half_a_second_restart_once() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let pads = |ids: &[u32]| {
            ids.iter()
                .map(|&id| JoystickId::new(id))
                .collect::<Vec<_>>()
        };
        let mut hold = RestartHold::default();
        assert_eq!(hold.update(pads(&[]), true, at(0)), None);
        assert_eq!(hold.update(pads(&[1]), true, at(10)), Some(0));
        assert_eq!(hold.update(pads(&[1]), true, at(260)), Some(50));
        // The second controller joins, and the first goes on alone.
        assert_eq!(hold.update(pads(&[1, 2]), true, at(500)), Some(98));
        assert_eq!(hold.update(pads(&[1, 2]), true, at(510)), Some(100));
        assert_eq!(hold.update(pads(&[1, 2]), true, at(520)), None);
        assert_eq!(hold.update(pads(&[1]), true, at(1500)), None);
        // Letting go of either ends it, and so does a pause or a menu. One
        // held since then does not go on.
        assert_eq!(hold.update(pads(&[]), true, at(1600)), None);
        assert_eq!(hold.update(pads(&[1]), true, at(1700)), Some(0));
        assert_eq!(hold.update(pads(&[]), true, at(1900)), None);
        assert_eq!(hold.update(pads(&[1]), true, at(2000)), Some(0));
        assert_eq!(hold.update(pads(&[1]), false, at(2100)), None);
        assert_eq!(hold.update(pads(&[1]), true, at(2900)), None);
        // Pressed in a menu and held out of it, it waits for a new press.
        assert_eq!(hold.update(pads(&[]), false, at(3000)), None);
        assert_eq!(hold.update(pads(&[1]), false, at(3100)), None);
        assert_eq!(hold.update(pads(&[1]), true, at(3200)), None);
    }

    #[test]
    fn the_shoulder_buttons_turn_pages() {
        assert_eq!(
            menu_key(Button::LeftShoulder),
            Some((Keycode::PageUp, Scancode::PageUp))
        );
        assert_eq!(
            menu_key(Button::RightShoulder),
            Some((Keycode::PageDown, Scancode::PageDown))
        );
    }

    #[test]
    fn a_spent_input_counts_again_once_let_go() {
        let mut spent = Vec::new();
        spend(&mut spent, Pad::Button(Button::South));
        spend(&mut spent, Pad::Button(Button::South));
        spend(&mut spent, Pad::RightTrigger);
        assert_eq!(spent.len(), 2);
        // A is still down, the trigger was let go.
        let_go(&mut spent, |&pad| pad == Pad::Button(Button::South));
        assert_eq!(spent, [Pad::Button(Button::South)]);
        let_go(&mut spent, |_| false);
        assert!(spent.is_empty());
    }

    #[test]
    fn only_a_trigger_pulled_past_its_threshold_is_spent() {
        assert_eq!(pulled(Axis::TriggerLeft, 20_000), Some(Pad::LeftTrigger));
        assert_eq!(pulled(Axis::TriggerRight, 5_000), None);
        assert_eq!(pulled(Axis::LeftX, 32_000), None);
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
