//! The Controls page, as in the PoP2 port: a drawn keyboard or controller
//! that lights what the player holds and shows what it does, and behind it
//! the list where each action's keys or buttons change.
use crate::{
    bindings::{
        self, ACTS, Act, BUTTON_SLOTS, Buttons, KEY_SLOTS, Keys, PAD_ACTS, Pad, Refused, Style,
        Taken,
    },
    drawn::{self, Glow, PadView, Part, Plan, SHARES, Spot},
    menu::{Command, Host},
    pad,
    ui::{self, Align, Canvas, Rect, Rgb, Target},
};
use sdl3::{
    gamepad::Button,
    keyboard::{Keycode, Scancode},
};

pub enum Reply {
    None,
    Back,
    Command(Command),
}

const PANEL: Rect = Rect::centred(560, 376);
const MIDDLE: i32 = (PANEL.left + PANEL.right) / 2;
const TABS: [Rect; 2] = [Rect::new(210, 42, 316, 64), Rect::new(324, 42, 430, 64)];
const KEYBOARD: (i32, i32) = (109, 78);
const LEGEND_LEFT: [i32; 2] = [134, 342];
const LEGEND: (i32, i32) = (214, 334);
const LEGEND_ROW: i32 = 19;
const PAD: (i32, i32) = (200, 92);
/// Rows beside the controller are this far apart.
const PAD_ROW: i32 = 18;
const SWITCH: Rect = Rect::new(236, 304, 406, 322);
const BUTTONS: [Rect; 2] = [
    Rect::new(PANEL.left + 40, 343, MIDDLE - 10, 373),
    Rect::new(MIDDLE + 10, 343, PANEL.right - 40, 373),
];

const SLOT_TOP: i32 = PANEL.top + 58;
const SLOT_ROW: i32 = 20;
const HINT: i32 = 320;
/// What ends a wait for a key: its first key again, or none.
const ANSWERS: [Rect; 2] = [Rect::new(120, 314, 360, 334), Rect::new(370, 314, 520, 334)];
/// Where `pointed` numbers them, past every slot.
const ANSWER: usize = 1000;

/// A pressed button that does nothing in the game lights in the menus' gold,
/// and the guide button white, as the real one does.
const NEUTRAL: Rgb = [244, 216, 115];
const GUIDE: Rgb = [250, 244, 224];

/// What the player holds down, for the drawings to follow.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    pub keys: Vec<Scancode>,
    /// The Num, Caps and Scroll Lock lights.
    pub locks: [bool; 3],
    pub pad: pad::Held,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Device {
    #[default]
    Keyboard,
    Controller,
}

/// What the page with a drawing offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Keyboard,
    Controller,
    Switch,
    Change,
    Back,
}

/// The choices as they were before each change, until the page closes.
struct Past<T>(Vec<(T, usize)>);

impl<T> Default for Past<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Past<T> {
    const LIMIT: usize = 32;

    fn keep(&mut self, was: T, focus: usize) {
        if self.0.len() == Self::LIMIT {
            self.0.remove(0);
        }
        self.0.push((was, focus));
    }
}

#[derive(Default)]
pub struct Controls {
    device: Device,
    /// The list of keys or buttons is open, in place of the drawing.
    changing: bool,
    focus: usize,
    /// The chosen slot waits for its new key or button.
    listening: bool,
    /// A line for the list, such as what a change did.
    note: String,
    keys_before: Past<Keys>,
    buttons_before: Past<Buttons>,
    held: Held,
    follower: Follower,
    view: PadView,
    /// How far the triggers and the sticks light their lines.
    reach: [i32; 4],
}

