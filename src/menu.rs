//! The game menu F1 opens over the frozen game, with its pages, as in the
//! PoP2 port: the same rows, keys and neutral grey and gold, drawn at the
//! game's own size in its own lettering.
use crate::{
    bindings::{self, ACTS, Act, Buttons, Keys, PAD_ACTS, Pad, Style},
    gallery::{self, Gallery},
    saves::{self, SaveBrowser},
    ui::{self, Align, Answers, Canvas, Rect, Target},
    viewer::{self, Viewer},
};
use pop1mac::{
    chapters::Chapter,
    session::{Mode, Session},
    timing::Speed,
};
use sdl3::{
    gamepad::Button,
    keyboard::{Keycode, Scancode},
};
use std::path::PathBuf;

/// The port's state that the pages show beside the game's.
#[derive(Default)]
pub struct Host {
    pub fullscreen: bool,
    pub level_colours: bool,
    pub small_potions: bool,
    pub controller: bool,
    pub muted: bool,
    pub menu_sounds: bool,
    /// Master, music and sound volumes in percent.
    pub volumes: [u8; 3],
    pub keys: Keys,
    pub buttons: Buttons,
    /// The controller last connected, for the Controller buttons page.
    pub pad_name: Option<String>,
    /// Whose letters its buttons carry.
    pub pad_style: Style,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slider {
    Master,
    Music,
    Sound,
}

impl Slider {
    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Command {
    /// Close the menu and go on as before it opened.
    Close,
    /// Open the menu at a page, as its Alt shortcut does.
    Show(Page),
    New,
    Restart,
    Quit,
    Pause,
    Time,
    Sounds,
    Music,
    SetSpeed(Speed),
    FullScreen,
    Challenge,
    Mute,
    MenuSounds,
    SetVolume(Slider, u8),
    /// Open the screenshots folder in the system's file manager.
    Screenshots,
    /// Open the F2 page of screenshots.
    Gallery,
    /// Save the game's picture as F8 would.
    Capture,
    /// Choose another folder for screenshots.
    ShotFolder,
    /// F8's size, in multiples of the picture, and whether it keeps menus.
    ShotSettings(usize, bool),
    Controller,
    /// Open the F3 map of the level.
    Map,
    Peaceful,
    God,
    SetLevelColours(bool),
    /// Flasks at the second game's scale (true) or the Mac's.
    SetSmallPotions(bool),
    /// The chosen keys or buttons changed.
    Bindings,
    /// Open the saved games, to save (true) or to load.
    Saves(bool),
    SaveNew(String),
    /// Give a save another name.
    Rename(PathBuf, String),
    Overwrite(PathBuf),
    Load(PathBuf),
    Delete(PathBuf),
    /// Keep the saves in this order, by name.
    Arrange(Vec<String>),
    /// Open the Cutscene Viewer.
    Cutscenes,
    /// Replay a chapter over the frozen game.
    Play(Chapter),
}

use Command::*;

impl Command {
    pub fn enabled(&self, session: &Session) -> bool {
        let trial = session.in_trial();
        let playing = session.mode == Mode::Playing && !trial;
        match self {
            // The trial's own dialog keeps the keyboard until it is answered.
            Show(_) | Saves(_) | Gallery | Cutscenes if session.prompt() => false,
            Show(Page::Confirm) | New | Load(_) | Saves(false) => !trial,
            Restart | Time | SaveNew(_) | Overwrite(_) | Saves(true) => playing,
            Pause => !trial && session.mode != Mode::EnterName,
            Sounds | Music | SetSpeed(_) => !trial,
            _ => true,
        }
    }

    /// Whether the menu closes once it is done: the game goes on.
    pub fn closes(&self) -> bool {
        matches!(
            self,
            Close | New | Restart | Quit | Pause | Time | SaveNew(_) | Overwrite(_) | Load(_)
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Menu,
    Options,
    Sound,
    Controls,
    Keys,
    Buttons,
    About,
    Confirm,
    Hall,
    Saves,
    Shots,
    /// F3's Developer Tools.
    Tools,
    Cutscenes,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Resume,
    New,
    Restart,
    Save,
    Load,
    Options,
    Controls,
    Hall,
    Cutscenes,
    About,
    Quit,
    Volume(Slider),
    SoundPage,
    FullScreen,
    LevelColours,
    PotionSize,
    Screenshots,
    Speed,
    Challenge,
    Mute,
    Music,
    Sounds,
    MenuSounds,
    KeysPage,
    ButtonsPage,
    Controller,
    Map,
    Peaceful,
    God,
    Back,
}

struct Row {
    item: Item,
    label: &'static str,
    shortcut: &'static str,
    enabled: bool,
    checked: Option<bool>,
    /// A volume in percent, shown as a slider.
    volume: Option<u8>,
    /// A choice's current value, shown with the list's arrow.
    value: Option<&'static str>,
}

impl Row {
    fn new(item: Item, label: &'static str, shortcut: &'static str) -> Self {
        Self {
            item,
            label,
            shortcut,
            enabled: true,
            checked: None,
            volume: None,
            value: None,
        }
    }

    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }
}

/// F3's compact panel, as in the PoP2 port's 0.8 release: Open map, the
/// two switches side by side, and Resume.
const TOOLS: Rect = Rect::centred(312, 206);
/// Open map, Peaceful, God mode and Resume, from the panel's corner.
const TOOLS_ROWS: [Rect; 4] = [
    Rect::new(20, 58, 292, 94),
    Rect::new(20, 102, 152, 132),
    Rect::new(164, 102, 292, 132),
    Rect::new(20, 156, 292, 186),
];
const LEVEL_COLOURS: [&str; 2] = ["Macintosh", "DOS 1.3-1.4"];
const POTION_SIZES: [&str; 2] = ["Original", "Proportional"];
const SPEEDS: [&str; 2] = ["Macintosh", "DOS"];

const ROW: i32 = 22;
const HEADING: i32 = 24;
const BACK_GAP: i32 = 10;
const WIDTH: i32 = 432;
/// Sliders and choices stand in one column after the longest label.
const VALUE_LEFT: i32 = 164;
const TRACK: i32 = 136;
const KNOB: i32 = 6;
const STEP: u8 = 5;
/// Hits on an open list of choices count from here.
const CHOICE: usize = 1000;

/// What is left of the bar for starting the level again.
const RESTART_TRACK: ui::Rgb = [72; 3];

const DIALOG: Rect = Rect::centred(400, 166);
const ABOUT: Rect = Rect::centred(400, 184);
const HALL: Rect = Rect::centred(432, 300);
const HALL_TOP: i32 = HALL.top + 82;
const HALL_ROW: i32 = 28;
const BINDINGS: Rect = Rect::centred(560, 376);
const SLOT_TOP: i32 = BINDINGS.top + 58;
const SLOT_ROW: i32 = 20;

fn dialog_buttons(rect: Rect) -> [Rect; 2] {
    let (top, bottom) = (rect.top + 120, rect.top + 150);
    let middle = (rect.left + rect.right) / 2;
    [
        Rect::new(rect.left + 24, top, middle - 6, bottom),
        Rect::new(middle + 6, top, rect.right - 24, bottom),
    ]
}

fn single_button(rect: Rect, top: i32) -> Rect {
    let middle = (rect.left + rect.right) / 2;
    Rect::new(middle - 66, top, middle + 66, top + 30)
}

fn slot_rect(index: usize, slot: usize) -> Rect {
    let left = BINDINGS.left + 250 + slot as i32 * 150;
    let top = SLOT_TOP + index as i32 * SLOT_ROW;
    Rect::new(left, top, left + 140, top + SLOT_ROW - 2)
}

fn binding_buttons() -> [Rect; 2] {
    let (top, bottom) = (BINDINGS.bottom - 44, BINDINGS.bottom - 14);
    let middle = (BINDINGS.left + BINDINGS.right) / 2;
    [
        Rect::new(BINDINGS.left + 40, top, middle - 10, bottom),
        Rect::new(middle + 10, top, BINDINGS.right - 40, bottom),
    ]
}

pub struct GameMenu {
    pub page: Page,
    focus: usize,
    /// Pages opened from the menu go back to it; opened by a shortcut,
    /// they close.
    back_to_menu: bool,
    /// The same for Options, kept while Sound is open.
    options_back_to_menu: bool,
    /// The chosen entry of an open list of choices.
    dropdown: Option<usize>,
    /// The volume the pointer holds.
    drag: Option<Slider>,
    /// A key or button slot waiting for its new key.
    pub listening: bool,
    /// A line for the page, such as a key that cannot be chosen.
    note: String,
    pub saves: Option<SaveBrowser>,
    pub gallery: Option<Gallery>,
    /// The screenshots page was opened from Options.
    shots_from_options: bool,
    pub viewer: Option<Viewer>,
}

/// What the pages show beside their own state.
pub struct View<'a> {
    pub session: &'a Session,
    pub host: &'a Host,
}

impl GameMenu {
    /// The menu, or one of its pages opened straight from a shortcut.
    pub fn new(page: Page) -> Self {
        Self {
            page,
            // New game sits on the right, but Cancel is chosen first, as in
            // the PoP2 port, so a stray Enter never ends a game.
            focus: 0,
            back_to_menu: false,
            options_back_to_menu: false,
            dropdown: None,
            drag: None,
            listening: false,
            note: String::new(),
            saves: None,
            gallery: None,
            shots_from_options: false,
            viewer: None,
        }
    }

