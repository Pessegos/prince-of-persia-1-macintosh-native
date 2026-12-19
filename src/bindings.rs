//! Keys and controller buttons the player chose for the game's actions, as
//! in the PoP2 port. The game still receives the Mac's own keys: a chosen
//! key only stands for one of them, so remapping never changes how an
//! action behaves.
use pop1mac::{
    control::{Input, Jump},
    preferences::Preferences,
};
use sdl3::{
    gamepad::{Button, GamepadType},
    keyboard::Scancode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Left,
    Right,
    Up,
    Down,
    Grab,
    Sword,
    Time,
    Pause,
    Menu,
    // Last, so that a key an older file gave to another action stays there.
    JumpForward,
    JumpLeft,
    JumpRight,
}

/// Every action, in the order the pages list them.
pub const ACTS: [Act; 12] = [
    Act::Left,
    Act::Right,
    Act::Up,
    Act::Down,
    Act::JumpForward,
    Act::JumpLeft,
    Act::JumpRight,
    Act::Grab,
    Act::Sword,
    Act::Time,
    Act::Pause,
    Act::Menu,
];

/// The actions a controller button can take: the D-pad and the left stick
/// always move.
pub const PAD_ACTS: [Act; 10] = [
    Act::Up,
    Act::Down,
    Act::JumpForward,
    Act::JumpLeft,
    Act::JumpRight,
    Act::Grab,
    Act::Sword,
    Act::Time,
    Act::Pause,
    Act::Menu,
];

impl Act {
    pub fn label(self) -> &'static str {
        match self {
            Act::Left => "Left",
            Act::Right => "Right",
            Act::Up => "Up / Jump",
            Act::Down => "Down / Crouch",
            Act::Grab => "Grab / Careful step",
            Act::Sword => "Sword / Strike",
            Act::Time => "Show time left",
            Act::Pause => "Pause",
            Act::Menu => "Game menu",
            Act::JumpForward => "Jump forward",
            Act::JumpLeft => "Jump left",
            Act::JumpRight => "Jump right",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Act::Left => "left",
            Act::Right => "right",
            Act::Up => "up",
            Act::Down => "down",
            Act::Grab => "grab",
            Act::Sword => "sword",
            Act::Time => "time",
            Act::Pause => "pause",
            Act::Menu => "menu",
            Act::JumpForward => "jump forward",
            Act::JumpLeft => "jump left",
            Act::JumpRight => "jump right",
        }
    }

    /// The colour the PoP2 port gives each action on its Controls page.
    pub fn colour(self) -> [u8; 3] {
        match self {
            Act::Left | Act::Right => [86, 182, 190],
            Act::Up | Act::JumpForward => [52, 170, 88],
            Act::JumpLeft => [75, 186, 139],
            Act::JumpRight => [176, 199, 81],
            Act::Down => [218, 50, 50],
            Act::Grab => [232, 128, 46],
            Act::Sword => [48, 108, 196],
            Act::Time => [240, 194, 60],
            Act::Pause => [150, 110, 214],
            Act::Menu => [226, 120, 172],
        }
    }

    /// Add this action's part of the Mac's keys to `input`.
    pub fn hold(self, input: &mut Input) {
        match self {
            Act::Left => input.left = true,
            Act::Right => input.right = true,
            Act::Up => input.up = true,
            Act::Down => input.down = true,
            Act::Grab => input.shift = true,
            // The Mac treats Control as Shift. The free sword also reads it.
            Act::Sword => {
                input.shift = true;
                input.draw = true;
            }
            Act::Time | Act::Pause | Act::Menu => (),
            Act::JumpForward => input.jump = Some(Jump::Forward),
            Act::JumpLeft => input.jump = Some(Jump::Left),
            Act::JumpRight => input.jump = Some(Jump::Right),
        }
    }
}

/// Escape and F1 always pause and open the menu, so neither can be lost.
pub fn locked_key(act: Act) -> Option<Scancode> {
    match act {
        Act::Pause => Some(Scancode::Escape),
        Act::Menu => Some(Scancode::F1),
        _ => None,
    }
}