impl Controls {
    fn items(&self) -> &'static [Item] {
        match self.device {
            Device::Keyboard => &[Item::Keyboard, Item::Controller, Item::Change, Item::Back],
            Device::Controller => &[
                Item::Keyboard,
                Item::Controller,
                Item::Switch,
                Item::Change,
                Item::Back,
            ],
        }
    }

    fn acts(&self) -> &'static [Act] {
        match self.device {
            Device::Keyboard => &ACTS,
            Device::Controller => &PAD_ACTS,
        }
    }

    fn slots(&self) -> usize {
        match self.device {
            Device::Keyboard => KEY_SLOTS,
            Device::Controller => BUTTON_SLOTS,
        }
    }

    /// How many slots the list has: after them come Defaults and Back.
    fn count(&self) -> usize {
        self.acts().len() * self.slots()
    }

    /// The slot chosen in the list.
    fn slot(&self) -> Option<(Act, usize)> {
        let slots = self.slots();
        let act = self.acts().get(self.focus / slots)?;
        self.changing.then_some((*act, self.focus % slots))
    }

    fn locked(&self, act: Act, slot: usize) -> bool {
        match self.device {
            Device::Keyboard => Keys::locked(act, slot),
            Device::Controller => Buttons::locked(act, slot),
        }
    }

    fn fixed(&self) -> bool {
        self.slot()
            .is_some_and(|(act, slot)| self.locked(act, slot))
    }

    pub fn listening_keys(&self) -> bool {
        self.listening && self.device == Device::Keyboard
    }

    pub fn listening_buttons(&self) -> bool {
        self.listening && self.device == Device::Controller
    }

    /// Whether the drawn controller shows: there the real one is tried out,
    /// and only a few of its buttons do anything.
    pub fn shows_pad(&self) -> bool {
        !self.changing && self.device == Device::Controller
    }

    /// Whether one of the two drawings shows.
    pub fn follows(&self) -> bool {
        !self.changing
    }

    // -- What the player holds --------------------------------------------

    /// The colour a button lights in: that of what it does in the game. The
    /// shoulders light in pairs, and the PlayStation's face buttons as their
    /// symbols.
    fn glow(button: Button, host: &Host) -> Rgb {
        let symbol = match button {
            Button::South => Some([122, 144, 222]),
            Button::East => Some([232, 84, 80]),
            Button::West => Some([232, 136, 196]),
            Button::North => Some([66, 206, 148]),
            _ => None,
        };
        match button {
            Button::Guide => GUIDE,
            Button::DPadUp | Button::DPadDown | Button::DPadLeft | Button::DPadRight => {
                Act::Left.colour()
            }
            Button::LeftShoulder | Button::RightShoulder => Act::Grab.colour(),
            _ => symbol
                .filter(|_| host.pad_style == Style::PlayStation)
                .or_else(|| Some(host.buttons.action(Pad::Button(button))?.colour()))
                .unwrap_or(NEUTRAL),
        }
    }

    fn spot_glow(spot: Spot, host: &Host) -> Rgb {
        match spot {
            Spot::Move | Spot::Cross => Act::Left.colour(),
            Spot::Pad(Pad::Button(button)) => Self::glow(button, host),
            Spot::Pad(Pad::LeftTrigger | Pad::RightTrigger) => NEUTRAL,
        }
    }

    /// Follow what is held now. True when the drawing changed.
    pub fn follow(&mut self, held: Held, host: &Host) -> bool {
        let rows = drawn::trigger_rows(host.pad_style);
        let now = &held.pad;
        let view = PadView {
            lit: now
                .buttons
                .iter()
                .filter_map(|&b| Some((Part::of(b)?, Self::glow(b, host))))
                .collect(),
            leans: [0, 1].map(|i| self.follower.lean(i, now.sticks[i])),
            triggers: [0, 1].map(|i| (self.follower.fill(i, now.triggers[i], rows[i]), NEUTRAL)),
        };
        let reach = self.follower.reach(now);
        let changed = match self.device {
            Device::Keyboard => held.keys != self.held.keys || held.locks != self.held.locks,
            Device::Controller => {
                view != self.view || reach != self.reach || now.buttons != self.held.pad.buttons
            }
        };
        self.view = view;
        self.reach = reach;
        self.held = held;
        changed && self.follows()
    }

    /// Whether something held may move at any moment.
    pub fn moving(&self) -> bool {
        let resting = self.view.leans == [(0, 0); 2] && self.view.triggers.iter().all(|t| t.0 == 0);
        self.shows_pad() && !resting
    }

    /// How far along its line a row's button lights it, from the button.
    fn reached(&self, spot: Spot) -> i32 {
        let buttons = &self.held.pad.buttons;
        let whole = |on: bool| if on { SHARES } else { 0 };
        match spot {
            Spot::Move => self.reach[2],
            Spot::Cross => whole(self.arms().contains(&true)),
            Spot::Pad(Pad::LeftTrigger) => self.reach[0],
            Spot::Pad(Pad::RightTrigger) => self.reach[1],
            Spot::Pad(Pad::Button(Button::RightStick)) => {
                whole(buttons.contains(&Button::RightStick)).max(self.reach[3])
            }
            Spot::Pad(Pad::Button(button)) => whole(buttons.contains(&button)),
        }
    }

    fn arms(&self) -> [bool; 4] {
        drawn::ARMS.map(|arm| self.view.lit.iter().any(|&(part, _)| part == arm))
    }

    // -- Keys and buttons -------------------------------------------------

    /// What a controller's button does on this page, where it is not what
    /// it does in the other menus.
    pub fn pad_key(&self, button: Button) -> Option<(Keycode, Scancode)> {
        let usual = pad::menu_key(button);
        if self.changing {
            return match button {
                Button::West => Some((Keycode::Delete, Scancode::Delete)),
                Button::North => Some((Keycode::F6, Scancode::F6)),
                _ => usual,
            };
        }
        if !self.shows_pad() {
            return usual;
        }
        // Beside the drawn controller the D-pad, A and B go about the page
        // and the rest can be tried out.
        let on_tabs = matches!(
            self.items().get(self.focus),
            Some(Item::Keyboard | Item::Controller)
        );
        match button {
            Button::DPadLeft | Button::DPadRight if on_tabs => None,
            Button::South
            | Button::East
            | Button::DPadUp
            | Button::DPadDown
            | Button::DPadLeft
            | Button::DPadRight => usual,
            _ => None,
        }
    }

    fn show_device(&mut self, device: Device) {
        if device == self.device {
            return;
        }
        let slot = self.slot();
        let button = self.focus.checked_sub(self.count());
        self.device = device;
        self.note.clear();
        self.focus = match (self.changing, slot) {
            (false, _) => device as usize,
            // The same action's slot on the other list.
            (true, Some((act, slot))) => {
                let row = self.acts().iter().position(|&a| a == act).unwrap_or(0);
                row * self.slots() + slot.min(self.slots() - 1)
            }
            (true, None) => self.count() + button.unwrap_or(0),
        };
    }

    fn back(&mut self) -> Reply {
        self.note.clear();
        if !self.changing {
            return Reply::Back;
        }
        self.changing = false;
        let items = self.items().iter();
        self.focus = items.clone().position(|&i| i == Item::Change).unwrap_or(0);
        Reply::None
    }

    pub fn key(&mut self, key: Keycode, shift: bool, host: &mut Host) -> Reply {
        if self.listening {
            return match key {
                Keycode::Escape => {
                    self.listening = false;
                    Reply::None
                }
                Keycode::F6 => self.restore(host),
                _ => Reply::None,
            };
        }
        let count = if self.changing {
            self.count() + 2
        } else {
            self.items().len()
        };
        match key {
            Keycode::Escape => return self.back(),
            Keycode::PageUp => self.show_device(Device::Keyboard),
            Keycode::PageDown => self.show_device(Device::Controller),
            Keycode::Return | Keycode::KpEnter | Keycode::Space => return self.activate(host),
            Keycode::Tab => {
                self.note.clear();
                self.focus = (self.focus + if shift { count - 1 } else { 1 }) % count;
            }
            _ if self.changing => return self.list_key(key, host),
            Keycode::Left | Keycode::Right | Keycode::Up | Keycode::Down => self.move_to(key),
            _ => (),
        }
        Reply::None
    }

    /// An arrow on the page with a drawing: the tabs, the switch and the
    /// buttons are its rows.
    fn move_to(&mut self, key: Keycode) {
        let items = self.items();
        let rows: &[&[Item]] = &[
            &[Item::Keyboard, Item::Controller],
            &[Item::Switch],
            &[Item::Change, Item::Back],
        ];
        let shown = |row: &&&[Item]| items.contains(&row[0]);
        let rows: Vec<&[Item]> = rows.iter().filter(shown).copied().collect();
        let item = items[self.focus];
        let row = rows.iter().position(|r| r.contains(&item)).unwrap_or(0);
        let column = rows[row].iter().position(|&i| i == item).unwrap_or(0);
        let to = match key {
            Keycode::Left | Keycode::Right if row == 0 => {
                return self.show_device(if key == Keycode::Left {
                    Device::Keyboard
                } else {
                    Device::Controller
                });
            }
            Keycode::Left => rows[row][0],
            Keycode::Right => rows[row][rows[row].len() - 1],
            _ => {
                let by = if key == Keycode::Up {
                    rows.len() - 1
                } else {
                    1
                };
                let row = (row + by) % rows.len();
                if row == 0 {
                    [Item::Keyboard, Item::Controller][self.device as usize]
                } else {
                    rows[row][column.min(rows[row].len() - 1)]
                }
            }
        };
        self.focus = items.iter().position(|&i| i == to).unwrap_or(0);
    }

    /// A key in the list: the slots in rows, then Defaults and Back.
    fn list_key(&mut self, key: Keycode, host: &mut Host) -> Reply {
        let (slots, count) = (self.slots(), self.count());
        let on_button = self.focus >= count;
        match key {
            Keycode::F6 => return self.restore(host),
            Keycode::Delete | Keycode::Backspace => return self.clear(host),
            Keycode::Left if on_button => self.focus = count,
            Keycode::Right if on_button => self.focus = count + 1,
            Keycode::Left if !self.focus.is_multiple_of(slots) => self.focus -= 1,
            Keycode::Right if self.focus % slots + 1 < slots => self.focus += 1,
            Keycode::Up | Keycode::Down => {
                let rows = self.acts().len();
                let (row, column) = if on_button {
                    // Defaults is under the first slots and Back the last.
                    (rows, (self.focus - count) * (slots - 1))
                } else {
                    (self.focus / slots, self.focus % slots)
                };
                let by = if key == Keycode::Up { rows } else { 1 };
                let row = (row + by) % (rows + 1);
                self.focus = if row == rows {
                    count + usize::from(column * 2 >= slots)
                } else {
                    row * slots + column
                };
            }
            _ => return Reply::None,
        }
        self.note.clear();
        Reply::None
    }

    fn activate(&mut self, host: &mut Host) -> Reply {
        if !self.changing {
            return match self.items()[self.focus] {
                Item::Keyboard => {
                    self.show_device(Device::Keyboard);
                    Reply::None
                }
                Item::Controller => {
                    self.show_device(Device::Controller);
                    Reply::None
                }
                Item::Switch => Reply::Command(Command::Controller),
                Item::Change => {
                    self.changing = true;
                    self.focus = 0;
                    Reply::None
                }
                Item::Back => self.back(),
            };
        }
        match self.slot() {
            Some((act, slot)) => {
                self.note.clear();
                // A fixed one already says so under the list.
                self.listening = !self.locked(act, slot);
                Reply::None
            }
            None if self.focus == self.count() => self.change(host, |host, device| {
                match device {
                    Device::Keyboard => host.keys = Keys::default(),
                    Device::Controller => host.buttons = Buttons::default(),
                }
                Ok(None)
            }),
            None => self.back(),
        }
    }

    // -- Changes ----------------------------------------------------------

    /// Change the choices and keep them as they were, for Ctrl+Z.
    fn change(
        &mut self,
        host: &mut Host,
        change: impl FnOnce(&mut Host, Device) -> Result<Option<Taken>, Refused>,
    ) -> Reply {
        let (keys, buttons) = (host.keys.clone(), host.buttons.clone());
        self.note.clear();
        if let Ok(Some(taken)) = change(host, self.device) {
            let from = taken.from.label();
            self.note = if taken.swapped {
                format!("Swapped with {from}")
            } else {
                format!("Taken from {from}")
            };
        }
        if keys != host.keys {
            self.keys_before.keep(keys, self.focus);
        } else if buttons != host.buttons {
            self.buttons_before.keep(buttons, self.focus);
        } else {
            return Reply::None;
        }
        Reply::Command(Command::Bindings)
    }

    fn clear(&mut self, host: &mut Host) -> Reply {
        let Some((act, slot)) = self.slot() else {
            return Reply::None;
        };
        self.change(host, |host, device| {
            match device {
                Device::Keyboard => host.keys.clear(act, slot),
                Device::Controller => host.buttons.clear(act, slot),
            }
            Ok(None)
        })
    }

    /// Put the chosen slot back as it was at first.
    fn restore(&mut self, host: &mut Host) -> Reply {
        self.listening = false;
        let Some((act, slot)) = self.slot() else {
            return Reply::None;
        };
        self.change(host, |host, device| match device {
            Device::Keyboard => host.keys.restore(act, slot),
            Device::Controller => host.buttons.restore(act, slot),
        })
    }

    fn can_undo(&self) -> bool {
        match self.device {
            Device::Keyboard => !self.keys_before.0.is_empty(),
            Device::Controller => !self.buttons_before.0.is_empty(),
        }
    }

    pub fn takes_undo(&self) -> bool {
        self.changing && !self.listening
    }

    /// Take back the last change, both sides of an exchange at once.
    pub fn undo(&mut self, host: &mut Host) -> Reply {
        let focus = match self.device {
            Device::Keyboard => self.keys_before.0.pop().map(|(keys, focus)| {
                host.keys = keys;
                focus
            }),
            Device::Controller => self.buttons_before.0.pop().map(|(buttons, focus)| {
                host.buttons = buttons;
                focus
            }),
        };
        let Some(focus) = focus else {
            self.note = "Nothing to undo".into();
            return Reply::None;
        };
        self.focus = focus;
        self.note = "Change undone".into();
        Reply::Command(Command::Bindings)
    }

    /// The key pressed while a slot waits for one.
    pub fn bind_key(&mut self, code: Scancode, host: &mut Host) -> Reply {
        match code {
            Scancode::Escape => self.key(Keycode::Escape, false, host),
            Scancode::F6 => self.restore(host),
            _ => self.bind(host, bindings::key_name(code), |host, act, slot| {
                host.keys.set(act, slot, code)
            }),
        }
    }

    /// The button pressed while a slot waits for one. Start gives up.
    pub fn bind_pad(&mut self, pad: Pad, host: &mut Host) -> Reply {
        if pad == Pad::Button(Button::Start) {
            return self.key(Keycode::Escape, false, host);
        }
        let name = pad.label(host.pad_style).to_string();
        self.bind(host, name, |host, act, slot| {
            host.buttons.set(act, slot, pad)
        })
    }

    fn bind(
        &mut self,
        host: &mut Host,
        name: String,
        set: impl FnOnce(&mut Host, Act, usize) -> Result<Option<Taken>, Refused>,
    ) -> Reply {
        let Some((act, slot)) = self.slot().filter(|_| self.listening) else {
            return Reply::None;
        };
        self.listening = false;
        let mut refused = false;
        let reply = self.change(host, |host, _| {
            let set = set(host, act, slot);
            refused = set.is_err();
            set
        });
        if refused {
            self.note = format!("{name} cannot be chosen");
        }
        reply
    }

    // -- The pointer ------------------------------------------------------

    fn slot_rect(&self, row: usize, slot: usize) -> Rect {
        let (left, pitch, width) = match self.device {
            Device::Keyboard => (PANEL.right - 22 - 312, 106, 99),
            Device::Controller => (PANEL.left + 250, 150, 140),
        };
        let left = left + slot as i32 * pitch;
        let top = SLOT_TOP + row as i32 * SLOT_ROW;
        Rect::new(left, top, left + width, top + SLOT_ROW - 2)
    }

    fn item_rect(item: Item) -> Rect {
        match item {
            Item::Keyboard => TABS[0],
            Item::Controller => TABS[1],
            Item::Switch => SWITCH,
            Item::Change => BUTTONS[0],
            Item::Back => BUTTONS[1],
        }
    }

    fn hit(&self, x: i32, y: i32) -> Option<usize> {
        let at = |rects: &[Rect]| rects.iter().position(|r| r.contains(x, y));
        if self.listening_keys() {
            return at(&ANSWERS).map(|i| ANSWER + i);
        }
        if self.listening {
            return None;
        }
        if !self.changing {
            let rects: Vec<_> = self.items().iter().map(|&i| Self::item_rect(i)).collect();
            return at(&rects);
        }
        let slots = self.slots();
        (0..self.count())
            .find(|&i| self.slot_rect(i / slots, i % slots).contains(x, y))
            .or_else(|| Some(self.count() + at(&BUTTONS)?))
    }

    pub fn pointer(&mut self, x: i32, y: i32, click: bool, host: &mut Host) -> Reply {
        let hit = self.hit(x, y);
        if self.listening {
            if !click {
                return Reply::None;
            }
            // Anywhere else a click gives up, as in the PoP2 port.
            if hit == Some(ANSWER) {
                return self.restore(host);
            }
            self.listening = false;
            return Reply::None;
        }
        let Some(hit) = hit else {
            return Reply::None;
        };
        if hit != self.focus {
            self.focus = hit;
            self.note.clear();
        }
        if click {
            self.activate(host)
        } else {
            Reply::None
        }
    }

    fn layer(&self) -> usize {
        self.device as usize + 2 * usize::from(self.changing)
    }

    /// What the pointer would press at a point, if anything.
    pub fn pointed(&self, x: i32, y: i32) -> Option<Target> {
        Some(Target::new(self.layer(), self.hit(x, y)?))
    }

    /// What Enter would press now, if anything.
    pub fn focused(&self) -> Option<Target> {
        (!self.listening).then(|| Target::new(self.layer(), self.focus))
    }

    // -- The drawing ------------------------------------------------------

    pub fn render(&self, canvas: &mut Canvas<'_>, host: &Host, back: &str) {
        canvas.panel(PANEL);
        let title = match (self.changing, self.device) {
            (false, _) => "Controls",
            (true, Device::Keyboard) => "Keyboard keys",
            (true, Device::Controller) => "Controller buttons",
        };
        canvas.heading(title, MIDDLE, PANEL.top + 12, ui::ACCENT, Align::Centre);
        if self.changing {
            return self.render_list(canvas, host);
        }
        let focused = |item| self.items()[self.focus] == item;
        for (i, label) in ["Keyboard", "Controller"].into_iter().enumerate() {
            let shown = self.device as usize == i;
            let edge = if focused([Item::Keyboard, Item::Controller][i]) {
                ui::ACCENT
            } else if shown {
                ui::ACTIVE
            } else {
                ui::ROW_EDGE
            };
            let fill = if shown { ui::ACTIVE_FILL } else { ui::ROW };
            canvas.rectangle(TABS[i], fill, edge);
            let (x, y) = TABS[i].middle();
            let colour = if shown { ui::TEXT } else { ui::MUTED };
            canvas.text_middle(label, x, y, colour, TABS[i].width() - 8);
        }
        let change = match self.device {
            Device::Keyboard => {
                self.render_keyboard(canvas, host);
                "Change keys..."
            }
            Device::Controller => {
                self.render_pad(canvas, host);
                let chosen = focused(Item::Switch);
                if chosen {
                    canvas.rectangle(SWITCH, ui::SELECTED, ui::ACCENT);
                }
                let (left, top) = (SWITCH.left + 10, SWITCH.top + 4);
                canvas.check(left, top, host.controller);
                let label = "Use controller";
                let at = (left + 20, top + 1);
                canvas.text(label, at.0, at.1, ui::TEXT, Align::Left, None);
                "Change buttons..."
            }
        };
        canvas.button(BUTTONS[0], change, focused(Item::Change));
        canvas.button(BUTTONS[1], back, focused(Item::Back));
    }

    /// A held key's colour: its action's, brighter.
    fn bright(colour: Rgb) -> Rgb {
        drawn::tone(colour, 1.0, 50.0)
    }

    /// The colour of a held button's words and lines on the dark panel.
    fn pale(colour: Rgb) -> Rgb {
        drawn::tone(colour, 0.7, 76.5)
    }

    fn render_keyboard(&self, canvas: &mut Canvas<'_>, host: &Host) {
        drawn::draw_case(canvas, KEYBOARD, self.held.locks);
        let keys = drawn::keyboard();
        for key in &keys {
            let colour = host.keys.action(key.code).map(Act::colour);
            let held = self.held.keys.contains(&key.code);
            let shown = if held {
                Some(colour.map_or(NEUTRAL, Self::bright))
            } else {
                colour
            };
            drawn::draw_key(canvas, KEYBOARD, key, shown, held);
        }
        let held: Vec<_> = self
            .held
            .keys
            .iter()
            .map(|&c| host.keys.action(c))
            .collect();
        let bound = |act| (0..KEY_SLOTS).filter_map(move |slot| host.keys.get(act, slot));
        let mut legend: Vec<(&str, &[Act])> = vec![
            ("Move", &[Act::Left, Act::Right]),
            ("Up / Jump", &[Act::Up]),
            ("Down / Crouch", &[Act::Down]),
            ("Grab / Step", &[Act::Grab]),
            ("Sword / Strike", &[Act::Sword]),
            ("Time left", &[Act::Time]),
            ("Pause", &[Act::Pause]),
            ("Game menu", &[Act::Menu]),
        ];
        let jumps: [(&str, &[Act]); 3] = [
            ("Jump left", &[Act::JumpLeft]),
            ("Jump right", &[Act::JumpRight]),
            ("Jump forward", &[Act::JumpForward]),
        ];
        legend.extend(jumps.iter().filter(|(_, acts)| bound(acts[0]).count() > 0));
        let rows = legend.len().div_ceil(2) as i32;
        let height = (rows - 1) * LEGEND_ROW + 12;
        let top = (LEGEND.0 + LEGEND.1 - height) / 2;
        for (i, (label, acts)) in legend.into_iter().enumerate() {
            let (x, y) = (LEGEND_LEFT[i % 2], top + (i / 2) as i32 * LEGEND_ROW);
            let colour = acts[0].colour();
            let lit = acts.iter().any(|&act| held.contains(&Some(act)));
            let key = if lit { Self::bright(colour) } else { colour };
            drawn::swatch(canvas, (x, y), key);
            // Keys that are not on the drawing are named beside the action.
            let elsewhere: Vec<_> = acts
                .iter()
                .flat_map(|&act| bound(act))
                .filter(|&code| keys.iter().all(|key| key.code != code))
                .map(bindings::key_name)
                .collect();
            let none = |&act: &Act| bound(act).count() == 0;
            let missing = acts.iter().any(none);
            let mut words = label.to_string();
            if !elsewhere.is_empty() {
                words += &format!(" ({})", elsewhere.join(", "));
            } else if acts.iter().all(none) {
                words += " (none)";
            }
            let colour = if missing {
                ui::ERROR
            } else if lit {
                Self::pale(colour)
            } else {
                ui::TEXT
            };
            let room = [LEGEND_LEFT[1], PANEL.right - 10][i % 2] - x - 26;
            canvas.text(&words, x + 20, y + 2, colour, Align::Left, Some(room));
        }
    }

    /// What a control does, in the few words there is room for beside it.
    fn short(spot: Spot, host: &Host) -> Option<&'static str> {
        let act = match spot {
            Spot::Move | Spot::Cross => Act::Left,
            Spot::Pad(pad) => host.buttons.action(pad)?,
        };
        Some(match act {
            Act::Left | Act::Right => "Move",
            Act::Up => "Jump",
            Act::Down => "Crouch",
            Act::Grab => "Grab",
            Act::Sword => "Sword",
            Act::Time => "Time left",
            Act::Pause => "Pause",
            Act::Menu => "Menu",
            Act::JumpForward => "Jump forward",
            Act::JumpLeft => "Jump left",
            Act::JumpRight => "Jump right",
        })
    }

    fn render_pad(&self, canvas: &mut Canvas<'_>, host: &Host) {
        let style = host.pad_style;
        drawn::draw_pad(canvas, style, PAD, &self.view);
        if let Some(plan) = Plan::of(style) {
            for group in drawn::groups(style) {
                self.render_group(canvas, host, &plan, group);
            }
        }
        let y = PAD.1 + drawn::PAD_HEIGHT + 8;
        let (words, colour) = match &host.pad_name {
            _ if host.no_pads => ("Controller support is unavailable here", ui::MUTED),
            _ if !host.controller => ("Controller input is switched off", ui::MUTED),
            Some(name) => (name.as_str(), ui::ACCENT),
            None => ("No controller connected", ui::MUTED),
        };
        let room = Some(PANEL.width() - 40);
        canvas.text(words, MIDDLE, y, colour, Align::Centre, room);
        let [left, right] =
            [Button::LeftStick, Button::RightStick].map(|button| Pad::Button(button).label(style));
        let words = format!("Hold {left} and {right} to restart the level");
        canvas.text(&words, MIDDLE, y + 16, ui::MUTED, Align::Centre, room);
    }

    /// The rows of the buttons one line leads to, its bracket and the line.
    /// A held button lights its way to its row: a trigger or a stick as far
    /// as it is pulled or pushed.
    fn render_group(
        &self,
        canvas: &mut Canvas<'_>,
        host: &Host,
        plan: &Plan,
        group: &drawn::Group,
    ) {
        let rows: Vec<_> = group
            .spots
            .iter()
            .filter_map(|&spot| Some((spot, Self::short(spot, host)?)))
            .zip((0..).map(|row| group.first + row * PAD_ROW))
            .collect();
        let Some(&(_, last)) = rows.last() else {
            return;
        };
        if group.face {
            plan.draw_frame(canvas, PAD);
        }
        plan.draw(canvas, PAD, &plan.line(group));
        for &((spot, _), y) in &rows {
            plan.draw(canvas, PAD, &plan.lead(group, spot, y));
        }
        let bracket = drawn::bracket(group.right);
        let ends = (
            group.first.min(group.line) - drawn::TICK,
            last.max(group.line) + drawn::TICK,
        );
        plan.draw(canvas, PAD, &[(bracket, ends.0), (bracket, ends.1)]);
        for ((spot, label), y) in rows {
            let share = self.reached(spot);
            let colour = Self::spot_glow(spot, host);
            if share > 0 {
                let way = plan.way(group, spot, y);
                let lit = f64::from(share) * way.len() as f64 / f64::from(SHARES);
                let lit = lit.round_ties_even() as usize;
                for &at in &way[..lit] {
                    let colour = if plan.over_light(at) {
                        deep(colour)
                    } else {
                        Self::pale(colour)
                    };
                    canvas.point(PAD.0 + at.0, PAD.1 + at.1, colour);
                }
            }
            let (x, y) = (PAD.0 + bracket, PAD.1 + y);
            let left = if group.right { x + 4 } else { x - 21 };
            let glow = Glow {
                colour,
                share,
                arms: self.arms(),
                side: self.view.leans[0].0,
            };
            drawn::draw_icon(canvas, (left, y - 6), host.pad_style, spot, glow);
            let words = drawn::faded(ui::TEXT, Self::pale(colour), share);
            let (at, align) = if group.right {
                (left + 21, Align::Left)
            } else {
                (left - 6, Align::Right)
            };
            canvas.text(label, at, y - 4, words, align, Some(120));
        }
    }

    fn render_list(&self, canvas: &mut Canvas<'_>, host: &Host) {
        let keys = self.device == Device::Keyboard;
        let header = PANEL.top + 38;
        let left = PANEL.left + 40;
        canvas.text("Action", left, header, ui::MUTED, Align::Left, None);
        for slot in 0..self.slots() {
            let (x, _) = self.slot_rect(0, slot).middle();
            let kind = if keys { "Key" } else { "Button" };
            let words = format!("{kind} {}", slot + 1);
            canvas.text(&words, x, header, ui::MUTED, Align::Centre, None);
        }
        let room = self.slot_rect(0, 0).left - left - 8;
        for (row, &act) in self.acts().iter().enumerate() {
            let y = SLOT_TOP + row as i32 * SLOT_ROW + 5;
            canvas.rectangle(
                Rect::new(left - 18, y, left - 10, y + 8),
                act.colour(),
                ui::mix(act.colour(), ui::BLACK, 0.4),
            );
            // An action left without a key or a button stands out, unless the
            // player can do without it.
            let spare = matches!(
                act,
                Act::JumpForward | Act::JumpLeft | Act::JumpRight | Act::Time
            ) || (!keys && matches!(act, Act::Up | Act::Down));
            let bound = |slot| match self.device {
                Device::Keyboard => host.keys.get(act, slot).is_some(),
                Device::Controller => host.buttons.get(act, slot).is_some(),
            };
            let colour = if spare || (0..self.slots()).any(bound) {
                ui::TEXT
            } else {
                ui::ERROR
            };
            canvas.text(act.label(), left, y, colour, Align::Left, Some(room));
            for slot in 0..self.slots() {
                self.render_slot(canvas, host, row, slot);
            }
        }
        self.render_hint(canvas, host);
        for (i, label) in ["Defaults", "Back"].into_iter().enumerate() {
            canvas.button(BUTTONS[i], label, self.focus == self.count() + i);
        }
    }

    fn render_slot(&self, canvas: &mut Canvas<'_>, host: &Host, row: usize, slot: usize) {
        let act = self.acts()[row];
        let rect = self.slot_rect(row, slot);
        let chosen = self.focus == row * self.slots() + slot;
        let listening = chosen && self.listening;
        let fill = if listening {
            ui::LISTENING
        } else if chosen {
            ui::SELECTED
        } else {
            ui::ROW
        };
        let edge = if chosen {
            ui::ACCENT
        } else {
            ui::ROW_EDGE_SOFT
        };
        canvas.rectangle(rect, fill, edge);
        let (x, y) = rect.middle();
        let room = rect.width() - 4;
        if listening {
            return canvas.text_middle("Press...", x, y, ui::ACCENT, room);
        }
        let colour = if self.locked(act, slot) {
            ui::MUTED
        } else {
            ui::TEXT
        };
        let (name, icon) = match self.device {
            Device::Keyboard => (host.keys.get(act, slot).map(bindings::key_name), None),
            Device::Controller => {
                let pad = host.buttons.get(act, slot);
                (
                    pad.map(|pad| pad.label(host.pad_style).to_string()),
                    pad.map(Spot::Pad)
                        .filter(|&spot| drawn::has_icon(host.pad_style, spot)),
                )
            }
        };
        let Some(name) = name else {
            return canvas.text_middle("-", x, y, ui::MUTED, room);
        };
        let Some(icon) = icon else {
            return canvas.text_middle(&name, x, y, colour, room);
        };
        let beside = drawn::ICON_WIDTH + 5;
        let left = x - (beside + canvas.text_width(&name)) / 2;
        let at = (left, rect.top + 3);
        drawn::draw_icon(canvas, at, host.pad_style, icon, Glow::default());
        canvas.text(&name, left + beside, y - 4, colour, Align::Left, None);
    }

    /// The lines under the list: what a wait can end with, what the last
    /// change did, or what the keys or buttons do here.
    fn render_hint(&self, canvas: &mut Canvas<'_>, host: &Host) {
        let room = Some(PANEL.width() - 32);
        let line = |canvas: &mut Canvas<'_>, words: &str, y, colour| {
            canvas.text(words, MIDDLE, y, colour, Align::Centre, room);
        };
        let keys = self.device == Device::Keyboard;
        if let (Some((act, slot)), true) = (self.slot(), self.listening_keys()) {
            let first = match Keys::default().get(act, slot) {
                Some(code) => format!("F6  Restore {}", bindings::key_name(code)),
                None => "F6  Leave empty".into(),
            };
            canvas.button(ANSWERS[0], &first, false);
            canvas.button(ANSWERS[1], "Esc  Cancel", false);
            return;
        }
        if !keys {
            let words = "The D-pad and the left stick always move and jump";
            line(canvas, words, HINT - 22, ui::MUTED);
        }
        if self.listening {
            let start = Pad::Button(Button::Start).label(host.pad_style);
            let words = format!("Press a button     {start}: cancel");
            return line(canvas, &words, HINT, ui::ACCENT);
        }
        let undo = if self.can_undo() && !host.by_pad {
            "     Ctrl-Z: undo"
        } else {
            ""
        };
        if !self.note.is_empty() {
            return line(canvas, &format!("{}{undo}", self.note), HINT, ui::ACCENT);
        }
        if self.fixed() {
            let words = if keys {
                "This key always stays. Choose others beside it"
            } else {
                "This button always stays. Choose another beside it"
            };
            return line(canvas, words, HINT, ui::MUTED);
        }
        if host.by_pad {
            return Self::render_pad_hint(canvas, host.pad_style);
        }
        let words = format!("Enter: change     Del: clear     F6: default{undo}");
        line(canvas, &words, HINT, ui::MUTED);
    }

    /// What the four face buttons do in the list, beside their pictures.
    fn render_pad_hint(canvas: &mut Canvas<'_>, style: Style) {
        const GAP: i32 = 22;
        let hints = [
            (Button::South, "Change"),
            (Button::West, "Clear"),
            (Button::North, "Default"),
            (Button::East, "Back"),
        ];
        let beside = drawn::ICON_WIDTH + 4;
        let widths = hints.map(|(_, label)| beside + canvas.text_width(label));
        let mut x = MIDDLE - (widths.iter().sum::<i32>() + GAP * 3) / 2;
        for ((button, label), width) in hints.into_iter().zip(widths) {
            let spot = Spot::Pad(Pad::Button(button));
            drawn::draw_icon(canvas, (x, HINT - 2), style, spot, Glow::default());
            canvas.text(label, x + beside, HINT, ui::MUTED, Align::Left, None);
            x += width + GAP;
        }
    }
}