    /// Open a page, from the menu or straight from a shortcut.
    pub fn show(&mut self, page: Page) {
        self.back_to_menu = self.page == Page::Menu;
        if page == Page::Options {
            self.options_back_to_menu = self.back_to_menu;
        }
        self.page = page;
        self.focus = 0;
        self.dropdown = None;
        self.drag = None;
        self.listening = false;
        self.note.clear();
    }

    pub fn show_saves(&mut self, browser: SaveBrowser) {
        self.show(Page::Saves);
        self.saves = Some(browser);
    }

    /// Open the screenshots, from Options or straight from F2.
    pub fn show_gallery(&mut self, gallery: Gallery) {
        self.shots_from_options = self.page == Page::Options;
        let options_back = self.options_back_to_menu;
        self.show(Page::Shots);
        self.options_back_to_menu = options_back;
        self.gallery = Some(gallery);
    }

    pub fn show_viewer(&mut self, viewer: Viewer) {
        self.show(Page::Cutscenes);
        self.viewer = Some(viewer);
    }

    /// Move on what glides or opens on the page. True when it needs drawing.
    pub fn animate(&mut self, now: std::time::Instant) -> bool {
        match self.page {
            Page::Saves => self.saves.as_mut().is_some_and(|s| s.animate(now)),
            Page::Shots => self.gallery.as_mut().is_some_and(|g| g.animate(now)),
            Page::Cutscenes => self.viewer.as_mut().is_some_and(|v| v.animate(now)),
            _ => false,
        }
    }

    /// Whether the page moves, or follows the pointer that holds it, and
    /// should be drawn as often as the screen shows it.
    pub fn moving(&self) -> bool {
        match self.page {
            Page::Saves => self.saves.as_ref().is_some_and(SaveBrowser::moving),
            Page::Shots => self.gallery.as_ref().is_some_and(Gallery::moving),
            Page::Cutscenes => self.viewer.as_ref().is_some_and(Viewer::moving),
            _ => self.drag.is_some(),
        }
    }

    /// Whether a chapter just started to open in the Cutscene Viewer.
    pub fn opens_chapter(&mut self) -> bool {
        self.page == Page::Cutscenes && self.viewer.as_mut().is_some_and(Viewer::opens)
    }

    /// How a window `units` wide (by 400) lays this page out, as the PoP2
    /// port does: (spread, shift) for a wide saves, screenshots or
    /// cutscenes page, None for the classic page.
    pub fn wide(&self, units: i32) -> Option<(i32, i32)> {
        let (spread, shift) = match self.page {
            Page::Saves if self.saves.is_some() => ui::wide_layout(units, saves::WIDE_LIMIT),
            Page::Shots if self.gallery.is_some() => ui::wide_layout(units, ui::WIDE_SPREAD),
            Page::Cutscenes if self.viewer.is_some() => viewer::wide_layout(units),
            _ => (0, 0),
        };
        (spread > 0).then_some((spread, shift))
    }

    /// Lay the page out for a window `units` wide, as `wide` says, before
    /// it is drawn or answers keys.
    pub fn lay_out(&mut self, units: i32) -> Option<(i32, i32)> {
        let wide = self.wide(units);
        if self.page == Page::Shots
            && let Some(shots) = &mut self.gallery
        {
            shots.set_spread(wide.map_or(0, |(spread, _)| spread));
        }
        wide
    }

    /// Whether the screenshots page is showing.
    pub fn showing_gallery(&self) -> bool {
        self.page == Page::Shots
    }

    /// Back from a page: to the one it came from, or closed.
    fn back(&mut self) -> Option<Command> {
        self.dropdown = None;
        self.drag = None;
        self.listening = false;
        self.note.clear();
        match self.page {
            Page::Sound => {
                self.page = Page::Options;
                self.focus = 1;
                self.back_to_menu = self.options_back_to_menu;
                None
            }
            Page::Keys | Page::Buttons => {
                let focus = if self.page == Page::Keys { 0 } else { 1 };
                self.page = Page::Controls;
                self.focus = focus;
                None
            }
            Page::Menu => Some(Close),
            Page::Shots if self.shots_from_options => {
                self.gallery = None;
                self.page = Page::Options;
                self.focus = 4;
                self.back_to_menu = self.options_back_to_menu;
                None
            }
            _ if !self.back_to_menu => Some(Close),
            _ => {
                self.return_to_menu();
                None
            }
        }
    }

    /// The game menu's own key (F1, or a controller's Start), as in the
    /// PoP2 port: a page the menu leads to, F2's screenshots and F3's tools
    /// give way to the menu; the menu itself and About close; a question
    /// waits for its answer.
    pub fn menu_key(&mut self) -> Option<Command> {
        match self.page {
            Page::Confirm => None,
            Page::Menu | Page::About => Some(Close),
            _ => {
                self.return_to_menu();
                None
            }
        }
    }

    /// The menu, its row for the page left chosen.
    fn return_to_menu(&mut self) {
        let saving = self.saves.take().is_some_and(|b| b.saving());
        let from_options = self.page == Page::Shots && self.shots_from_options;
        self.gallery = None;
        self.viewer = None;
        self.dropdown = None;
        self.drag = None;
        self.listening = false;
        self.note.clear();
        self.focus = match self.page {
            Page::Saves if saving => 3,
            Page::Saves => 4,
            Page::Options | Page::Sound => 5,
            Page::Shots if from_options => 5,
            Page::Controls | Page::Keys | Page::Buttons => 6,
            Page::Hall => 7,
            Page::Cutscenes => 8,
            Page::About => 9,
            Page::Confirm => 1,
            _ => 0,
        };
        self.page = Page::Menu;
        self.back_to_menu = false;
    }

    fn rows(&self, view: &View<'_>) -> Vec<Row> {
        let (session, host) = (view.session, view.host);
        let volume = |slider: Slider, label| Row {
            volume: Some(host.volumes[slider.index()]),
            ..Row::new(Item::Volume(slider), label, "")
        };
        let back = |label| Row::new(Item::Back, label, "");
        match self.page {
            Page::Menu => vec![
                Row::new(Item::Resume, "Resume", "F1"),
                Row::new(Item::New, "New game", "Alt-N").enabled(New.enabled(session)),
                Row::new(Item::Restart, "Restart level", "Alt-R").enabled(Restart.enabled(session)),
                Row::new(Item::Save, "Save game", "Alt-S").enabled(Saves(true).enabled(session)),
                Row::new(Item::Load, "Load game", "Alt-O").enabled(Saves(false).enabled(session)),
                Row::new(Item::Options, "Options", "Alt-P"),
                Row::new(Item::Controls, "Controls", "Alt-K"),
                Row::new(Item::Hall, "Hall of Fame", "Alt-H"),
                Row::new(Item::Cutscenes, "Cutscene Viewer", "Alt-C")
                    .enabled(Cutscenes.enabled(session)),
                Row::new(Item::About, "About", "Alt-V"),
                Row::new(Item::Quit, "Quit to Desktop", "Alt-Q"),
            ],
            Page::Options => vec![
                volume(Slider::Master, "Volume"),
                Row::new(Item::SoundPage, "Sound settings", ""),
                Row::new(Item::FullScreen, "Fullscreen", "Alt-Enter").checked(host.fullscreen),
                Row {
                    value: Some(LEVEL_COLOURS[usize::from(host.level_colours)]),
                    ..Row::new(Item::LevelColours, "Level colours", "")
                },
                Row {
                    value: Some(POTION_SIZES[usize::from(host.small_potions)]),
                    ..Row::new(Item::PotionSize, "Potion size", "")
                },
                Row::new(Item::Screenshots, "Screenshots", "F2"),
                Row {
                    value: Some(SPEEDS[usize::from(session.speed() == Speed::Dos)]),
                    ..Row::new(Item::Speed, "Game speed", "")
                }
                .enabled(SetSpeed(Speed::Dos).enabled(session)),
                Row::new(Item::Challenge, "Copy protection", "").checked(session.challenge),
                back(if self.back_to_menu { "Back" } else { "Close" }),
            ],
            Page::Sound => vec![
                volume(Slider::Master, "Master"),
                volume(Slider::Music, "Music"),
                volume(Slider::Sound, "Game sounds"),
                Row::new(Item::Mute, "Mute all", "Alt-T").checked(host.muted),
                Row::new(Item::Music, "Music", "Alt-M")
                    .checked(session.music)
                    .enabled(Music.enabled(session)),
                Row::new(Item::Sounds, "Sound effects", "")
                    .checked(session.sounds)
                    .enabled(Sounds.enabled(session)),
                Row::new(Item::MenuSounds, "Menu sounds", "").checked(host.menu_sounds),
                back("Back"),
            ],
            Page::Controls => vec![
                Row::new(Item::KeysPage, "Keyboard keys", ""),
                Row::new(Item::ButtonsPage, "Controller buttons", ""),
                Row::new(Item::Controller, "Use controller", "").checked(host.controller),
                back(if self.back_to_menu { "Back" } else { "Close" }),
            ],
            Page::Tools => {
                let cheats = view.session.game.cheats();
                vec![
                    Row::new(Item::Map, "Open map", ""),
                    Row::new(Item::Peaceful, "Peaceful", "").checked(cheats.peaceful),
                    Row::new(Item::God, "God mode", "").checked(cheats.god),
                    back("Resume"),
                ]
            }
            _ => Vec::new(),
        }
    }

