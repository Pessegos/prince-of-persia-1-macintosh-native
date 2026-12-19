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
            Act::Left | Act::Right => [82, 181, 189],
            Act::Up | Act::JumpForward => [52, 170, 88],
            Act::JumpLeft => [75, 186, 139],
            Act::JumpRight => [176, 199, 81],
            Act::Down => [218, 50, 50],
            Act::Grab => [232, 128, 52],
            Act::Sword => [48, 108, 196],
            Act::Time => [240, 194, 60],
            Act::Pause => [156, 118, 214],
            Act::Menu => [214, 128, 176],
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
        // Signs the PoP2 game's lettering cannot write go by name.
        Grave => "Grave",
        Equals => "Equals",
        LeftBracket => "L Bracket",
        RightBracket => "R Bracket",
        Backslash => "Backslash",
        NonUsBackslash => "Less than",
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
        KpPlus => "Num Plus",
        KpMinus => "Num -",
        KpMultiply => "Num *",
        KpDivide => "Num /",
        other => return other.name().to_string(),
    };
    name.into()
}

/// A key or button that cannot be chosen, or a slot that cannot change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused;

/// The action that had a key or button before it was chosen for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    pub from: Act,
    /// Whether it took the slot's old one in exchange.
    pub swapped: bool,
}

/// Put a key or button in a slot. One does one thing only, so the slot that
/// had it takes this one's old choice, as in the PoP2 port.
fn exchange<T: Copy + PartialEq, const N: usize>(
    slots: &mut [[Option<T>; N]; ACTS.len()],
    act: Act,
    slot: usize,
    chosen: T,
) -> Option<Taken> {
    let old = slots[act as usize][slot];
    let had = ACTS.into_iter().find_map(|other| {
        let held = &slots[other as usize];
        Some((other, held.iter().position(|&h| h == Some(chosen))?))
    });
    if let Some((other, place)) = had {
        slots[other as usize][place] = old;
    }
    slots[act as usize][slot] = Some(chosen);
    had.filter(|&(other, _)| other != act)
        .map(|(from, _)| Taken {
            from,
            swapped: old.is_some(),
        })
}

/// Read the slots of an action, the first one fixed or not. A file from
/// before there were as many leaves the last ones empty.
fn read_slots<T: Copy, const N: usize>(
    value: &str,
    fixed: Option<T>,
    parse: impl Fn(&str) -> Option<T>,
) -> [Option<T>; N] {
    let mut names = value.split(',');
    std::array::from_fn(|slot| match fixed {
        Some(fixed) if slot == 0 => Some(fixed),
        _ => names.next().and_then(&parse),
    })
}

/// Says that a file's keys name the keypad's too. Before, those acted beside
/// the chosen keys, unseen.
const KEYPAD: &str = "keypad";

/// How many keys an action can have, and how many buttons.
pub const KEY_SLOTS: usize = 3;
pub const BUTTON_SLOTS: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    slots: [[Option<Scancode>; KEY_SLOTS]; ACTS.len()],
}