/// A held button's line over the light shell: its colour as strong as can
/// be and no lighter than the shell lets it read.
fn deep(colour: Rgb) -> Rgb {
    let [r, g, b] = colour.map(f64::from);
    let (low, high) = (r.min(g).min(b), r.max(g).max(b));
    let saturation = if high > 0.0 { (high - low) / high } else { 0.0 };
    let value = 0.62_f64 * 255.0;
    if high <= low {
        // Without a hue it is red, as the PoP2 port's conversion has it.
        return [value, value * 0.1, value * 0.1].map(|v| v.round_ties_even() as u8);
    }
    let floor = value * (1.0 - saturation.max(0.9));
    [r, g, b].map(|c| (floor + (c - low) / (high - low) * (value - floor)).round_ties_even() as u8)
}

/// The sticks and triggers in whole pixels of the drawing. A value moves it
/// only once it is past the middle between two pixels by a little more, so a
/// stick held still never flickers between them.
#[derive(Default)]
struct Follower {
    leans: [(i32, i32); 2],
    rows: [i32; 2],
    reach: [i32; 4],
}

impl Follower {
    /// Where a stick at rest may stand, and a trigger.
    const DEAD: f32 = 0.12;
    const FLOOR: f32 = 0.04;

    fn step(before: i32, target: f32) -> i32 {
        if (target - before as f32).abs() < 0.7 {
            before
        } else {
            target.round_ties_even() as i32
        }
    }