/// Keys that keep their meaning for the window and the system.
pub fn reserved_key(code: Scancode) -> bool {
    use Scancode::*;
    let function = (F1.to_i32()..=F12.to_i32()).contains(&code.to_i32())
        || (F13.to_i32()..=F24.to_i32()).contains(&code.to_i32());
    function
        || matches!(
            code,
            LAlt | RAlt
                | LGui
                | RGui
                | CapsLock
                | NumLockClear
                | ScrollLock
                | PrintScreen
                | Pause
                | Application
                | Menu
                | Escape
                | Mute
                | VolumeUp
                | VolumeDown
        )
        || code.to_i32() >= Mode.to_i32()
}

/// Either Shift and either Ctrl are the same key, as on the Mac.
fn same(code: Scancode) -> Scancode {
    match code {
        Scancode::RShift => Scancode::LShift,
        Scancode::RCtrl => Scancode::LCtrl,
        other => other,
    }
}

/// A key's name on the Controls page.
pub fn key_name(code: Scancode) -> String {
    use Scancode::*;
    let name = match same(code) {
        LShift => "Shift",
        LCtrl => "Ctrl",
        Return => "Enter",
        Escape => "Esc",
        Backspace => "Backspace",
        Space => "Space",
        PageUp => "Page Up",
        PageDown => "Page Down",
        Grave => "`",
        Kp0 => "Num 0",
        Kp1 => "Num 1",
        Kp2 => "Num 2",
        Kp3 => "Num 3",
        Kp4 => "Num 4",
        Kp5 => "Num 5",
        Kp6 => "Num 6",
        Kp7 => "Num 7",
        Kp8 => "Num 8",
        Kp9 => "Num 9",
        KpEnter => "Num Enter",
        KpPeriod => "Num .",
        KpPlus => "Num +",
        KpMinus => "Num -",
        KpMultiply => "Num *",
        KpDivide => "Num /",
        other => return other.name().to_string(),
    };
    name.into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    slots: [[Option<Scancode>; 2]; ACTS.len()],
}

impl Default for Keys {
    fn default() -> Self {
        use Scancode::*;
        let mut slots = [[None; 2]; ACTS.len()];
        for (act, code) in [
            (Act::Left, Left),
            (Act::Right, Right),
            (Act::Up, Up),
            (Act::Down, Down),
            (Act::Grab, LShift),
            (Act::Sword, LCtrl),
            (Act::Time, Space),
            (Act::Pause, Escape),
            (Act::Menu, F1),
            (Act::JumpLeft, Kp7),
            (Act::JumpRight, Kp9),
        ] {
            slots[act as usize][0] = Some(code);
        }
        Self { slots }
    }
}

impl Keys {
    pub fn get(&self, act: Act, slot: usize) -> Option<Scancode> {
        self.slots[act as usize][slot]
    }

    /// The action a key stands for, if the player gave it one.
    pub fn action(&self, code: Scancode) -> Option<Act> {
        let code = same(code);
        ACTS.into_iter()
            .find(|&act| self.slots[act as usize].contains(&Some(code)))
    }

    /// Whether a slot can change: Escape and F1 hold their first.
    pub fn locked(act: Act, slot: usize) -> bool {
        slot == 0 && locked_key(act).is_some()
    }

    /// Give `code` to an action's slot. A key does one thing only, so it
    /// leaves any other slot that had it. Returns false for a key that
    /// cannot be chosen.
    pub fn set(&mut self, act: Act, slot: usize, code: Scancode) -> bool {
        let code = same(code);
        if Self::locked(act, slot) || reserved_key(code) {
            return false;
        }
        for slots in &mut self.slots {
            for held in slots.iter_mut() {
                if *held == Some(code) {
                    *held = None;
                }
            }
        }
        // A locked first slot is never cleared above: its key is reserved.
        self.slots[act as usize][slot] = Some(code);
        true
    }