    fn headings(&self) -> &'static [(usize, &'static str)] {
        match self.page {
            Page::Options => &[(0, "Sound"), (2, "Display"), (6, "Game")],
            Page::Sound => &[(0, "Volume"), (4, "Playback")],
            _ => &[],
        }
    }

    fn title(&self) -> &'static str {
        match self.page {
            Page::Menu => "Game Menu",
            Page::Options => "Options",
            Page::Sound => "Sound",
            Page::Controls => "Controls",
            Page::Keys => "Keyboard keys",
            Page::Buttons => "Controller buttons",
            Page::Hall => "Hall of Fame",
            Page::Tools => "Developer Tools",
            _ => "",
        }
    }

    fn list_page(&self) -> bool {
        matches!(
            self.page,
            Page::Menu | Page::Options | Page::Sound | Page::Controls | Page::Tools
        )
    }

    fn panel(&self, rows: usize) -> Rect {
        let rows = rows as i32;
        match self.page {
            Page::Menu => Rect::centred(WIDTH, 36 + rows * ROW + 14),
            Page::Tools => TOOLS,
            _ => Rect::centred(
                WIDTH,
                36 + self.headings().len() as i32 * HEADING + rows * ROW + BACK_GAP + 14,
            ),
        }
    }

    fn row_rect(&self, index: usize, rows: usize) -> Rect {
        let panel = self.panel(rows);
        let (left, right) = (panel.left + 16, panel.right - 16);
        if self.page == Page::Tools {
            let r = TOOLS_ROWS[index.min(TOOLS_ROWS.len() - 1)];
            return Rect::new(
                panel.left + r.left,
                panel.top + r.top,
                panel.left + r.right,
                panel.top + r.bottom,
            );
        }
        let mut top = panel.top + 36 + index as i32 * ROW;
        if self.page != Page::Menu {
            top += HEADING
                * self
                    .headings()
                    .iter()
                    .filter(|(first, _)| *first <= index)
                    .count() as i32;
            if index + 1 == rows {
                let middle = (left + right) / 2;
                top += BACK_GAP;
                return Rect::new(middle - 66, top, middle + 66, top + ROW + 2);
            }
        }
        Rect::new(left, top, right, top + ROW - 2)
    }

    fn value_left(&self, rows: usize) -> i32 {
        self.panel(rows).left + VALUE_LEFT
    }

    fn volume_x(&self, rows: usize, level: u8) -> i32 {
        self.value_left(rows) + KNOB + i32::from(level) * TRACK / 100
    }

    fn volume_at(&self, rows: usize, x: i32, anywhere: bool) -> Option<u8> {
        let (low, high) = (self.volume_x(rows, 0), self.volume_x(rows, 100));
        let reach = KNOB + 3;
        if !anywhere && !(low - reach..=high + reach).contains(&x) {
            return None;
        }
        let level = ((x - low) as f32 * 100.0 / TRACK as f32).round() as i32;
        Some(level.clamp(0, 100) as u8)
    }

    fn choices(item: Item) -> &'static [&'static str] {
        match item {
            Item::LevelColours => &LEVEL_COLOURS,
            Item::PotionSize => &POTION_SIZES,
            Item::Speed => &SPEEDS,
            _ => &[],
        }
    }

    fn dropdown_rect(&self, rows: usize, index: usize) -> Rect {
        let row = self.row_rect(self.focus, rows);
        let top = row.bottom + 1 + index as i32 * ROW;
        Rect::new(row.left, top, row.right, top + ROW - 1)
    }

    fn choose(&mut self, item: Item, index: usize) -> Option<Command> {
        self.dropdown = None;
        match item {
            Item::LevelColours => Some(SetLevelColours(index == 1)),
            Item::PotionSize => Some(SetSmallPotions(index == 1)),
            Item::Speed => Some(SetSpeed(if index == 1 {
                Speed::Dos
            } else {
                Speed::Macintosh
            })),
            _ => None,
        }
    }

    /// What a row does when chosen.
    fn activate(&mut self, view: &View<'_>) -> Option<Command> {
        // These pages have buttons in place of rows.
        if matches!(self.page, Page::Confirm | Page::About | Page::Hall) {
            return self.press();
        }
        let rows = self.rows(view);
        let row = rows.get(self.focus)?;
        if !row.enabled {
            return None;
        }
        let item = row.item;
        let choices = Self::choices(item);
        if !choices.is_empty() {
            let current = choices.iter().position(|c| Some(*c) == row.value);
            self.dropdown = Some(current.unwrap_or(0));
            return None;
        }
        match item {
            Item::Resume => Some(Close),
            Item::New => {
                if view.session.active() {
                    self.show(Page::Confirm);
                    None
                } else {
                    Some(New)
                }
            }
            Item::Restart => Some(Restart),
            Item::Save => Some(Saves(true)),
            Item::Load => Some(Saves(false)),
            Item::Options => {
                self.show(Page::Options);
                None
            }
            Item::Controls => {
                self.show(Page::Controls);
                None
            }
            Item::Hall => {
                self.show(Page::Hall);
                None
            }
            Item::Cutscenes => Some(Cutscenes),
            Item::About => {
                self.show(Page::About);
                None
            }
            Item::Quit => Some(Quit),
            Item::Volume(_) => None,
            Item::SoundPage => {
                self.page = Page::Sound;
                self.focus = 0;
                None
            }
            Item::FullScreen => Some(FullScreen),
            Item::Screenshots => Some(Gallery),
            Item::Challenge => Some(Challenge),
            Item::Mute => Some(Mute),
            Item::Music => Some(Music),
            Item::Sounds => Some(Sounds),
            Item::MenuSounds => Some(MenuSounds),
            Item::KeysPage | Item::ButtonsPage => {
                self.page = if item == Item::KeysPage {
                    Page::Keys
                } else {
                    Page::Buttons
                };
                self.focus = 0;
                self.note.clear();
                None
            }
            Item::Controller => Some(Controller),
            Item::Map => Some(Map),
            Item::Peaceful => Some(Peaceful),
            Item::God => Some(God),
            Item::Back => self.back(),
            Item::LevelColours | Item::PotionSize | Item::Speed => None,
        }
    }

    fn set_volume(view: &View<'_>, slider: Slider, level: i32) -> Option<Command> {
        let level = level.clamp(0, 100) as u8;
        (level != view.host.volumes[slider.index()]).then_some(SetVolume(slider, level))
    }

    /// The level Left (`step` -1) or Right (1) moves to: the next multiple
    /// of five that way, or with Shift the next percent.
    fn volume_step(level: u8, step: i32, fine: bool) -> i32 {
        let level = i32::from(level);
        let unit = i32::from(STEP);
        if fine {
            level + step
        } else if step > 0 {
            (level / unit + 1) * unit
        } else {
            ((level + unit - 1) / unit - 1) * unit
        }
    }

    /// The slots of the page being remapped: an action and its two slots.
    fn acts(&self) -> &'static [Act] {
        if self.page == Page::Buttons {
            &PAD_ACTS
        } else {
            &ACTS
        }
    }

    /// A key pressed while the menu is open.
    pub fn key(
        &mut self,
        key: Keycode,
        shift: bool,
        session: &Session,
        host: &mut Host,
    ) -> Option<Command> {
        if self.page == Page::Saves {
            let browser = self.saves.as_mut()?;
            return match browser.key(key, shift) {
                saves::Reply::Back => self.back(),
                saves::Reply::Command(command) => Some(command),
                saves::Reply::None => None,
            };
        }
        if self.page == Page::Cutscenes {
            let page = self.viewer.as_mut()?;
            return match page.key(key) {
                viewer::Reply::Back => self.back(),
                viewer::Reply::Command(command) => Some(command),
                viewer::Reply::None => None,
            };
        }
        if self.page == Page::Shots {
            let shots = self.gallery.as_mut()?;
            return match shots.key(key, shift) {
                gallery::Reply::Back => self.back(),
                gallery::Reply::Command(command) => Some(command),
                gallery::Reply::None => None,
            };
        }
        if matches!(self.page, Page::Keys | Page::Buttons) {
            return self.binding_key(key, host);
        }
        let view = &View {
            session,
            host: &*host,
        };
        let rows = self.rows(view);
        if let Some(chosen) = self.dropdown {
            let item = rows.get(self.focus)?.item;
            let count = Self::choices(item).len();
            match key {
                Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                    return self.choose(item, chosen);
                }
                Keycode::Up | Keycode::Left => {
                    self.dropdown = Some((chosen + count - 1) % count);
                }
                Keycode::Down | Keycode::Right => self.dropdown = Some((chosen + 1) % count),
                Keycode::Escape | Keycode::Tab => self.dropdown = None,
                _ => (),
            }
            return None;
        }
        match key {
            Keycode::Escape => return self.back(),
            Keycode::Return | Keycode::KpEnter | Keycode::Space => return self.activate(view),
            _ => (),
        }
        match self.page {
            Page::Confirm => match key {
                Keycode::Left => self.focus = 0,
                Keycode::Right => self.focus = 1,
                Keycode::Up | Keycode::Down | Keycode::Tab => self.focus = 1 - self.focus,
                _ => (),
            },
            _ if self.list_page() => {
                let count = rows.len();
                match key {
                    Keycode::Up => self.focus = (self.focus + count - 1) % count,
                    Keycode::Down => self.focus = (self.focus + 1) % count,
                    Keycode::Tab => {
                        self.focus = if shift {
                            (self.focus + count - 1) % count
                        } else {
                            (self.focus + 1) % count
                        }
                    }
                    Keycode::Home | Keycode::End => {
                        if let Some(Item::Volume(slider)) = rows.get(self.focus).map(|r| r.item) {
                            return Self::set_volume(
                                view,
                                slider,
                                if key == Keycode::Home { 0 } else { 100 },
                            );
                        }
                    }
                    // F3's two switches stand side by side.
                    Keycode::Left | Keycode::Right
                        if self.page == Page::Tools && matches!(self.focus, 1 | 2) =>
                    {
                        self.focus = if key == Keycode::Left { 1 } else { 2 };
                    }
                    Keycode::Left | Keycode::Right => {
                        let row = rows.get(self.focus)?;
                        if let (Item::Volume(slider), Some(level)) = (row.item, row.volume) {
                            let step = if key == Keycode::Left { -1 } else { 1 };
                            return Self::set_volume(
                                view,
                                slider,
                                Self::volume_step(level, step, shift),
                            );
                        }
                    }
                    _ => (),
                }
            }
            _ => (),
        }
        None
    }

    /// The remap pages: the slots in rows of two, then Defaults and Back.
    fn binding_key(&mut self, key: Keycode, host: &mut Host) -> Option<Command> {
        let slots = self.acts().len() * 2;
        if self.listening {
            if key == Keycode::Escape {
                self.listening = false;
                self.note.clear();
            }
            return None;
        }
        match key {
            Keycode::Escape => return self.back(),
            Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                return self.choose_binding(host);
            }
            Keycode::Delete | Keycode::Backspace if self.focus < slots => {
                let act = self.acts()[self.focus / 2];
                if self.page == Page::Keys {
                    host.keys.clear(act, self.focus % 2);
                } else {
                    host.buttons.clear(act, self.focus % 2);
                }
                return Some(Bindings);
            }
            Keycode::Left | Keycode::Right => {
                let right = key == Keycode::Right;
                self.focus = if self.focus < slots {
                    self.focus / 2 * 2 + usize::from(right)
                } else {
                    slots + usize::from(right)
                };
            }
            Keycode::Up => {
                self.focus = match self.focus {
                    f if f < 2 => slots + f,
                    f if f >= slots => slots - 2 + (f - slots),
                    f => f - 2,
                };
            }
            Keycode::Down | Keycode::Tab => {
                self.focus = match self.focus {
                    f if f >= slots => f - slots,
                    f if f + 2 >= slots => slots + f % 2,
                    f => f + 2,
                };
            }
            _ => (),
        }
        None
    }

    fn choose_binding(&mut self, host: &mut Host) -> Option<Command> {
        let slots = self.acts().len() * 2;
        if self.focus == slots {
            self.note.clear();
            if self.page == Page::Keys {
                host.keys = Keys::default();
            } else {
                host.buttons = Buttons::default();
            }
            return Some(Bindings);
        }
        if self.focus > slots {
            return self.back();
        }
        let act = self.acts()[self.focus / 2];
        let locked = if self.page == Page::Keys {
            Keys::locked(act, self.focus % 2)
        } else {
            Buttons::locked(act, self.focus % 2)
        };
        if locked {
            self.note = "This one always stays".into();
        } else {
            self.listening = true;
            self.note.clear();
        }
        None
    }

    /// The key pressed while a keyboard slot listens.
    pub fn bind_key(&mut self, code: Scancode, host: &mut Host) -> bool {
        if !self.listening || self.page != Page::Keys {
            return false;
        }
        if code == Scancode::Escape {
            self.listening = false;
            return false;
        }
        let act = self.acts()[self.focus / 2];
        self.listening = false;
        if host.keys.set(act, self.focus % 2, code) {
            self.note.clear();
            true
        } else {
            self.note = format!("{} cannot be chosen", bindings::key_name(code));
            false
        }
    }

    /// The button pressed while a controller slot listens.
    pub fn bind_pad(&mut self, pad: Pad, host: &mut Host) -> bool {
        if !self.listening || self.page != Page::Buttons {
            return false;
        }
        let act = self.acts()[self.focus / 2];
        self.listening = false;
        if host.buttons.set(act, self.focus % 2, pad) {
            self.note.clear();
            true
        } else {
            self.note = format!("{} cannot be chosen", pad.label(host.pad_style));
            false
        }
    }

    /// A new save's name is being typed.
    pub fn naming(&self) -> bool {
        self.page == Page::Saves && self.saves.as_ref().is_some_and(SaveBrowser::typing)
    }

    /// Characters typed into a new save's name.
    pub fn pad_name(&mut self, button: Button) -> Option<Command> {
        let browser = self.saves.as_mut().filter(|_| self.page == Page::Saves)?;
        match browser.pad(button) {
            saves::Reply::Command(command) => Some(command),
            _ => None,
        }
    }

    pub fn text(&mut self, typed: &str) {
        if let Some(browser) = self.saves.as_mut().filter(|_| self.page == Page::Saves) {
            browser.text(typed);
        }
    }

    /// The wheel turned this many notches up; a trackpad's are parts of one.
    pub fn wheel(&mut self, notches: f32) {
        if let Some(browser) = self.saves.as_mut().filter(|_| self.page == Page::Saves) {
            browser.wheel(notches);
        }
        if let Some(shots) = self.gallery.as_mut().filter(|_| self.page == Page::Shots) {
            shots.wheel(notches);
        }
    }

    pub fn listening_keys(&self) -> bool {
        self.listening && self.page == Page::Keys
    }

    pub fn listening_buttons(&self) -> bool {
        self.listening && self.page == Page::Buttons
    }

    /// Where the pointer is: the row, slot or button under it.
    fn hit(&self, view: &View<'_>, x: i32, y: i32) -> Option<usize> {
        match self.page {
            Page::Confirm => dialog_buttons(DIALOG).iter().position(|r| r.contains(x, y)),
            Page::About => single_button(ABOUT, ABOUT.top + 120)
                .contains(x, y)
                .then_some(0),
            Page::Hall => single_button(HALL, HALL.bottom - 44)
                .contains(x, y)
                .then_some(0),
            Page::Keys | Page::Buttons => {
                let count = self.acts().len();
                (0..count * 2)
                    .find(|&i| slot_rect(i / 2, i % 2).contains(x, y))
                    .or_else(|| {
                        binding_buttons()
                            .iter()
                            .position(|r| r.contains(x, y))
                            .map(|i| count * 2 + i)
                    })
            }
            _ => {
                let rows = self.rows(view).len();
                if self.dropdown.is_some() {
                    let item = self.rows(view)[self.focus].item;
                    return (0..Self::choices(item).len())
                        .find(|&i| self.dropdown_rect(rows, i).contains(x, y))
                        .map(|i| CHOICE + i);
                }
                (0..rows).find(|&i| self.row_rect(i, rows).contains(x, y))
            }
        }
    }

    /// The pointer moved, or pressed the left button.
    pub fn pointer(
        &mut self,
        session: &Session,
        host: &mut Host,
        x: i32,
        y: i32,
        click: bool,
    ) -> Option<Command> {
        if self.page == Page::Saves {
            let browser = self.saves.as_mut()?;
            return match browser.pointer(x, y, click) {
                saves::Reply::Back => self.back(),
                saves::Reply::Command(command) => Some(command),
                saves::Reply::None => None,
            };
        }
        if self.page == Page::Cutscenes {
            let page = self.viewer.as_mut()?;
            return match page.pointer(x, y, click) {
                viewer::Reply::Back => self.back(),
                viewer::Reply::Command(command) => Some(command),
                viewer::Reply::None => None,
            };
        }
        if self.page == Page::Shots {
            let shots = self.gallery.as_mut()?;
            return match shots.pointer(x, y, click) {
                gallery::Reply::Back => self.back(),
                gallery::Reply::Command(command) => Some(command),
                gallery::Reply::None => None,
            };
        }
        if self.listening {
            return None;
        }
        if click && matches!(self.page, Page::Keys | Page::Buttons) {
            let hit = {
                let view = &View {
                    session,
                    host: &*host,
                };
                self.hit(view, x, y)
            };
            if let Some(index) = hit {
                self.focus = index;
                return self.choose_binding(host);
            }
            return None;
        }
        let view = &View {
            session,
            host: &*host,
        };
        if let Some(slider) = self.drag {
            let rows = self.rows(view).len();
            let level = self.volume_at(rows, x, true)?;
            return Self::set_volume(view, slider, i32::from(level));
        }
        let hit = self.hit(view, x, y);
        if self.dropdown.is_some() {
            let item = self.rows(view)[self.focus].item;
            let index = hit.filter(|&i| i >= CHOICE).map(|i| i - CHOICE);
            if let Some(index) = index {
                if click {
                    return self.choose(item, index);
                }
                self.dropdown = Some(index);
            } else if click {
                self.dropdown = None;
            }
            return None;
        }
        let index = hit?;
        if self.page == Page::About || self.page == Page::Hall {
            return click.then(|| self.back()).flatten();
        }
        self.focus = index;
        if !click {
            return None;
        }
        if self.page == Page::Confirm {
            return self.press();
        }
        let rows = self.rows(view);
        if let Some(Item::Volume(slider)) = rows.get(index).map(|r| r.item) {
            let level = self.volume_at(rows.len(), x, false)?;
            self.drag = Some(slider);
            return Self::set_volume(view, slider, i32::from(level));
        }
        self.activate(view)
    }

    /// What the index of a row, slot, button or choice stands for.
    fn target(&self, view: &View<'_>, index: usize) -> Option<Target> {
        if self.listening {
            return None;
        }
        let mut target = Target::new(0, index);
        if self.list_page() && index < CHOICE {
            let row = self.rows(view).into_iter().nth(index)?;
            if !row.enabled {
                return None;
            }
            if row.volume.is_some() {
                target.answers = Answers::Drag;
            }
        }
        Some(target)
    }

    /// Two layers a page: what it shows, and a question or a list over it.
    fn on_page(&self, target: Option<Target>) -> Option<Target> {
        let target = target?;
        let layer = 2 * self.page as usize + target.layer;
        Some(Target { layer, ..target })
    }

    /// What the pointer would press at a point, if anything.
    pub fn pointed(&self, session: &Session, host: &Host, x: i32, y: i32) -> Option<Target> {
        let view = &View { session, host };
        self.on_page(match self.page {
            Page::Saves => self.saves.as_ref()?.pointed(x, y),
            Page::Shots => self.gallery.as_ref()?.pointed(x, y),
            Page::Cutscenes => self.viewer.as_ref()?.pointed(x, y),
            _ => self.target(view, self.hit(view, x, y)?),
        })
    }

    /// What Enter would press now, if anything.
    pub fn focused(&self, session: &Session, host: &Host) -> Option<Target> {
        let view = &View { session, host };
        self.on_page(match self.page {
            Page::Saves => self.saves.as_ref()?.focused(),
            Page::Shots => self.gallery.as_ref()?.focused(),
            Page::Cutscenes => self.viewer.as_ref()?.focused(),
            _ => self.target(view, self.dropdown.map_or(self.focus, |i| CHOICE + i)),
        })
    }

    /// The volume the pointer holds.
    pub fn held(&self) -> Option<Slider> {
        self.drag
    }

    /// The pointer holds a save or a list's bar.
    pub fn holding(&self) -> bool {
        match self.page {
            Page::Saves => self.saves.as_ref().is_some_and(SaveBrowser::holding),
            Page::Shots => self.gallery.as_ref().is_some_and(Gallery::holding),
            _ => false,
        }
    }

    /// Let go of whatever the pointer holds, and do nothing with it.
    pub fn release(&mut self) {
        self.drag = None;
        if let Some(browser) = &mut self.saves {
            browser.cancel();
        }
        if let Some(shots) = &mut self.gallery {
            shots.release();
        }
    }

    /// The left button came up at x, y, at the end of a double click or not.
    pub fn let_go(&mut self, x: i32, y: i32, double: bool) -> Option<Command> {
        let browser = self.saves.as_mut().filter(|_| self.page == Page::Saves);
        if let Some(browser) = browser {
            return match browser.release(x, y, double) {
                saves::Reply::Command(command) => Some(command),
                saves::Reply::Back | saves::Reply::None => None,
            };
        }
        self.release();
        None
    }

    /// Whether the page does something with Ctrl and this key.
    pub fn takes_ctrl(&self, key: Keycode) -> bool {
        self.page == Page::Saves && matches!(key, Keycode::Up | Keycode::Down)
    }

    /// Ctrl with a key `takes_ctrl` named.
    pub fn ctrl(&mut self, key: Keycode) -> Option<Command> {
        let browser = self.saves.as_mut().filter(|_| self.page == Page::Saves)?;
        match browser.nudge(key == Keycode::Down) {
            saves::Reply::Command(command) => Some(command),
            saves::Reply::Back | saves::Reply::None => None,
        }
    }

    /// Press the chosen button of a page without rows.
    fn press(&mut self) -> Option<Command> {
        if self.page == Page::Confirm && self.focus == 1 {
            Some(New)
        } else {
            self.back()
        }
    }

    pub fn render(&self, canvas: &mut Canvas<'_>, view: &View<'_>) {
        canvas.dim(ui::DIM);
        match self.page {
            Page::Saves => {
                if let Some(browser) = &self.saves {
                    browser.render(canvas);
                }
            }
            Page::Shots => {
                if let Some(shots) = &self.gallery {
                    shots.render(canvas);
                }
            }
            Page::Cutscenes => {
                if let Some(page) = &self.viewer {
                    page.render(canvas);
                }
            }
            Page::Confirm => self.render_confirm(canvas, view),
            Page::About => self.render_about(canvas),
            Page::Hall => self.render_hall(canvas, view),
            Page::Keys | Page::Buttons => self.render_bindings(canvas, view),
            _ => self.render_list(canvas, view),
        }
    }

    fn render_list(&self, canvas: &mut Canvas<'_>, view: &View<'_>) {
        let rows = self.rows(view);
        let count = rows.len();
        let panel = self.panel(count);
        canvas.panel(panel);
        let middle = (panel.left + panel.right) / 2;
        canvas.heading(
            self.title(),
            middle,
            panel.top + 14,
            ui::ACCENT,
            Align::Centre,
        );
        let last = if self.page == Page::Menu {
            count
        } else {
            count - 1
        };
        for (i, row) in rows.iter().enumerate().take(last) {
            self.render_row(canvas, i, row, count, view);
        }
        let selected = rows.get(self.focus);
        for &(first, heading) in self.headings() {
            let y = self.row_rect(first, count).top - 18;
            canvas.heading(heading, panel.left + 18, y, ui::ACCENT, Align::Left);
            let right = panel.right - 26;
            if first == 0 && selected.is_some_and(|r| r.volume.is_some()) {
                let hint = if view.host.muted {
                    "Muted   Alt-T for sound"
                } else {
                    "Left/Right 5%   Shift 1%"
                };
                canvas.text(hint, right, y, ui::MUTED, Align::Right, None);
            }
        }
        if self.page != Page::Menu {
            let back = self.row_rect(count - 1, count);
            canvas.button(back, rows[count - 1].label, self.focus == count - 1);
        }
        if let Some(chosen) = self.dropdown
            && let Some(row) = selected
        {
            for (i, label) in Self::choices(row.item).iter().enumerate() {
                let rect = self.dropdown_rect(count, i);
                let active = i == chosen;
                canvas.rectangle(
                    rect,
                    if active { ui::SELECTED } else { ui::ROW },
                    if active {
                        ui::ACCENT
                    } else {
                        ui::ROW_EDGE_SOFT
                    },
                );
                let colour = if Some(*label) == row.value {
                    ui::ACCENT
                } else {
                    ui::TEXT
                };
                canvas.text(
                    label,
                    rect.left + 10,
                    rect.top + 5,
                    colour,
                    Align::Left,
                    None,
                );
            }
        }
        if self.page == Page::Menu
            && let Some(row) = selected.filter(|r| !r.enabled)
        {
            let text = if row.item == Item::Save {
                "Save unavailable right now"
            } else {
                "Not available right now"
            };
            canvas.text(
                text,
                middle,
                panel.bottom + 5,
                ui::MUTED,
                Align::Centre,
                None,
            );
        }
    }

    fn render_row(
        &self,
        canvas: &mut Canvas<'_>,
        index: usize,
        row: &Row,
        count: usize,
        view: &View<'_>,
    ) {
        let rect = self.row_rect(index, count);
        let selected = index == self.focus && self.dropdown.is_none();
        if self.page == Page::Tools {
            Self::render_tool(canvas, rect, row, selected);
            return;
        }
        canvas.rectangle(
            rect,
            if selected { ui::SELECTED } else { ui::ROW },
            if selected {
                ui::ACCENT
            } else {
                ui::ROW_EDGE_SOFT
            },
        );
        let colour = if row.enabled { ui::TEXT } else { ui::MUTED };
        let y = rect.top + 5;
        let mut x = rect.left + 10;
        let right = rect.right - 10;
        if let Some(checked) = row.checked {
            canvas.check(x, y + 1, checked);
            x += 20;
        }
        let in_column = row.volume.is_some() || row.value.is_some();
        let label_room = if in_column {
            self.value_left(count) - 8 - x
        } else {
            right - x
        };
        let end = canvas.text(row.label, x, y, colour, Align::Left, Some(label_room));
        if let (Item::Volume(_), Some(level)) = (row.item, row.volume) {
            let heard = !view.host.muted
                && (row.item == Item::Volume(Slider::Master) || view.host.volumes[0] > 0);
            self.render_slider(canvas, index, count, level, selected, heard);
            let text = format!("{level}%");
            canvas.text(
                &text,
                right,
                y,
                if heard { ui::TEXT } else { ui::MUTED },
                Align::Right,
                None,
            );
            return;
        }
        if let Some(value) = row.value {
            canvas.text(value, right - 18, y, colour, Align::Right, None);
            canvas.chevron(right, y, if selected { ui::ACCENT } else { ui::TEXT });
            return;
        }
        if matches!(
            row.item,
            Item::SoundPage | Item::KeysPage | Item::ButtonsPage | Item::Map
        ) {
            canvas.arrow(
                right,
                y + 1,
                1,
                if selected { ui::ACCENT } else { ui::TEXT },
            );
            return;
        }
        if !row.shortcut.is_empty() {
            canvas.text(
                row.shortcut,
                right,
                y,
                colour,
                Align::Right,
                Some(right - end - 12),
            );
        }
    }

    /// F3's buttons, drawn as the PoP2 port's 0.8 release draws them:
    /// Open map with its label centred and a gold chevron, the switches
    /// with a box and a gold tick. Resume is the page's back button.
    fn render_tool(canvas: &mut Canvas<'_>, rect: Rect, row: &Row, selected: bool) {
        canvas.rectangle(
            rect,
            if selected { ui::SELECTED } else { ui::ROW },
            if selected { ui::ACCENT } else { ui::ROW_EDGE },
        );
        let (left, top, right) = (rect.left, rect.top, rect.right);
        if let Some(checked) = row.checked {
            canvas.rectangle(
                Rect::new(left + 10, top + 9, left + 21, top + 20),
                ui::WELL,
                ui::MUTED_LIGHT,
            );
            if checked {
                for d in 0..2 {
                    canvas.line(
                        (left + 12, top + 14 + d),
                        (left + 15, top + 17 + d),
                        ui::ACCENT,
                    );
                    canvas.line(
                        (left + 15, top + 17 + d),
                        (left + 19, top + 11 + d),
                        ui::ACCENT,
                    );
                }
            }
            let room = right - left - 39;
            canvas.text(
                row.label,
                left + 31,
                top + 10,
                ui::TEXT,
                Align::Left,
                Some(room),
            );
            return;
        }
        let middle = (top + rect.bottom) / 2;
        canvas.text(
            row.label,
            (left + right) / 2 - 10,
            middle - 5,
            ui::TEXT,
            Align::Centre,
            None,
        );
        for d in 0..2 {
            canvas.line(
                (right - 23 + d, middle - 5),
                (right - 18 + d, middle),
                ui::ACCENT,
            );
            canvas.line(
                (right - 18 + d, middle),
                (right - 23 + d, middle + 5),
                ui::ACCENT,
            );
        }
    }

    fn render_slider(
        &self,
        canvas: &mut Canvas<'_>,
        index: usize,
        count: usize,
        level: u8,
        selected: bool,
        heard: bool,
    ) {
        let middle = self.row_rect(index, count).top + 10;
        let (left, end) = (self.volume_x(count, 0), self.volume_x(count, 100));
        let (top, bottom) = (middle - 3, middle + 2);
        let knob = self.volume_x(count, level);
        canvas.fill(Rect::new(left, top, end, bottom), ui::WELL_DARK);
        canvas.line((left, bottom), (end, bottom), ui::ROW_EDGE_LIT);
        canvas.line((end, top), (end, bottom), ui::ROW_EDGE_LIT);
        let inlay = if heard { ui::ACCENT } else { ui::MUTED };
        if knob > left + 1 {
            canvas.fill(Rect::new(left + 1, top + 1, knob, bottom - 1), inlay);
            canvas.line(
                (left + 1, top + 1),
                (knob, top + 1),
                ui::mix(inlay, ui::TEXT, 0.55),
            );
            canvas.line(
                (left + 1, bottom - 1),
                (knob, bottom - 1),
                ui::mix(inlay, ui::BLACK, 0.35),
            );
        }
        let face = if !heard {
            ui::MUTED
        } else if selected {
            ui::ACCENT
        } else {
            ui::MUTED_LIGHT
        };
        let (y, size) = (top + 3, KNOB);
        canvas.polygon(
            &[
                (knob, y - size),
                (knob + size, y),
                (knob, y + size),
                (knob - size, y),
            ],
            face,
            Some(ui::WELL_DARK),
        );
        canvas.polygon(
            &[(knob, y - size + 1), (knob - size + 1, y), (knob, y)],
            ui::mix(face, ui::TEXT, 0.45),
            None,
        );
        canvas.polygon(
            &[(knob, y + size - 1), (knob + size - 1, y), (knob, y)],
            ui::mix(face, ui::BLACK, 0.35),
            None,
        );
        canvas.point(knob - 2, y - 2, ui::mix(ui::TEXT, ui::WHITE, 0.6));
    }

    fn render_confirm(&self, canvas: &mut Canvas<'_>, view: &View<'_>) {
        canvas.panel(DIALOG);
        let middle = (DIALOG.left + DIALOG.right) / 2;
        canvas.heading(
            "New game?",
            middle,
            DIALOG.top + 20,
            ui::ACCENT,
            Align::Centre,
        );
        canvas.text(
            "Start a new game?",
            middle,
            DIALOG.top + 57,
            ui::TEXT,
            Align::Centre,
            None,
        );
        let warning = if view.session.needs_save() {
            "Unsaved progress will be lost."
        } else {
            "The game in progress will end."
        };
        canvas.text(
            warning,
            middle,
            DIALOG.top + 79,
            ui::MUTED,
            Align::Centre,
            Some(360),
        );
        for (i, (rect, label)) in dialog_buttons(DIALOG)
            .into_iter()
            .zip(["Cancel", "New game"])
            .enumerate()
        {
            canvas.button(rect, label, i == self.focus);
        }
    }

    fn render_about(&self, canvas: &mut Canvas<'_>) {
        canvas.panel(ABOUT);
        let middle = (ABOUT.left + ABOUT.right) / 2;
        canvas.heading(
            "Prince of Persia",
            middle,
            ABOUT.top + 20,
            ui::ACCENT,
            Align::Centre,
        );
        canvas.text(
            "Macintosh Native",
            middle,
            ABOUT.top + 46,
            ui::TEXT,
            Align::Centre,
            None,
        );
        let version = concat!("Version ", env!("CARGO_PKG_VERSION"));
        canvas.text(
            version,
            middle,
            ABOUT.top + 78,
            ui::MUTED,
            Align::Centre,
            None,
        );
        let label = if self.back_to_menu { "Back" } else { "Close" };
        canvas.button(single_button(ABOUT, ABOUT.top + 120), label, true);
        canvas.text(
            "by Pessegos",
            ABOUT.right - 42,
            ABOUT.top + 159,
            ui::MUTED,
            Align::Right,
            None,
        );
        ui::peach(canvas, ABOUT.right - 36, ABOUT.top + 155);
    }

    fn render_hall(&self, canvas: &mut Canvas<'_>, view: &View<'_>) {
        canvas.panel(HALL);
        let (name_x, time_x) = (HALL.left + 40, HALL.right - 40);
        let middle = (HALL.left + HALL.right) / 2;
        canvas.heading(
            "Hall of Fame",
            middle,
            HALL.top + 16,
            ui::ACCENT,
            Align::Centre,
        );
        canvas.text("Name", name_x, HALL.top + 50, ui::ACCENT, Align::Left, None);
        canvas.text(
            "Time left",
            time_x,
            HALL.top + 50,
            ui::ACCENT,
            Align::Right,
            None,
        );
        canvas.line(
            (name_x - 6, HALL.top + 68),
            (time_x + 6, HALL.top + 68),
            ui::ROW_EDGE,
        );
        let scores = view.session.scores.visible();
        if scores.is_empty() {
            canvas.text(
                "No names yet",
                middle,
                HALL_TOP + 2 * HALL_ROW,
                ui::MUTED,
                Align::Centre,
                None,
            );
        }
        for (i, score) in scores.iter().enumerate() {
            let y = HALL_TOP + i as i32 * HALL_ROW;
            canvas.text(
                &score.name,
                name_x,
                y,
                ui::TEXT,
                Align::Left,
                Some(time_x - name_x - 90),
            );
            let time = format!("{}:{:02}", score.minutes, score.seconds);
            canvas.text(&time, time_x, y, ui::TEXT, Align::Right, None);
        }
        let label = if self.back_to_menu { "Back" } else { "Close" };
        canvas.button(single_button(HALL, HALL.bottom - 44), label, true);
    }

    fn render_bindings(&self, canvas: &mut Canvas<'_>, view: &View<'_>) {
        canvas.panel(BINDINGS);
        let middle = (BINDINGS.left + BINDINGS.right) / 2;
        canvas.heading(
            self.title(),
            middle,
            BINDINGS.top + 12,
            ui::ACCENT,
            Align::Centre,
        );
        let header = BINDINGS.top + 38;
        canvas.text(
            "Action",
            BINDINGS.left + 40,
            header,
            ui::MUTED,
            Align::Left,
            None,
        );
        let keys = self.page == Page::Keys;
        for slot in 0..2 {
            let (x, _) = slot_rect(0, slot).middle();
            let text = if keys {
                ["Key 1", "Key 2"]
            } else {
                ["Button 1", "Button 2"]
            }[slot];
            canvas.text(text, x, header, ui::MUTED, Align::Centre, None);
        }
        let host = view.host;
        for (i, &act) in self.acts().iter().enumerate() {
            let y = SLOT_TOP + i as i32 * SLOT_ROW + 5;
            canvas.rectangle(
                Rect::new(BINDINGS.left + 22, y, BINDINGS.left + 30, y + 8),
                act.colour(),
                ui::mix(act.colour(), ui::BLACK, 0.4),
            );
            canvas.text(
                act.label(),
                BINDINGS.left + 40,
                y,
                ui::TEXT,
                Align::Left,
                Some(200),
            );
            for slot in 0..2 {
                let index = i * 2 + slot;
                let rect = slot_rect(i, slot);
                let (name, locked) = if keys {
                    (
                        host.keys.get(act, slot).map(bindings::key_name),
                        Keys::locked(act, slot),
                    )
                } else {
                    (
                        host.buttons
                            .get(act, slot)
                            .map(|p| p.label(host.pad_style).to_string()),
                        Buttons::locked(act, slot),
                    )
                };
                let selected = self.focus == index;
                let listening = selected && self.listening;
                canvas.rectangle(
                    rect,
                    if listening {
                        ui::LISTENING
                    } else if selected {
                        ui::SELECTED
                    } else {
                        ui::ROW
                    },
                    if selected {
                        ui::ACCENT
                    } else {
                        ui::ROW_EDGE_SOFT
                    },
                );
                let (cx, cy) = rect.middle();
                let (text, colour) = if listening {
                    (
                        if keys {
                            "Press a key"
                        } else {
                            "Press a button"
                        }
                        .to_string(),
                        ui::ACCENT,
                    )
                } else {
                    match name {
                        Some(name) => (name, if locked { ui::MUTED } else { ui::TEXT }),
                        None => ("-".into(), ui::MUTED),
                    }
                };
                canvas.text_middle(&text, cx, cy, colour, rect.width() - 10);
            }
        }
        let count = self.acts().len();
        let hint_y = BINDINGS.bottom - 68;
        let hint = if self.listening {
            "Esc: cancel".to_string()
        } else if !self.note.is_empty() {
            self.note.clone()
        } else {
            "Enter: change   Delete: clear   Esc: back".to_string()
        };
        canvas.text(
            &hint,
            middle,
            hint_y,
            ui::MUTED,
            Align::Centre,
            Some(BINDINGS.width() - 40),
        );
        if !keys {
            let name = match &host.pad_name {
                Some(name) if host.controller => name.clone(),
                Some(_) => "Controller switched off in Controls".into(),
                None => "No controller connected".into(),
            };
            canvas.text(
                &name,
                middle,
                hint_y - 20,
                ui::MUTED,
                Align::Centre,
                Some(BINDINGS.width() - 40),
            );
            let [left, right] = [Button::LeftStick, Button::RightStick]
                .map(|b| Pad::Button(b).label(host.pad_style));
            canvas.text(
                &format!("Hold {left} and {right} to restart the level"),
                middle,
                hint_y - 40,
                ui::MUTED,
                Align::Centre,
                Some(BINDINGS.width() - 40),
            );
        }
        for (i, (rect, label)) in binding_buttons()
            .into_iter()
            .zip(["Defaults", "Back"])
            .enumerate()
        {
            canvas.button(rect, label, self.focus == count * 2 + i);
        }
    }
}

