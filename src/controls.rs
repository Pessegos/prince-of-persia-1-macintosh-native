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
    scroll::Scroll,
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

/// The controller's list.
const SLOT_TOP: i32 = PANEL.top + 58;
const SLOT_ROW: i32 = 20;
/// The keyboard's list shows this many rows of its own at a time. An action's
/// other keys share one cell, which opens into two for the second of them.
const KEY_LIST: Rect = Rect::new(PANEL.left + 14, 64, 562, 303);
const KEY_ROWS: i32 = 10;
const KEY_ROW: i32 = 24;
const MAIN_KEY: (i32, i32) = (250, 352);
const OTHER_KEYS: (i32, i32) = (360, 560);
const OTHERS: [(i32, i32); 2] = [(360, 458), (462, 560)];
const TRACK: Rect = Rect::new(570, 77, 574, 287);
const HINT: i32 = 320;
const FIXED_KEY: &str = "Fixed key. Use Other keys";
const FIXED_BUTTON: &str = "Fixed button. Use Button 2";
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

/// What there is beside the keyboard's list, to scroll it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Beside {
    Up,
    Down,
    Track,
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
    /// A line for the list, such as what a change did, and whether it says
    /// that one could not be made.
    note: String,
    refused: bool,
    /// Where the keyboard's list is.
    scroll: Scroll,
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

    /// An action as the list names it. The keyboard's has less room.
    fn label(&self, act: Act) -> &'static str {
        match act {
            Act::Grab if self.device == Device::Keyboard => "Grab / Step",
            _ => act.label(),
        }
    }

    fn say(&mut self, words: impl Into<String>) {
        self.note = words.into();
        self.refused = false;
    }

    /// Say why the chosen slot never changes.
    fn say_fixed(&mut self) -> Reply {
        self.say(match self.device {
            Device::Keyboard => FIXED_KEY,
            Device::Controller => FIXED_BUTTON,
        });
        Reply::None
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

    // -- The keyboard's list ----------------------------------------------

    /// Whether the list that scrolls shows.
    fn lists_keys(&self) -> bool {
        self.changing && self.device == Device::Keyboard
    }

    /// The list from its top, with the chosen slot's row in sight.
    fn open(&mut self) {
        self.changing = true;
        self.scroll = Scroll::bouncing(ACTS.len() as i32 * KEY_ROW, KEY_ROWS * KEY_ROW);
        self.bring();
        self.scroll.settle();
    }

    /// Bring the chosen slot's row into sight. Defaults and Back are always.
    fn bring(&mut self) {
        if self.lists_keys() && self.focus < self.count() {
            let top = (self.focus / KEY_SLOTS) as i32 * KEY_ROW;
            self.scroll.reveal(top, top + KEY_ROW);
        }
    }

    /// The rows that are whole where the list is going.
    fn rows_ahead(&self) -> std::ops::RangeInclusive<usize> {
        let to = self.scroll.target();
        let (first, last) = ((to + KEY_ROW - 1) / KEY_ROW, to / KEY_ROW + KEY_ROWS - 1);
        first as usize..=last as usize
    }

    /// Move the list itself. The chosen slot stays among the rows in sight.
    fn move_list(&mut self, change: impl FnOnce(&mut Scroll)) {
        let before = self.scroll.target();
        change(&mut self.scroll);
        if self.scroll.target() == before {
            return;
        }
        self.note.clear();
        if self.focus < self.count() {
            let ahead = self.rows_ahead();
            let row = (self.focus / KEY_SLOTS).clamp(*ahead.start(), *ahead.end());
            self.focus = row * KEY_SLOTS + self.focus % KEY_SLOTS;
        }
    }

    /// Glide `notches` of the wheel up, a row each.
    pub fn wheel(&mut self, notches: f32) {
        if self.lists_keys() && !self.listening && !self.holding() {
            self.move_list(|list| list.by(-notches * KEY_ROW as f32));
        }
    }

    /// The pointer holds the list's bar.
    pub fn holding(&self) -> bool {
        self.scroll.held()
    }

    /// The left button came up, or the list stops being there to hold.
    pub fn release(&mut self) {
        if self.holding() {
            self.move_list(|list| list.let_go_on(KEY_ROW));
        }
    }

    /// Glide on to `now`. True when the page needs drawing.
    pub fn animate(&mut self, now: std::time::Instant) -> bool {
        self.lists_keys() && self.scroll.animate(now)
    }

    /// Whether the page moves, or something held may move it at any moment.
    pub fn moving(&self) -> bool {
        if self.lists_keys() {
            return self.scroll.moving();
        }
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
        if self.changing {
            self.open();
        }
    }

    fn back(&mut self) -> Reply {
        self.note.clear();
        if !self.changing {
            return Reply::Back;
        }
        self.release();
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
                self.bring();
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
                    // Defaults is under the first slots and Back the others.
                    (rows, self.focus - count)
                } else {
                    (self.focus / slots, self.focus % slots)
                };
                let by = if key == Keycode::Up { rows } else { 1 };
                let row = (row + by) % (rows + 1);
                self.focus = if row == rows {
                    count + column.min(1)
                } else {
                    row * slots + column
                };
            }
            _ => return Reply::None,
        }
        self.note.clear();
        self.bring();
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
                    self.focus = 0;
                    self.open();
                    Reply::None
                }
                Item::Back => self.back(),
            };
        }
        match self.slot() {
            Some(_) if self.fixed() => self.say_fixed(),
            Some(_) => {
                self.release();
                self.note.clear();
                self.listening = true;
                Reply::None
            }
            None if self.focus == self.count() => {
                let done = match self.device {
                    Device::Keyboard => "Default keys restored",
                    Device::Controller => "Default buttons restored",
                };
                self.change(host, done, |host, device| {
                    match device {
                        Device::Keyboard => host.keys = Keys::default(),
                        Device::Controller => host.buttons = Buttons::default(),
                    }
                    Ok(None)
                })
            }
            None => self.back(),
        }
    }

    // -- Changes ----------------------------------------------------------

    /// Change the choices and keep them as they were, for Ctrl+Z. `done` says
    /// what it did when no other action is part of it.
    fn change(
        &mut self,
        host: &mut Host,
        done: &str,
        change: impl FnOnce(&mut Host, Device) -> Result<Option<Taken>, Refused>,
    ) -> Reply {
        let (keys, buttons) = (host.keys.clone(), host.buttons.clone());
        self.say(done);
        if let Ok(Some(taken)) = change(host, self.device) {
            let from = self.label(taken.from);
            self.say(if taken.swapped {
                format!("Swapped with {from}")
            } else {
                format!("Taken from {from}")
            });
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
        if self.fixed() {
            return self.say_fixed();
        }
        self.change(host, "", |host, device| {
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
        if self.fixed() {
            return self.say_fixed();
        }
        self.change(host, "Default restored", |host, device| match device {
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
            self.say("Nothing to undo");
            return Reply::None;
        };
        self.focus = focus;
        self.bring();
        self.say("Change undone");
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
        let reply = self.change(host, "", |host, _| {
            let set = set(host, act, slot);
            refused = set.is_err();
            set
        });
        if refused {
            self.say(format!("{name} cannot be chosen"));
            self.refused = true;
        }
        reply
    }

    // -- The pointer ------------------------------------------------------

    /// Where a row of the open list is now.
    fn row_top(&self, row: usize) -> i32 {
        match self.device {
            Device::Keyboard => KEY_LIST.top + row as i32 * KEY_ROW - self.scroll.offset(),
            Device::Controller => SLOT_TOP + row as i32 * SLOT_ROW,
        }
    }

    fn button_rect(&self, row: usize, slot: usize) -> Rect {
        let (left, top) = (PANEL.left + 250 + slot as i32 * 150, self.row_top(row));
        Rect::new(left, top, left + 140, top + SLOT_ROW - 2)
    }

    /// A key's cell, if it shows: the second of the other keys has none until
    /// there is one, or one of the two is chosen.
    fn key_rect(&self, keys: &Keys, row: usize, slot: usize) -> Option<Rect> {
        let top = self.row_top(row);
        let chosen = self.focus / KEY_SLOTS == row && !self.focus.is_multiple_of(KEY_SLOTS);
        let opened = chosen || keys.get(ACTS[row], 2).is_some();
        let (left, right) = match slot {
            0 => MAIN_KEY,
            _ if opened => OTHERS[slot - 1],
            1 => OTHER_KEYS,
            _ => return None,
        };
        Some(Rect::new(left, top, right, top + KEY_ROW - 4))
    }

    /// The slot at a point of the keyboard's list. A cell that is about to
    /// open into two already answers as both.
    fn key_at(&self, x: i32, y: i32) -> Option<usize> {
        if !KEY_LIST.contains(x, y) {
            return None;
        }
        let row = (0..ACTS.len()).find(|&row| {
            let top = self.row_top(row);
            (top..=top + KEY_ROW - 4).contains(&y)
        })?;
        let slot = if (MAIN_KEY.0..=MAIN_KEY.1).contains(&x) {
            0
        } else if (OTHERS[1].0..=OTHERS[1].1).contains(&x) {
            2
        } else if (OTHERS[0].0..OTHERS[1].0).contains(&x) {
            1
        } else {
            return None;
        };
        Some(row * KEY_SLOTS + slot)
    }

    fn beside(&self, x: i32, y: i32) -> Option<Beside> {
        let reach = TRACK.left - 6..=TRACK.right + 6;
        if !self.lists_keys() || self.listening || !reach.contains(&x) {
            return None;
        }
        match y {
            _ if !(KEY_LIST.top..=KEY_LIST.bottom).contains(&y) => None,
            _ if y < TRACK.top => Some(Beside::Up),
            _ if y > TRACK.bottom => Some(Beside::Down),
            _ => Some(Beside::Track),
        }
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
        let slot = match self.device {
            Device::Keyboard => self.key_at(x, y),
            Device::Controller => (0..self.count()).find(|&i| {
                self.button_rect(i / BUTTON_SLOTS, i % BUTTON_SLOTS)
                    .contains(x, y)
            }),
        };
        slot.or_else(|| Some(self.count() + at(&BUTTONS)?))
    }

    pub fn pointer(&mut self, x: i32, y: i32, click: bool, host: &mut Host) -> Reply {
        if self.holding() && !click {
            self.move_list(|list| list.drag(TRACK, y));
            return Reply::None;
        }
        if let Some(beside) = self.beside(x, y).filter(|_| click) {
            match beside {
                Beside::Up => self.wheel(1.0),
                Beside::Down => self.wheel(-1.0),
                Beside::Track if self.scroll.on_bar(TRACK, y) => {
                    self.move_list(|list| list.grab(TRACK, y));
                }
                // The bar is most of its track: what is free is past one end.
                Beside::Track => {
                    let below = y > TRACK.middle().1;
                    self.move_list(|list| list.glide_to_end(below));
                }
            }
            return Reply::None;
        }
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
        // A row on its way past must not pull the list back to it.
        let passing = self.lists_keys()
            && self.scroll.moving()
            && hit < self.count()
            && !self.rows_ahead().contains(&(hit / KEY_SLOTS));
        if passing && !click {
            return Reply::None;
        }
        if hit != self.focus {
            self.focus = hit;
            self.note.clear();
            self.bring();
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
            ("Jump Left", &[Act::JumpLeft]),
            ("Jump Right", &[Act::JumpRight]),
            ("Jump Forward", &[Act::JumpForward]),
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
        let left = PANEL.left + 40;
        let header = PANEL.top + if self.lists_keys() { 33 } else { 38 };
        canvas.text("Action", left, header, ui::MUTED, Align::Left, None);
        let centre = |(left, right): (i32, i32)| (left + right) / 2;
        let headings = match self.device {
            Device::Keyboard => [
                ("Main key", centre(MAIN_KEY)),
                ("Other keys", centre(OTHER_KEYS)),
            ],
            Device::Controller => [
                ("Button 1", self.button_rect(0, 0).middle().0),
                ("Button 2", self.button_rect(0, 1).middle().0),
            ],
        };
        for (words, x) in headings {
            canvas.text(words, x, header, ui::MUTED, Align::Centre, None);
        }
        if self.lists_keys() {
            // Only the rows move, and only within their own room.
            canvas.clip(Some(KEY_LIST));
            self.render_rows(canvas, host, left, MAIN_KEY.0);
            canvas.clip(None);
            self.render_bar(canvas);
        } else {
            self.render_rows(canvas, host, left, self.button_rect(0, 0).left);
        }
        self.render_hint(canvas, host);
        for (i, label) in ["Defaults", "Back"].into_iter().enumerate() {
            canvas.button(BUTTONS[i], label, self.focus == self.count() + i);
        }
    }

    /// Every action from `left`, short of its slots at `right`, and its slots.
    fn render_rows(&self, canvas: &mut Canvas<'_>, host: &Host, left: i32, right: i32) {
        let keys = self.device == Device::Keyboard;
        for (row, &act) in self.acts().iter().enumerate() {
            let y = self.row_top(row) + if keys { 6 } else { 5 };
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
            let room = Some(right - left - 8);
            canvas.text(self.label(act), left, y, colour, Align::Left, room);
            for slot in 0..self.slots() {
                let rect = match self.device {
                    Device::Keyboard => self.key_rect(&host.keys, row, slot),
                    Device::Controller => Some(self.button_rect(row, slot)),
                };
                if let Some(rect) = rect {
                    self.render_slot(canvas, host, rect, (row, slot));
                }
            }
        }
    }

    /// The bar beside the keyboard's list, between two arrows that light while
    /// there is more that way.
    fn render_bar(&self, canvas: &mut Canvas<'_>) {
        let x = (TRACK.left + TRACK.right) / 2;
        let ahead = self.rows_ahead();
        let arrow = |canvas: &mut Canvas<'_>, (tip, base): (i32, i32), more: bool| {
            let colour = if more { ui::ACCENT } else { ui::ROW_EDGE_SOFT };
            canvas.polygon(&[(x - 4, base), (x + 4, base), (x, tip)], colour, None);
        };
        let top = KEY_LIST.top + 1;
        arrow(canvas, (top, top + 5), *ahead.start() > 0);
        let bottom = KEY_LIST.bottom - 4;
        arrow(canvas, (bottom, bottom - 5), *ahead.end() + 1 < ACTS.len());
        self.scroll.render(canvas, TRACK);
    }

    fn render_slot(
        &self,
        canvas: &mut Canvas<'_>,
        host: &Host,
        rect: Rect,
        (row, slot): (usize, usize),
    ) {
        let act = self.acts()[row];
        let keys = self.device == Device::Keyboard;
        let chosen = self.focus == row * self.slots() + slot;
        let listening = chosen && self.listening;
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
        let fill = if listening {
            ui::LISTENING
        } else if chosen {
            ui::SELECTED
        } else {
            ui::ROW
        };
        // A slot without a key is only a dash, until it is chosen.
        if chosen || !keys {
            let edge = if chosen {
                ui::ACCENT
            } else {
                ui::ROW_EDGE_SOFT
            };
            canvas.rectangle(rect, fill, edge);
        } else if name.is_some() {
            canvas.fill(rect, fill);
        }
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
        let Some(name) = name else {
            return canvas.text_middle("-", x, y, ui::EMPTY, room);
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
                None => "F6  Default (empty)".into(),
            };
            canvas.rectangle(ANSWERS[0], ui::ROW, ui::ROW_EDGE);
            let (x, y) = ANSWERS[0].middle();
            canvas.text_middle(&first, x, y, ui::ACCENT, ANSWERS[0].width() - 12);
            canvas.button(ANSWERS[1], "Esc  Cancel", false);
            return;
        }
        let said = if self.refused { ui::ERROR } else { ui::ACCENT };
        let undo = if self.can_undo() && !host.by_pad {
            "Ctrl-Z: undo"
        } else {
            ""
        };
        if keys && !self.note.is_empty() {
            if undo.is_empty() || self.refused {
                return line(canvas, &self.note, HINT, said);
            }
            // Undo is most useful right after a change.
            const GAP: i32 = 24;
            let width = canvas.text_width(&self.note) + GAP;
            let x = MIDDLE - (width + canvas.text_width(undo)) / 2;
            canvas.text(&self.note, x, HINT, said, Align::Left, None);
            canvas.text(undo, x + width, HINT, ui::MUTED, Align::Left, None);
            return;
        }
        if !keys {
            let (words, colour) = if self.note.is_empty() {
                (
                    "The D-pad and the left stick always move and jump",
                    ui::MUTED,
                )
            } else {
                (self.note.as_str(), said)
            };
            line(canvas, words, HINT - 22, colour);
        }
        if self.listening {
            let start = Pad::Button(Button::Start).label(host.pad_style);
            let words = format!("Press a button     {start}: cancel");
            return line(canvas, &words, HINT, ui::ACCENT);
        }
        let does = match self.slot() {
            Some(_) if self.fixed() && keys => FIXED_KEY,
            Some(_) if self.fixed() => FIXED_BUTTON,
            _ if host.by_pad => return Self::render_pad_hint(canvas, host.pad_style),
            Some(_) => "Enter: edit     Del: clear",
            None => "Enter: select",
        };
        let gap = if undo.is_empty() { "" } else { "     " };
        line(canvas, &format!("{does}{gap}{undo}"), HINT, ui::MUTED);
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
        let mut page = Controls {
            device,
            ..Controls::default()
        };
        page.open();
        page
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
        assert_eq!(page.focus, defaults + 1, "Back is under the other keys");
        press(&mut page, &mut host, &[Keycode::Up]);
        assert_eq!(page.focus, defaults - 2);
        press(&mut page, &mut host, &[Keycode::Down, Keycode::Left]);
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
        assert_eq!(page.note, "Default keys restored");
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
        assert_eq!(page.note, "Default restored");
        press(&mut page, &mut host, &[Keycode::Return]);
        page.bind_key(Scancode::Escape, &mut host);
        assert!(!page.listening && host.keys == Keys::default());
        press(&mut page, &mut host, &[Keycode::Return]);
        page.bind_key(Scancode::LAlt, &mut host);
        assert!(page.note.ends_with("cannot be chosen"), "{}", page.note);
        assert!(page.refused);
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
        assert_eq!(page.note, FIXED_BUTTON);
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

    /// Let the list come to rest.
    fn rest(page: &mut Controls) {
        let start = std::time::Instant::now();
        for frame in 0..300 {
            page.animate(start + std::time::Duration::from_millis(frame * 8));
        }
        assert!(!page.moving());
    }

    const LAST: usize = ACTS.len() - KEY_ROWS as usize;

    #[test]
    fn the_keys_scroll_to_the_chosen_row_and_defaults_stays_in_place() {
        let (mut page, mut host) = (list(Device::Keyboard), Host::default());
        press(
            &mut page,
            &mut host,
            &[Keycode::Down; KEY_ROWS as usize - 1],
        );
        assert_eq!((page.scroll.target(), page.moving()), (0, false));
        press(&mut page, &mut host, &[Keycode::Down]);
        assert_eq!(page.scroll.target(), KEY_ROW);
        assert!(page.moving() && page.scroll.offset() == 0, "it glides");
        press(&mut page, &mut host, &[Keycode::Down, Keycode::Down]);
        assert_eq!(page.focus, page.count(), "Defaults");
        assert_eq!(page.scroll.target(), LAST as i32 * KEY_ROW);
        press(&mut page, &mut host, &[Keycode::Down]);
        assert_eq!((page.focus, page.scroll.target()), (0, 0));
        // Undo brings back the row it changed, and the other list's is there
        // at once.
        page.focus = page.count() - KEY_SLOTS + 1;
        press(&mut page, &mut host, &[Keycode::Return]);
        page.bind_key(Scancode::G, &mut host);
        page.focus = 0;
        page.bring();
        page.undo(&mut host);
        assert_eq!(page.scroll.target(), LAST as i32 * KEY_ROW);
        press(&mut page, &mut host, &[Keycode::PageDown]);
        assert!(!page.moving());
        press(&mut page, &mut host, &[Keycode::PageUp]);
        assert_eq!(page.slot().map(|s| s.0), ACTS.last().copied());
        assert_eq!(page.scroll.offset(), LAST as i32 * KEY_ROW);
        assert!(!page.moving());
    }

    #[test]
    fn the_wheel_moves_the_keys_bounces_at_the_end_and_keeps_the_choice_in_sight() {
        let (mut page, mut host) = (list(Device::Keyboard), Host::default());
        page.focus = 1;
        page.wheel(-1.0);
        assert_eq!((page.scroll.target(), page.focus), (KEY_ROW, KEY_SLOTS + 1));
        // The rows passing under a still pointer do not pull it back.
        let first = (MAIN_KEY.0 + 5, KEY_LIST.top + 5);
        page.pointer(first.0, first.1, false, &mut host);
        assert_eq!(page.scroll.target(), KEY_ROW);
        page.wheel(-5.0);
        assert_eq!(page.scroll.target(), LAST as i32 * KEY_ROW);
        rest(&mut page);
        assert_eq!(page.scroll.offset(), LAST as i32 * KEY_ROW);
        let focus = page.focus;
        page.wheel(-1.0);
        page.animate(std::time::Instant::now());
        assert!(page.scroll.offset() > LAST as i32 * KEY_ROW, "it bounces");
        rest(&mut page);
        assert_eq!(page.focus, focus);
        // Nothing moves while a slot waits, nor the controller's list.
        press(&mut page, &mut host, &[Keycode::Return]);
        page.wheel(1.0);
        assert!(page.listening && !page.moving());
        let mut pad = list(Device::Controller);
        pad.wheel(-1.0);
        assert!(!pad.moving() && pad.focus == 0);
    }

    #[test]
    fn the_bar_and_its_arrows_move_the_keys() {
        let (mut page, mut host) = (list(Device::Keyboard), Host::default());
        let x = TRACK.middle().0;
        let end = LAST as i32 * KEY_ROW;
        page.pointer(x, TRACK.bottom + 4, true, &mut host);
        assert_eq!((page.scroll.target(), page.holding()), (KEY_ROW, false));
        page.pointer(x, TRACK.top - 4, true, &mut host);
        assert_eq!(page.scroll.target(), 0);
        rest(&mut page);
        page.pointer(x, TRACK.bottom - 2, true, &mut host);
        assert_eq!((page.scroll.target(), page.holding()), (end, false));
        rest(&mut page);
        // The bar follows the pointer, wherever it goes, and rests on a row.
        page.pointer(x, TRACK.middle().1, true, &mut host);
        assert!(page.holding());
        page.pointer(0, TRACK.middle().1 - 12, false, &mut host);
        assert!((1..end).contains(&page.scroll.offset()));
        page.pointer(0, 0, false, &mut host);
        assert!(page.scroll.offset() < 0 && page.scroll.target() == 0);
        page.release();
        assert!(!page.holding() && page.moving());
        rest(&mut page);
        assert_eq!(page.scroll.offset(), 0);
        assert_eq!(page.pointed(x, TRACK.middle().1), None);
        // A wait, or leaving the list, takes the bar from the pointer.
        for key in [Keycode::Return, Keycode::Escape, Keycode::PageDown] {
            let mut page = list(Device::Keyboard);
            page.pointer(x, TRACK.middle().1, true, &mut host);
            assert!(page.holding());
            press(&mut page, &mut host, &[key]);
            let focus = page.focus;
            page.pointer(x, TRACK.bottom, false, &mut host);
            assert!(!page.holding() && page.focus == focus, "{key:?}");
        }
    }

    #[test]
    fn other_keys_are_one_cell_until_there_are_two_or_one_is_chosen() {
        let (mut page, mut host) = (list(Device::Keyboard), Host::default());
        let down = Act::Down as usize;
        let rects = |page: &Controls, host: &Host, row| {
            [1, 2].map(|slot| {
                let rect = page.key_rect(&host.keys, row, slot);
                rect.map(|r| (r.left, r.right))
            })
        };
        let two = OTHERS.map(Some);
        host.keys.clear(Act::Up, 2);
        let up = Act::Up as usize;
        assert_eq!(rects(&page, &host, up), [Some(OTHER_KEYS), None]);
        assert_eq!(rects(&page, &host, down), two, "Down has both");
        // The pointer opens it, on the half it is over, and the middle of the
        // wide cell stays the first.
        let y = page.row_top(up) + 5;
        for (x, slot) in [(OTHERS[1].1 - 3, 2), (OTHERS[0].1 + 2, 1), (OTHERS[0].0, 1)] {
            page.pointer(x, y, false, &mut host);
            assert_eq!(page.focus, up * KEY_SLOTS + slot);
            assert_eq!(rects(&page, &host, up), two);
        }
        page.pointer(OTHERS[1].0, y, true, &mut host);
        page.bind_key(Scancode::G, &mut host);
        assert_eq!(host.keys.get(Act::Up, 2), Some(Scancode::G));
        // A fixed key points there instead.
        page.focus = (ACTS.len() - 2) * KEY_SLOTS;
        assert!(page.fixed());
        press(&mut page, &mut host, &[Keycode::Return]);
        assert!(!page.listening);
        assert_eq!(page.note, FIXED_KEY);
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