    pub fn clear(&mut self, act: Act, slot: usize) {
        if !Self::locked(act, slot) {
            self.slots[act as usize][slot] = None;
        }
    }

    pub fn read(prefs: &Preferences) -> Self {
        let mut keys = Self::default();
        for act in ACTS {
            let Some(value) = prefs.get(&format!("key {}", act.name())) else {
                continue;
            };
            let parse = |name: &str| {
                Scancode::from_name(name.trim())
                    .map(same)
                    .filter(|&code| !reserved_key(code))
            };
            let mut names = value.split(',');
            let first = match locked_key(act) {
                Some(code) => Some(code),
                None => names.next().and_then(parse),
            };
            keys.slots[act as usize] = [first, names.next().and_then(parse)];
        }
        // A key named twice by a hand-edited file keeps its first action.
        let mut seen = Vec::new();
        for slots in &mut keys.slots {
            for held in slots.iter_mut() {
                if let Some(code) = *held {
                    if seen.contains(&code) {
                        *held = None;
                    } else {
                        seen.push(code);
                    }
                }
            }
        }
        keys
    }

    pub fn write(&self, prefs: &mut Preferences) {
        for act in ACTS {
            let start = usize::from(locked_key(act).is_some());
            let names = self.slots[act as usize][start..]
                .iter()
                .map(|code| code.map_or("", |code| code.name()));
            prefs.set(&format!("key {}", act.name()), &positions(names));
        }
    }
}

/// Slots in order, an empty one as nothing between commas, without the
/// empty ones at the end: "Up, W", ", Keypad 0", "Left".
fn positions<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<_> = names.collect();
    let used = names
        .iter()
        .rposition(|name| !name.is_empty())
        .map_or(0, |i| i + 1);
    names[..used].join(", ")
}

/// A controller input that can be chosen: a button or a trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pad {
    Button(Button),
    LeftTrigger,
    RightTrigger,
}

/// Whose letters a controller's buttons carry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Xbox,
    PlayStation,
    Nintendo,
}

impl Style {
    /// From the kind SDL recognised, or else the controller's name.
    pub fn of(kind: GamepadType, name: &str) -> Self {
        use GamepadType::*;
        match kind {
            PS3 | PS4 | PS5 => return Style::PlayStation,
            NintendoSwitchPro
            | NintendoSwitchJoyconLeft
            | NintendoSwitchJoyconRight
            | NintendoSwitchJoyconPair => return Style::Nintendo,
            _ => (),
        }
        let name = name.to_lowercase();
        let named = |words: &[&str]| words.iter().any(|word| name.contains(word));
        if named(&["playstation", "dualshock", "dualsense", "ps4", "ps5"]) {
            Style::PlayStation
        } else if named(&["nintendo", "switch", "joy-con"]) {
            Style::Nintendo
        } else {
            Style::Xbox
        }
    }
}

const PAD_NAMES: [(Pad, &str, &str); 20] = [
    (Pad::Button(Button::South), "a", "A"),
    (Pad::Button(Button::East), "b", "B"),
    (Pad::Button(Button::West), "x", "X"),
    (Pad::Button(Button::North), "y", "Y"),
    (Pad::Button(Button::Back), "back", "View"),
    (Pad::Button(Button::Start), "start", "Menu"),
    (Pad::Button(Button::LeftStick), "leftstick", "LS"),
    (Pad::Button(Button::RightStick), "rightstick", "RS"),
    (Pad::Button(Button::LeftShoulder), "leftshoulder", "LB"),
    (Pad::Button(Button::RightShoulder), "rightshoulder", "RB"),
    (Pad::LeftTrigger, "lefttrigger", "LT"),
    (Pad::RightTrigger, "righttrigger", "RT"),
    (Pad::Button(Button::Misc1), "misc1", "Share"),
    (Pad::Button(Button::RightPaddle1), "paddle1", "P1"),
    (Pad::Button(Button::LeftPaddle1), "paddle2", "P2"),
    (Pad::Button(Button::RightPaddle2), "paddle3", "P3"),
    (Pad::Button(Button::LeftPaddle2), "paddle4", "P4"),
    (Pad::Button(Button::Touchpad), "touchpad", "Touchpad"),
    (Pad::Button(Button::Misc2), "misc2", "Misc 2"),
    (Pad::Button(Button::Misc3), "misc3", "Misc 3"),
];