impl Default for Keys {
    fn default() -> Self {
        use Scancode::*;
        let mut keys = Self {
            slots: [[None; KEY_SLOTS]; ACTS.len()],
        };
        // The keypad is the Mac's own, where 0 is Shift. Its point grabs too,
        // as in the PoP2 port.
        for (act, codes) in [
            (Act::Left, &[Left, Kp4, Kp1][..]),
            (Act::Right, &[Right, Kp6, Kp3]),
            (Act::Up, &[Up, Kp8]),
            (Act::Down, &[Down, Kp2, Kp5]),
            (Act::Grab, &[LShift, Kp0, KpPeriod]),
            (Act::Sword, &[LCtrl]),
            (Act::Time, &[Space]),
            (Act::Pause, &[Escape]),
            (Act::Menu, &[F1]),
            (Act::JumpLeft, &[Kp7]),
            (Act::JumpRight, &[Kp9]),
        ] {
            for (held, &code) in keys.slots[act as usize].iter_mut().zip(codes) {
                *held = Some(code);
            }
        }
        keys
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

    /// Give `code` to an action's slot, and that slot's old key to the one
    /// that had it.
    pub fn set(&mut self, act: Act, slot: usize, code: Scancode) -> Result<Option<Taken>, Refused> {
        let code = same(code);
        // A locked slot's key is reserved, so no exchange ever reaches it.
        if Self::locked(act, slot) || reserved_key(code) {
            return Err(Refused);
        }
        Ok(exchange(&mut self.slots, act, slot, code))
    }

    pub fn clear(&mut self, act: Act, slot: usize) {
        if !Self::locked(act, slot) {
            self.slots[act as usize][slot] = None;
        }
    }

    /// Put a slot back as it was at first.
    pub fn restore(&mut self, act: Act, slot: usize) -> Result<Option<Taken>, Refused> {
        match Self::default().get(act, slot) {
            Some(code) => self.set(act, slot, code),
            None => {
                self.clear(act, slot);
                Ok(None)
            }
        }
    }

    pub fn read(prefs: &Preferences) -> Self {
        let first = Self::default();
        let mut keys = Self {
            slots: [[None; KEY_SLOTS]; ACTS.len()],
        };
        let line = |act: Act| prefs.get(&format!("key {}", act.name()));
        for act in ACTS {
            let parse = |name: &str| {
                Scancode::from_name(name.trim())
                    .map(same)
                    .filter(|&code| !reserved_key(code))
            };
            if let Some(value) = line(act) {
                keys.slots[act as usize] = read_slots(value, locked_key(act), parse);
            }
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
        // An action the file leaves out has its first keys. One from before
        // the keypad was listed has that still, beside the keys it names.
        // Neither takes a key the player gave to something else.
        let listed = prefs.get(KEYPAD).is_some();
        for act in ACTS {
            let slots = &mut keys.slots[act as usize];
            let from = match line(act) {
                None => 0,
                Some(_) if !listed => 1,
                Some(_) => continue,
            };
            for slot in from..KEY_SLOTS {
                let code = first.get(act, slot);
                let Some(code) = code.filter(|code| !seen.contains(code)) else {
                    continue;
                };
                // Its own slot, or else any free one.
                let mut places = [slot].into_iter().chain((0..KEY_SLOTS).rev());
                if let Some(free) = places.find(|&place| slots[place].is_none()) {
                    slots[free] = Some(code);
                }
            }
        }
        keys
    }

    pub fn write(&self, prefs: &mut Preferences) {
        prefs.set(KEYPAD, "listed");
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
                Button::Back => "Create",
                Button::Start => "Options",
                Button::LeftStick => "L3",
                Button::RightStick => "R3",
                Button::LeftShoulder => "L1",
                Button::RightShoulder => "R1",
                Button::Misc1 => "Mic",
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
    slots: [[Option<Pad>; BUTTON_SLOTS]; ACTS.len()],
}

impl Default for Buttons {
    /// The PoP2 port's buttons: A jumps, B crouches, the right shoulder and
    /// trigger grab, X strikes, Y shows the time, View pauses and Menu
    /// opens the game menu.
    fn default() -> Self {
        let mut slots = [[None; BUTTON_SLOTS]; ACTS.len()];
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

    /// Give `pad` to an action's slot, and that slot's old button to the one
    /// that had it.
    pub fn set(&mut self, act: Act, slot: usize, pad: Pad) -> Result<Option<Taken>, Refused> {
        let start = Pad::Button(Button::Start);
        if Self::locked(act, slot) || pad.reserved() || pad == start || !PAD_ACTS.contains(&act) {
            return Err(Refused);
        }
        Ok(exchange(&mut self.slots, act, slot, pad))
    }

    pub fn clear(&mut self, act: Act, slot: usize) {
        if !Self::locked(act, slot) {
            self.slots[act as usize][slot] = None;
        }
    }

    /// Put a slot back as it was at first.
    pub fn restore(&mut self, act: Act, slot: usize) -> Result<Option<Taken>, Refused> {
        match Self::default().get(act, slot) {
            Some(pad) => self.set(act, slot, pad),
            None => {
                self.clear(act, slot);
                Ok(None)
            }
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
            let fixed = (act == Act::Menu).then_some(Pad::Button(Button::Start));
            buttons.slots[act as usize] = read_slots(value, fixed, parse);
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
        for (act, codes) in [
            (Act::Left, &[Scancode::Kp4, Scancode::Kp1][..]),
            (Act::Right, &[Scancode::Kp6, Scancode::Kp3]),
            (Act::Up, &[Scancode::Kp8]),
            (Act::Down, &[Scancode::Kp2, Scancode::Kp5]),
            (Act::Grab, &[Scancode::Kp0, Scancode::KpPeriod]),
        ] {
            for &code in codes {
                assert_eq!(keys.action(code), Some(act), "{code:?}");
            }
        }
        let buttons = Buttons::default();
        assert_eq!(buttons.action(Pad::RightTrigger), Some(Act::Grab));
        assert_eq!(buttons.action(Pad::Button(Button::West)), Some(Act::Sword));
        assert_eq!(buttons.action(Pad::Button(Button::Start)), Some(Act::Menu));
    }

    #[test]
    fn a_chosen_key_changes_places_and_escape_stays_put() {
        let mut keys = Keys::default();
        assert_eq!(keys.set(Act::Up, 2, Scancode::W), Ok(None));
        let taken = |from, swapped| Ok(Some(Taken { from, swapped }));
        assert_eq!(
            keys.set(Act::Left, 0, Scancode::Up),
            taken(Act::Up, true),
            "Left had a key to give in exchange"
        );
        assert_eq!(keys.action(Scancode::Up), Some(Act::Left));
        assert_eq!(keys.get(Act::Up, 0), Some(Scancode::Left));
        assert_eq!(keys.action(Scancode::W), Some(Act::Up));
        // An empty slot has nothing to give.
        keys.clear(Act::Down, 2);
        assert_eq!(keys.action(Scancode::Kp5), None);
        assert_eq!(keys.set(Act::Down, 2, Scancode::W), taken(Act::Up, false));
        assert_eq!(keys.get(Act::Up, 2), None);
        // Within one action the two only change places.
        assert_eq!(keys.set(Act::Down, 0, Scancode::W), Ok(None));
        assert_eq!(keys.get(Act::Down, 2), Some(Scancode::Down));
        for (act, code) in [
            (Act::Pause, Scancode::P),
            (Act::Up, Scancode::Escape),
            (Act::Up, Scancode::LAlt),
            (Act::Up, Scancode::F5),
        ] {
            assert_eq!(keys.set(act, 0, code), Err(Refused), "{code:?}");
        }
        keys.clear(Act::Menu, 0);
        assert_eq!(keys.action(Scancode::F1), Some(Act::Menu));
        assert_eq!(keys.set(Act::Pause, 1, Scancode::P), Ok(None));
        assert_eq!(keys.action(Scancode::P), Some(Act::Pause));
    }

    #[test]
    fn one_slot_goes_back_to_what_it_was_at_first() {
        let mut keys = Keys::default();
        assert!(keys.set(Act::Left, 0, Scancode::Up).is_ok());
        assert!(keys.set(Act::Left, 1, Scancode::A).is_ok());
        // Up comes back, and gives Left its arrow in exchange.
        let back = keys.restore(Act::Up, 0);
        let taken = Taken {
            from: Act::Left,
            swapped: true,
        };
        assert_eq!(back, Ok(Some(taken)));
        assert_eq!(keys.restore(Act::Left, 1), Ok(None));
        assert!(keys.set(Act::Up, 2, Scancode::W).is_ok());
        assert_eq!(keys.restore(Act::Up, 2), Ok(None));
        assert_eq!(keys, Keys::default());
        assert_eq!(keys.restore(Act::Pause, 0), Err(Refused));
        let mut buttons = Buttons::default();
        buttons.clear(Act::Grab, 1);
        assert_eq!(buttons.restore(Act::Grab, 1), Ok(None));
        assert_eq!(buttons, Buttons::default());
        assert_eq!(buttons.restore(Act::Menu, 0), Err(Refused));
    }

    #[test]
    fn choices_survive_the_preferences_file() {
        let mut keys = Keys::default();
        keys.set(Act::Up, 1, Scancode::W).unwrap();
        keys.clear(Act::Grab, 0);
        keys.clear(Act::Left, 1);
        keys.clear(Act::Left, 2);
        keys.set(Act::Pause, 2, Scancode::P).unwrap();
        let mut buttons = Buttons::default();
        buttons.set(Act::Time, 0, Pad::LeftTrigger).unwrap();
        buttons.clear(Act::Grab, 1);
        let mut prefs = Preferences::default();
        keys.write(&mut prefs);
        buttons.write(&mut prefs);
        let text = prefs.text();
        assert!(text.contains("key left = Left\n"), "{text}");
        assert!(text.contains("key up = Up, W\n"), "{text}");
        let grab = "key grab = , Keypad 0, Keypad .\n";
        assert!(text.contains(grab), "{text}");
        assert!(text.contains("key pause = , P\n"), "{text}");
        assert!(text.contains("key menu = \n"), "{text}");
        assert!(text.contains("button time = lefttrigger\n"), "{text}");
        let read = Preferences::parse(&text);
        assert_eq!(Keys::read(&read), keys);
        assert_eq!(Buttons::read(&read), buttons);
    }

    #[test]
    fn the_keypad_joins_an_older_file_and_then_stays_as_chosen() {
        use Scancode::*;
        let read = |text: &str| Keys::read(&Preferences::parse(text));
        assert_eq!(read(""), Keys::default());
        // As the version before wrote it, with the first keys.
        let old = "key left = Left\nkey right = Right\nkey up = Up\nkey down = Down\n\
                   key grab = Left Shift\nkey jump left = Keypad 7\nkey jump right = Keypad 9\n";
        assert_eq!(read(old), Keys::default());
        let slots = |keys: &Keys, act| [0, 1, 2].map(|slot| keys.get(act, slot));
        // It never takes a chosen key's place, nor a key with another action.
        let keys = read(
            "key left = A, B, C\nkey right = D, F\nkey up = , W, E\nkey down = S, Keypad 8\n\
             key grab = Keypad 5\nkey jump left = \n",
        );
        assert_eq!(slots(&keys, Act::Left), [Some(A), Some(B), Some(C)]);
        assert_eq!(slots(&keys, Act::Right), [Some(D), Some(F), Some(Kp6)]);
        assert_eq!(slots(&keys, Act::Up), [None, Some(W), Some(E)]);
        assert_eq!(slots(&keys, Act::Down), [Some(S), Some(Kp8), Some(Kp2)]);
        assert_eq!(
            slots(&keys, Act::Grab),
            [Some(Kp5), Some(Kp0), Some(KpPeriod)]
        );
        assert_eq!(slots(&keys, Act::JumpLeft), [None; 3], "it was cleared");
        assert_eq!(slots(&keys, Act::JumpRight), [Some(Kp9), None, None]);
        let keys = read("key up = , W, E\n");
        assert_eq!(slots(&keys, Act::Up), [Some(Kp8), Some(W), Some(E)]);
        // Once listed, a keypad key the player cleared stays cleared.
        let mut keys = read(old);
        keys.clear(Act::Grab, 1);
        keys.clear(Act::Right, 2);
        let mut prefs = Preferences::parse(old);
        keys.write(&mut prefs);
        assert_eq!(read(&prefs.text()), keys);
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
        let south = Pad::Button(Button::South);
        assert!(buttons.set(Act::JumpForward, 0, south).is_ok());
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