/// Both sticks held in: the bar that fills until the level starts again, in
/// the strip under its name, as in the PoP2 port.
pub fn restart_bar(canvas: &mut Canvas<'_>, percent: u8, colour: ui::Rgb) {
    const LABEL: &str = "Restart level";
    strip_text(canvas, LABEL, pop1mac::screen::HEIGHT as i32 - 4, colour);
    let width = i32::from(canvas.title.width(LABEL));
    let left = (pop1mac::screen::WIDTH as i32 - width) / 2;
    let full = width * i32::from(percent) / 100;
    for x in 0..width {
        let colour = if x < full { colour } else { RESTART_TRACK };
        for y in [2, 1] {
            canvas.point(left + x, pop1mac::screen::HEIGHT as i32 - y, colour);
        }
    }
}

/// How to write a name with a controller, under the Hall of Fame's dialog.
pub fn name_hint(canvas: &mut Canvas<'_>, style: Style) {
    let [ok, cancel] = [Button::South, Button::East].map(|b| Pad::Button(b).label(style));
    let text = format!("Up/Down letter   Right next   Left erase   {ok} OK   {cancel} Cancel");
    notice_at(canvas, &text, 276);
}

/// A capture's toast, as the PoP2 port shows it: yellow words with a
/// shadow on a half-dark plate at the foot of the room, on the left, over
/// any photo there.
pub fn toast(canvas: &mut Canvas<'_>, text: &str) {
    let height = i32::from(canvas.font.height());
    let width = canvas.text_width(text);
    let room = i32::from(pop1mac::screen::VIEW.bottom);
    let plate_height = height + 8;
    let plate_top = room - 2 - plate_height;
    let x = canvas.left() + 8;
    let plate = Rect::new(x - 4, plate_top, x + width + 4, room - 3);
    // Over everything, photos and small print too, which show through it.
    canvas.shade(plate, 128);
    let y = plate_top + (plate_height - height) / 2 + canvas.cap();
    for (by, colour) in [(1, ui::BLACK), (0, ui::TOAST)] {
        let (x, y) = ((x + by) as f32, (y + by) as f32);
        canvas.words(text, x, y, colour, Align::Left, 1.0, width as f32);
    }
}