impl Pad {
    /// Every button and trigger that can be chosen.
    pub fn every() -> impl Iterator<Item = Pad> {
        PAD_NAMES.iter().map(|entry| entry.0)
    }

    /// Its name as printed on the controller, as the PoP2 port shows it:
    /// SDL counts buttons by place, and the letters differ by make.
    pub fn label(self, style: Style) -> &'static str {
        let own = match (style, self) {
            (Style::PlayStation, Pad::Button(button)) => match button {
                Button::South => "Cross",
                Button::East => "Circle",
                Button::West => "Square",
                Button::North => "Triangle",
                Button::Back => "Share",
                Button::Start => "Options",
                Button::LeftStick => "L3",
                Button::RightStick => "R3",
                Button::LeftShoulder => "L1",
                Button::RightShoulder => "R1",
                Button::Misc1 => "Mute",
                _ => "",
            },
            (Style::PlayStation, Pad::LeftTrigger) => "L2",
            (Style::PlayStation, Pad::RightTrigger) => "R2",
            (Style::Nintendo, Pad::Button(button)) => match button {
                Button::South => "B",
                Button::East => "A",
                Button::West => "Y",
                Button::North => "X",
                Button::Back => "Minus",
                Button::Start => "Plus",
                Button::LeftShoulder => "L",
                Button::RightShoulder => "R",
                Button::Misc1 => "Capture",
                _ => "",
            },
            (Style::Nintendo, Pad::LeftTrigger) => "ZL",
            (Style::Nintendo, Pad::RightTrigger) => "ZR",
            (Style::Xbox, _) => "",
        };
        if !own.is_empty() {
            return own;
        }
        PAD_NAMES
            .iter()
            .find(|entry| entry.0 == self)
            .map_or("?", |entry| entry.2)
    }

    fn name(self) -> Option<&'static str> {
        PAD_NAMES
            .iter()
            .find(|entry| entry.0 == self)
            .map(|entry| entry.1)
    }

    fn from_name(name: &str) -> Option<Self> {
        PAD_NAMES
            .iter()
            .find(|entry| entry.1 == name)
            .map(|entry| entry.0)
    }

    /// The D-pad always moves and the guide button belongs to the system.
    pub fn reserved(self) -> bool {
        matches!(
            self,
            Pad::Button(
                Button::Guide
                    | Button::DPadUp
                    | Button::DPadDown
                    | Button::DPadLeft
                    | Button::DPadRight
            )
        ) || self.name().is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buttons {
    slots: [[Option<Pad>; 2]; ACTS.len()],
}

impl Default for Buttons {
    /// The PoP2 port's buttons: A jumps, B crouches, the right shoulder and
    /// trigger grab, X strikes, Y shows the time, View pauses and Menu
    /// opens the game menu.
    fn default() -> Self {
        let mut slots = [[None; 2]; ACTS.len()];
        slots[Act::Up as usize] = [Some(Pad::Button(Button::South)), None];
        slots[Act::Down as usize] = [Some(Pad::Button(Button::East)), None];
        slots[Act::Grab as usize] = [
            Some(Pad::Button(Button::RightShoulder)),
            Some(Pad::RightTrigger),
        ];
        slots[Act::Sword as usize] = [Some(Pad::Button(Button::West)), None];
        slots[Act::Time as usize] = [Some(Pad::Button(Button::North)), None];
        slots[Act::Pause as usize] = [Some(Pad::Button(Button::Back)), None];
        slots[Act::Menu as usize] = [Some(Pad::Button(Button::Start)), None];
        Self { slots }
    }
}

impl Buttons {
    pub fn get(&self, act: Act, slot: usize) -> Option<Pad> {
        self.slots[act as usize][slot]
    }

    pub fn action(&self, pad: Pad) -> Option<Act> {
        ACTS.into_iter()
            .find(|&act| self.slots[act as usize].contains(&Some(pad)))
    }

    /// Menu holds its first slot, so the game menu is always at hand.
    pub fn locked(act: Act, slot: usize) -> bool {
        act == Act::Menu && slot == 0
    }

    pub fn set(&mut self, act: Act, slot: usize, pad: Pad) -> bool {
        let start = Pad::Button(Button::Start);
        if Self::locked(act, slot) || pad.reserved() || pad == start || !PAD_ACTS.contains(&act) {
            return false;
        }
        for slots in &mut self.slots {
            for held in slots.iter_mut() {
                if *held == Some(pad) {
                    *held = None;
                }
            }
        }
        self.slots[act as usize][slot] = Some(pad);
        true
    }

    pub fn clear(&mut self, act: Act, slot: usize) {
        if !Self::locked(act, slot) {
            self.slots[act as usize][slot] = None;
        }
    }

    pub fn read(prefs: &Preferences) -> Self {
        let mut buttons = Self::default();
        for act in PAD_ACTS {
            let Some(value) = prefs.get(&format!("button {}", act.name())) else {
                continue;
            };
            let parse = |name: &str| {
                Pad::from_name(name.trim())
                    .filter(|pad| !pad.reserved() && *pad != Pad::Button(Button::Start))
            };
            let mut names = value.split(',');
            let first = if act == Act::Menu {
                Some(Pad::Button(Button::Start))
            } else {
                names.next().and_then(parse)
            };
            buttons.slots[act as usize] = [first, names.next().and_then(parse)];
        }
        // A button named twice keeps its first action.
        let mut seen = Vec::new();
        for slots in &mut buttons.slots {
            for held in slots.iter_mut() {
                if let Some(pad) = *held {
                    if seen.contains(&pad) {
                        *held = None;
                    } else {
                        seen.push(pad);
                    }
                }
            }
        }
        buttons
    }

    pub fn write(&self, prefs: &mut Preferences) {
        for act in PAD_ACTS {
            let start = usize::from(Self::locked(act, 0));
            let names = self.slots[act as usize][start..]
                .iter()
                .map(|pad| pad.and_then(Pad::name).unwrap_or(""));
            prefs.set(&format!("button {}", act.name()), &positions(names));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_macs_keys_and_the_pop2_ports_buttons() {
        let keys = Keys::default();
        assert_eq!(keys.action(Scancode::RShift), Some(Act::Grab));
        assert_eq!(keys.action(Scancode::RCtrl), Some(Act::Sword));
        assert_eq!(keys.action(Scancode::Space), Some(Act::Time));
        assert_eq!(keys.action(Scancode::F1), Some(Act::Menu));
        assert_eq!(keys.action(Scancode::S), None);
        let buttons = Buttons::default();
        assert_eq!(buttons.action(Pad::RightTrigger), Some(Act::Grab));
        assert_eq!(buttons.action(Pad::Button(Button::West)), Some(Act::Sword));
        assert_eq!(buttons.action(Pad::Button(Button::Start)), Some(Act::Menu));
    }

    #[test]
    fn a_chosen_key_leaves_its_old_action_and_escape_stays_put() {
        let mut keys = Keys::default();
        assert!(keys.set(Act::Up, 1, Scancode::W));
        assert!(keys.set(Act::Left, 0, Scancode::Up));
        assert_eq!(keys.action(Scancode::Up), Some(Act::Left));
        assert_eq!(keys.get(Act::Up, 0), None);
        assert_eq!(keys.action(Scancode::W), Some(Act::Up));
        assert!(!keys.set(Act::Pause, 0, Scancode::P));
        assert!(!keys.set(Act::Up, 0, Scancode::Escape));
        assert!(!keys.set(Act::Up, 0, Scancode::LAlt));
        assert!(!keys.set(Act::Up, 0, Scancode::F5));
        keys.clear(Act::Menu, 0);
        assert_eq!(keys.action(Scancode::F1), Some(Act::Menu));
        assert!(keys.set(Act::Pause, 1, Scancode::P));
        assert_eq!(keys.action(Scancode::P), Some(Act::Pause));
    }

    #[test]
    fn choices_survive_the_preferences_file() {
        let mut keys = Keys::default();
        keys.set(Act::Up, 1, Scancode::W);
        keys.clear(Act::Grab, 0);
        keys.set(Act::Grab, 1, Scancode::Kp0);
        let mut buttons = Buttons::default();
        buttons.set(Act::Time, 0, Pad::LeftTrigger);
        buttons.clear(Act::Grab, 1);
        let mut prefs = Preferences::default();
        keys.write(&mut prefs);
        buttons.write(&mut prefs);
        let text = prefs.text();
        assert!(text.contains("key up = Up, W\n"), "{text}");
        assert!(text.contains("key pause = \n"), "{text}");
        assert!(text.contains("button time = lefttrigger\n"), "{text}");
        let read = Preferences::parse(&text);
        assert_eq!(Keys::read(&read), keys);
        assert_eq!(Buttons::read(&read), buttons);
    }

    #[test]
    fn the_jumps_join_an_older_file_without_taking_its_keys() {
        let old = "key grab = Left Shift, Keypad 7\nbutton up = a\n";
        let prefs = Preferences::parse(old);
        let keys = Keys::read(&prefs);
        assert_eq!(keys.action(Scancode::Kp7), Some(Act::Grab));
        assert_eq!(keys.get(Act::JumpLeft, 0), None);
        assert_eq!(keys.action(Scancode::Kp9), Some(Act::JumpRight));
        // A stays the Mac's Up until the player gives it the forward jump.
        let mut buttons = Buttons::read(&prefs);
        assert_eq!(buttons.action(Pad::Button(Button::South)), Some(Act::Up));
        assert!(buttons.set(Act::JumpForward, 0, Pad::Button(Button::South)));
        assert_eq!(buttons.get(Act::Up, 0), None);
        let mut prefs = Preferences::default();
        buttons.write(&mut prefs);
        let text = prefs.text();
        assert!(text.contains("button jump forward = a\n"), "{text}");
        assert_eq!(Buttons::read(&Preferences::parse(&text)), buttons);
    }

    #[test]
    fn keys_carry_their_short_names() {
        assert_eq!(key_name(Scancode::RShift), "Shift");
        assert_eq!(key_name(Scancode::Kp7), "Num 7");
        assert_eq!(key_name(Scancode::W), "W");
        assert_eq!(Pad::Button(Button::South).label(Style::Xbox), "A");
        assert_eq!(Pad::RightTrigger.label(Style::Xbox), "RT");
    }

    #[test]
    fn buttons_carry_the_letters_of_their_make() {
        let south = Pad::Button(Button::South);
        assert_eq!(south.label(Style::PlayStation), "Cross");
        assert_eq!(south.label(Style::Nintendo), "B");
        assert_eq!(Pad::LeftTrigger.label(Style::Nintendo), "ZL");
        assert_eq!(
            Pad::Button(Button::Touchpad).label(Style::PlayStation),
            "Touchpad"
        );
        assert_eq!(Pad::Button(Button::LeftStick).label(Style::Nintendo), "LS");
        assert_eq!(Style::of(GamepadType::PS5, ""), Style::PlayStation);
        assert_eq!(
            Style::of(GamepadType::Standard, "8BitDo Pro 2 (Switch)"),
            Style::Nintendo
        );
        assert_eq!(
            Style::of(GamepadType::XboxOne, "Xbox Wireless"),
            Style::Xbox
        );
        assert_eq!(Style::of(GamepadType::Unknown, "Generic pad"), Style::Xbox);
    }
}