    /// How far out of its dead zone a stick is, from 0 to 1.
    fn pushed((x, y): (f32, f32)) -> f32 {
        ((x.hypot(y) - Self::DEAD) / (1.0 - Self::DEAD)).clamp(0.0, 1.0)
    }

    fn lean(&mut self, stick: usize, at: (f32, f32)) -> (i32, i32) {
        let far = at.0.hypot(at.1);
        let scale = if far > 0.0 {
            Self::pushed(at) * drawn::STICK_TRAVEL as f32 / far
        } else {
            0.0
        };
        let before = self.leans[stick];
        let mut x = Self::step(before.0, at.0 * scale);
        let mut y = Self::step(before.1, at.1 * scale);
        // Within the well: a full lean on the diagonal is three pixels each
        // way.
        while (x * x + y * y) as f32 > (drawn::STICK_TRAVEL as f32 + 0.3).powi(2) {
            if x.abs() >= y.abs() {
                x -= x.signum();
            } else {
                y -= y.signum();
            }
        }
        self.leans[stick] = (x, y);
        (x, y)
    }

    fn pulled(value: f32) -> f32 {
        if value < Self::FLOOR {
            0.0
        } else {
            value.min(1.0)
        }
    }

    fn fill(&mut self, trigger: usize, value: f32, rows: i32) -> i32 {
        let target = Self::pulled(value) * rows as f32;
        self.rows[trigger] = Self::step(self.rows[trigger], target).min(rows);
        self.rows[trigger]
    }