/// A notice of the window's, such as the sound or a controller, as the
/// PoP2 port shows it: in the status strip in place of the game's own
/// words, in their lettering and colour, with a shadow that keeps it clear
/// over a scene.
pub fn strip_notice(canvas: &mut Canvas<'_>, text: &str, colour: ui::Rgb) {
    // As the game writes its time: QuickDraw's baseline at the strip's foot.
    strip_text(canvas, text, pop1mac::screen::HEIGHT as i32 - 1, colour);
}

fn strip_text(canvas: &mut Canvas<'_>, text: &str, baseline: i32, colour: ui::Rgb) {
    let font = canvas.title;
    let left = (pop1mac::screen::WIDTH as i32 - i32::from(font.width(text))) / 2;
    let top = baseline - i32::from(font.ascent());
    let mut ink = Vec::new();
    font.ink(text, |x, y| ink.push((left + x, top + y)));
    for &(x, y) in &ink {
        canvas.point(x + 1, y + 1, ui::BLACK);
    }
    for &(x, y) in &ink {
        canvas.point(x, y, colour);
    }
}

fn notice_at(canvas: &mut Canvas<'_>, text: &str, top: i32) {
    let width = canvas.text_width(text) + 24;
    // In the middle of a wide page too, under its dialog.
    let left = (pop1mac::screen::WIDTH as i32 + canvas.spread() - width) / 2;
    let rect = Rect::new(left, top, left + width, top + 26);
    canvas.rectangle(rect, ui::PANEL, ui::PANEL_EDGE);
    let (x, y) = rect.middle();
    canvas.text_middle(text, x, y, ui::ACCENT, width);
    canvas.lift(rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::{Layer, compose};

    #[test]
    fn volume_keys_move_to_the_next_five_or_a_single_percent() {
        assert_eq!(GameMenu::volume_step(37, 1, false), 40);
        assert_eq!(GameMenu::volume_step(37, -1, false), 35);
        assert_eq!(GameMenu::volume_step(40, -1, false), 35);
        assert_eq!(GameMenu::volume_step(40, 1, true), 41);
    }

    #[test]
    fn the_command_list_fits_the_room_with_back_below_the_options() {
        let mut menu = GameMenu::new(Page::Menu);
        let panel = menu.panel(11);
        assert_eq!(panel.bottom - panel.top, 36 + 242 + 14);
        assert_eq!(menu.row_rect(0, 11).top, panel.top + 36);
        menu.show(Page::Options);
        let rows = 9;
        let panel = menu.panel(rows);
        assert!(panel.top >= 0 && panel.bottom <= 384);
        let back = menu.row_rect(rows - 1, rows);
        assert_eq!(back.width(), 132);
        assert!(back.bottom < panel.bottom);
        // Display's first row sits below two headings.
        assert_eq!(
            menu.row_rect(2, rows).top,
            panel.top + 36 + 2 * ROW + 2 * HEADING
        );
    }

    #[test]
    fn the_tools_switches_stand_side_by_side_between_open_map_and_resume() {
        let menu = GameMenu::new(Page::Tools);
        let panel = menu.panel(4);
        assert_eq!((panel.width(), panel.bottom - panel.top), (312, 206));
        let [map, peaceful, god, resume] = [0, 1, 2, 3].map(|i| menu.row_rect(i, 4));
        assert_eq!((peaceful.top, peaceful.bottom), (god.top, god.bottom));
        assert!(map.bottom < peaceful.top && god.bottom < resume.top);
        assert_eq!((map.left, map.right), (peaceful.left, god.right));
        assert_eq!((resume.left, resume.right), (map.left, map.right));
        assert!(peaceful.right < god.left);
        assert_eq!(map.left - panel.left, panel.right - map.right);
    }

    #[test]
    fn the_new_game_question_starts_on_cancel() {
        assert_eq!(GameMenu::new(Page::Confirm).focus, 0);
        let mut menu = GameMenu::new(Page::Menu);
        menu.show(Page::Confirm);
        assert_eq!(menu.focus, 0);
    }

    #[test]
    fn the_buttons_of_pages_without_rows_can_be_pressed() {
        let mut question = GameMenu::new(Page::Confirm);
        assert_eq!(question.press(), Some(Close));
        question.focus = 1;
        assert_eq!(question.press(), Some(New));
        for page in [Page::About, Page::Hall] {
            assert_eq!(GameMenu::new(page).press(), Some(Close), "{page:?}");
            let mut menu = GameMenu::new(Page::Menu);
            menu.show(page);
            assert_eq!((menu.press(), menu.page), (None, Page::Menu));
        }
    }

    #[test]
    fn pages_opened_by_a_shortcut_close_and_from_the_menu_go_back() {
        let mut menu = GameMenu::new(Page::Options);
        assert_eq!(menu.back(), Some(Close));
        let mut menu = GameMenu::new(Page::Menu);
        menu.show(Page::Options);
        assert_eq!(menu.back(), None);
        assert_eq!((menu.page, menu.focus), (Page::Menu, 5));
        assert_eq!(menu.back(), Some(Close));
    }

    #[test]
    fn a_capture_toast_sits_at_the_foot_of_the_room_on_the_left() {
        let font = pop1mac::lettering::ours();
        let (w, h) = (pop1mac::screen::WIDTH, pop1mac::screen::HEIGHT);
        let mut pixels = vec![200; w * h * 3];
        let mut canvas = Canvas::new(&mut pixels, &font, &font);
        // A photo low on the left, as on a page with pictures.
        let photo = ui::Photo::new(2, 2, vec![50; 12]);
        canvas.photo(Rect::new(0, 300, 99, 383), &photo);
        let text = "Saved screenshot as PoP1 2026-12-18 18.15.37.png";
        toast(&mut canvas, text);
        let overlays = canvas.take_overlays();
        // The plate goes over the photo, and the words and their shadow over it.
        let [.., plate, shadow, words] = &overlays[..] else {
            panic!("{} overlays", overlays.len());
        };
        assert!(matches!(plate.layer, Layer::Shade(128)));
        let height = i32::from(font.height());
        assert_eq!(
            plate.rect,
            Rect::new(
                4,
                384 - 2 - height - 8,
                8 + canvas.text_width(text) + 4,
                381
            )
        );
        assert!(words.rect.left >= 8 && shadow.rect.right <= plate.rect.right);
        drop(canvas);
        // Half dark under the words, over the page and the photo alike.
        let shown = compose(&pixels, w, &overlays, 1);
        let at = |x: usize, y: usize| shown[(y * w + x) * 3];
        assert_eq!((at(150, 381), at(5, 381)), (100, 25));
        assert_eq!((at(150, 300), at(5, 310)), (200, 50));
        // It keeps to the window's left edge where a wide page stands in
        // the middle of it, and the controller's hint to the page's middle.
        let mut pixels = vec![200; 955 * h * 3];
        let mut canvas = Canvas::wide(&mut pixels, 955, 47, 860, &font, &font);
        canvas.photo(Rect::new(-40, 300, 59, 383), &photo);
        toast(&mut canvas, text);
        let overlays = canvas.take_overlays();
        assert_eq!(overlays[overlays.len() - 3].rect.left, 4);
        name_hint(&mut canvas, Style::default());
        drop(canvas);
        let row = &pixels[280 * 955 * 3..][..955 * 3];
        let changed = |x: &usize| row[x * 3] != 200;
        let (first, last) = (
            (0..955).find(changed).unwrap(),
            (0..955).rfind(changed).unwrap(),
        );
        assert!((first + last).abs_diff(2 * 47 + 860) <= 2);
    }

    #[test]
    fn the_menu_key_leads_from_any_page_to_the_menu_as_in_the_pop2_port() {
        // F2's screenshots, F3's tools and pages opened by a shortcut.
        for (page, focus) in [
            (Page::Shots, 0),
            (Page::Tools, 0),
            (Page::Saves, 4),
            (Page::Options, 5),
            (Page::Sound, 5),
            (Page::Controls, 6),
            (Page::Keys, 6),
            (Page::Buttons, 6),
            (Page::Hall, 7),
            (Page::Cutscenes, 8),
        ] {
            let mut menu = GameMenu::new(page);
            assert_eq!(menu.menu_key(), None, "{page:?}");
            assert_eq!((menu.page, menu.focus), (Page::Menu, focus), "{page:?}");
            // Pressed again, it closes the menu.
            assert_eq!(menu.menu_key(), Some(Close), "{page:?}");
        }
        assert_eq!(GameMenu::new(Page::About).menu_key(), Some(Close));
        let mut question = GameMenu::new(Page::Confirm);
        assert_eq!(question.menu_key(), None);
        assert_eq!(question.page, Page::Confirm);
    }

    #[test]
    fn remap_slots_move_in_rows_of_two_then_to_the_buttons() {
        let mut menu = GameMenu::new(Page::Menu);
        menu.page = Page::Keys;
        menu.focus = 0;
        let mut host = Host::default();
        let defaults = ACTS.len() * 2;
        menu.binding_key(Keycode::Right, &mut host);
        assert_eq!(menu.focus, 1);
        menu.binding_key(Keycode::Up, &mut host);
        assert_eq!(menu.focus, defaults + 1);
        menu.binding_key(Keycode::Left, &mut host);
        assert_eq!(menu.focus, defaults);
        menu.binding_key(Keycode::Down, &mut host);
        assert_eq!(menu.focus, 0);
        menu.binding_key(Keycode::Return, &mut host);
        assert!(menu.listening_keys());
        assert!(menu.bind_key(Scancode::A, &mut host));
        assert_eq!(host.keys.action(Scancode::A), Some(Act::Left));
        assert!(!menu.listening);
        assert_eq!(menu.binding_key(Keycode::Delete, &mut host), Some(Bindings));
        assert_eq!(host.keys.action(Scancode::A), None);
        menu.focus = defaults;
        assert_eq!(menu.binding_key(Keycode::Return, &mut host), Some(Bindings));
        assert_eq!(host.keys, Keys::default());
    }
}