    /// How far the triggers and the sticks light their lines.
    fn reach(&mut self, held: &pad::Held) -> [i32; 4] {
        let [left, right] = held.triggers.map(Self::pulled);
        let [move_, aim] = held.sticks.map(Self::pushed);
        for (reach, to) in self.reach.iter_mut().zip([left, right, move_, aim]) {
            *reach = Self::step(*reach, to * SHARES as f32);
        }
        self.reach
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(device: Device) -> Controls {
        Controls {
            device,
            changing: true,
            ..Controls::default()
        }
    }

    fn press(page: &mut Controls, host: &mut Host, keys: &[Keycode]) {
        for &key in keys {
            page.key(key, false, host);
        }
    }

    #[test]
    fn the_tabs_the_switch_and_the_buttons_are_the_rows_of_the_page() {
        let (mut page, mut host) = (Controls::default(), Host::default());
        let item = |page: &Controls| page.items()[page.focus];
        press(&mut page, &mut host, &[Keycode::Down]);
        assert_eq!(item(&page), Item::Change);
        press(&mut page, &mut host, &[Keycode::Right, Keycode::Down]);
        assert_eq!(item(&page), Item::Keyboard, "Down goes round to its tab");
        press(&mut page, &mut host, &[Keycode::Right]);
        assert_eq!(item(&page), Item::Controller);
        assert!(page.shows_pad());
        press(&mut page, &mut host, &[Keycode::Down]);
        assert!(matches!(
            page.key(Keycode::Return, false, &mut host),
            Reply::Command(Command::Controller)
        ));
        press(&mut page, &mut host, &[Keycode::Down, Keycode::Return]);
        assert!(page.changing && page.focus == 0);
        assert!(matches!(
            page.key(Keycode::Escape, false, &mut host),
            Reply::None
        ));
        assert_eq!(item(&page), Item::Change);
        assert!(matches!(
            page.key(Keycode::Escape, false, &mut host),
            Reply::Back
        ));
    }

    #[test]
    fn page_up_and_down_keep_the_action_on_both_lists() {
        let (mut page, mut host) = (list(Device::Keyboard), Host::default());
        let sword = ACTS.iter().position(|&a| a == Act::Sword).unwrap();
        page.focus = sword * KEY_SLOTS + 2;
        press(&mut page, &mut host, &[Keycode::PageDown]);
        assert_eq!(page.slot(), Some((Act::Sword, 1)));
        press(&mut page, &mut host, &[Keycode::PageUp]);
        assert_eq!(page.slot(), Some((Act::Sword, 1)));
        // The controller has no Left to give a button to.
        page.focus = 0;
        press(&mut page, &mut host, &[Keycode::PageDown]);
        assert_eq!(page.slot(), Some((Act::Up, 0)));
        page.focus = page.count() + 1;
        press(&mut page, &mut host, &[Keycode::PageUp]);
        assert_eq!(page.focus, page.count() + 1, "Back stays Back");
    }

    #[test]
    fn slots_move_in_rows_then_to_the_buttons() {
        let (mut page, mut host) = (list(Device::Keyboard), Host::default());
        let defaults = page.count();
        press(&mut page, &mut host, &[Keycode::Right, Keycode::Right]);
        assert_eq!(page.focus, 2);
        press(&mut page, &mut host, &[Keycode::Right]);
        assert_eq!(page.focus, 2, "there is nothing further right");
        press(&mut page, &mut host, &[Keycode::Up]);
        assert_eq!(page.focus, defaults + 1);
        press(&mut page, &mut host, &[Keycode::Left]);
        assert_eq!(page.focus, defaults);
        press(&mut page, &mut host, &[Keycode::Down]);
        assert_eq!(page.focus, 0);
        press(&mut page, &mut host, &[Keycode::Down]);
        assert_eq!(page.focus, KEY_SLOTS);
        page.key(Keycode::Tab, true, &mut host);
        assert_eq!(page.focus, KEY_SLOTS - 1);
    }

    #[test]
    fn a_change_swaps_and_undo_takes_both_sides_back() {
        let (mut page, mut host) = (list(Device::Keyboard), Host::default());
        press(&mut page, &mut host, &[Keycode::Return]);
        assert!(page.listening_keys());
        let reply = page.bind_key(Scancode::Right, &mut host);
        assert!(matches!(reply, Reply::Command(Command::Bindings)));
        assert_eq!(page.note, "Swapped with Right");
        assert_eq!(host.keys.get(Act::Right, 0), Some(Scancode::Left));
        // Into an empty slot it only leaves the other.
        let empty = Act::Up as usize * KEY_SLOTS + 2;
        page.focus = empty;
        press(&mut page, &mut host, &[Keycode::Return]);
        page.bind_key(Scancode::Space, &mut host);
        assert_eq!(page.note, "Taken from Show time left");
        page.focus = 5;
        assert!(page.takes_undo());
        page.undo(&mut host);
        assert_eq!((page.focus, page.note.as_str()), (empty, "Change undone"));
        assert_eq!(host.keys.action(Scancode::Space), Some(Act::Time));
        page.undo(&mut host);
        assert_eq!(host.keys, Keys::default());
        assert!(matches!(page.undo(&mut host), Reply::None));
        assert_eq!(page.note, "Nothing to undo");
        // Defaults is one change too, and one that changes nothing is none.
        host.keys.clear(Act::Grab, 0);
        page.focus = page.count();
        press(&mut page, &mut host, &[Keycode::Return, Keycode::Return]);
        assert_eq!(host.keys, Keys::default());
        assert_eq!(page.keys_before.0.len(), 1);
        page.undo(&mut host);
        assert_eq!(host.keys.get(Act::Grab, 0), None);
    }

    #[test]
    fn a_wait_ends_with_its_first_key_again_or_with_none() {
        let (mut page, mut host) = (list(Device::Keyboard), Host::default());
        host.keys.clear(Act::Left, 0);
        press(&mut page, &mut host, &[Keycode::Return]);
        page.bind_key(Scancode::F6, &mut host);
        assert!(!page.listening);
        assert_eq!(host.keys, Keys::default());
        press(&mut page, &mut host, &[Keycode::Return]);
        page.bind_key(Scancode::Escape, &mut host);
        assert!(!page.listening && host.keys == Keys::default());
        press(&mut page, &mut host, &[Keycode::Return]);
        page.bind_key(Scancode::LAlt, &mut host);
        assert!(page.note.ends_with("cannot be chosen"), "{}", page.note);
        // With the pointer: one of the two answers, or a click anywhere else.
        host.keys.clear(Act::Left, 0);
        press(&mut page, &mut host, &[Keycode::Return]);
        let (x, y) = ANSWERS[0].middle();
        assert_eq!(page.pointed(x, y).map(|t| t.item), Some(ANSWER));
        page.pointer(x, y, true, &mut host);
        assert_eq!(host.keys, Keys::default());
        press(&mut page, &mut host, &[Keycode::Return]);
        page.pointer(0, 0, false, &mut host);
        assert!(page.listening);
        page.pointer(0, 0, true, &mut host);
        assert!(!page.listening);
    }

    #[test]
    fn fixed_slots_never_wait_and_a_controller_clears_and_restores() {
        let (mut page, mut host) = (list(Device::Controller), Host::default());
        let menu = PAD_ACTS.len() - 1;
        page.focus = menu * BUTTON_SLOTS;
        press(&mut page, &mut host, &[Keycode::Return, Keycode::Delete]);
        assert!(!page.listening && page.fixed());
        assert_eq!(host.buttons, Buttons::default());
        page.focus = 0;
        let does = |page: &Controls, button| page.pad_key(button).map(|key| key.0);
        assert_eq!(does(&page, Button::West), Some(Keycode::Delete));
        assert_eq!(does(&page, Button::North), Some(Keycode::F6));
        press(&mut page, &mut host, &[Keycode::Delete]);
        assert_eq!(host.buttons.get(Act::Up, 0), None);
        press(&mut page, &mut host, &[Keycode::F6]);
        assert_eq!(host.buttons, Buttons::default());
        // Waiting, any button can be chosen but Start, which gives up.
        press(&mut page, &mut host, &[Keycode::Return]);
        assert!(page.listening_buttons());
        page.bind_pad(Pad::Button(Button::Start), &mut host);
        assert!(!page.listening && host.buttons == Buttons::default());
        press(&mut page, &mut host, &[Keycode::Return]);
        page.bind_pad(Pad::Button(Button::West), &mut host);
        assert_eq!(page.note, "Swapped with Sword / Strike");
    }

    #[test]
    fn beside_the_drawn_controller_only_a_few_buttons_act() {
        let mut page = Controls::default();
        assert!(page.pad_key(Button::RightShoulder).is_some());
        page.show_device(Device::Controller);
        assert!(page.shows_pad());
        for button in [Button::North, Button::Start, Button::LeftShoulder] {
            assert_eq!(page.pad_key(button), None, "{button:?}");
        }
        assert_eq!(page.pad_key(Button::DPadLeft), None, "it stays on its tab");
        assert!(page.pad_key(Button::DPadDown).is_some());
        assert!(page.pad_key(Button::East).is_some());
        page.focus = page.items().len() - 1;
        assert!(page.pad_key(Button::DPadLeft).is_some());
    }

    #[test]
    fn the_drawn_controller_leans_and_fills_as_the_real_one_is_held() {
        let (mut page, host) = (Controls::default(), Host::default());
        page.show_device(Device::Controller);
        let held = |x, y, pull| Held {
            pad: pad::Held {
                buttons: vec![Button::South],
                sticks: [(x, y), (0.0, 0.0)],
                triggers: [pull, 0.0],
            },
            ..Held::default()
        };
        assert!(page.follow(held(1.0, 0.0, 0.0), &host));
        assert_eq!(page.view.leans[0], (4, 0));
        assert_eq!(page.view.lit, [(Part::South, Act::Up.colour())]);
        assert_eq!(page.reached(Spot::Move), SHARES);
        assert_eq!(page.reached(Spot::Pad(Pad::Button(Button::South))), SHARES);
        assert!(page.moving());
        assert!(!page.follow(held(1.0, 0.0, 0.0), &host), "nothing moved");
        page.follow(held(0.71, -0.71, 0.5), &host);
        assert_eq!(page.view.leans[0], (3, -3), "no further on the diagonal");
        assert_eq!(page.reached(Spot::Pad(Pad::LeftTrigger)), SHARES / 2);
        // Near the middle between two pixels it stays where it was.
        page.follow(held(0.0, 0.0, 0.0), &host);
        assert_eq!(page.view.leans[0], (0, 0));
        page.follow(held(0.12 + 0.88 * 0.15, 0.0, 0.0), &host);
        assert_eq!(page.view.leans[0], (0, 0));
        page.follow(held(0.05, 0.08, 0.02), &host);
        assert_eq!((page.reach, page.view.triggers[0].0), ([0; 4], 0));
    }

    #[test]
    fn the_keyboard_follows_held_keys_only_while_it_shows() {
        let (mut page, host) = (Controls::default(), Host::default());
        let held = || Held {
            keys: vec![Scancode::LShift],
            ..Held::default()
        };
        assert!(page.follow(held(), &host));
        assert!(!page.follow(held(), &host));
        page.changing = true;
        assert!(!page.follow(Held::default(), &host));
    }
}
