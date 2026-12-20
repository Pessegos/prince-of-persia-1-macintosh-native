//! Saved games in a folder beside the import, and the page that lists them
//! as the PoP2 port's does. The files are the Mac's own 16-byte saves,
//! named after the save, so they still open in the original game.
use crate::{
    menu::Command,
    scroll::Scroll,
    ui::{self, Align, Canvas, Photo, Rect, Rgb, Target},
};
use pop1mac::{
    data::GameData,
    save::{HighScores, SaveGame},
    screen::{Screen, VIEW, WIDTH},
    session::Session,
};
use sdl3::keyboard::Keycode;
use std::{
    cell::Cell,
    ffi::OsStr,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub const FOLDER: &str = "Saves";
/// The saves' order as the player arranged them: a file name a line, the
/// first at the top.
const ORDER: &str = ".order";
const PREVIEW_WIDTH: usize = WIDTH / 2;
const PREVIEW_HEIGHT: usize = VIEW.bottom as usize / 2;
const NAME_LIMIT: usize = 28;

pub struct Slot {
    pub path: PathBuf,
    pub name: String,
    pub save: Option<SaveGame>,
    pub date: String,
    modified: SystemTime,
    /// The room the save starts in, at full size.
    preview: Option<Photo>,
}

pub fn folder(dir: &Path) -> PathBuf {
    dir.join(FOLDER)
}

/// Every save in the folder as the player arranged them, under those made
/// since, the newest first. A file that is not a saved game is left out;
/// one that cannot be read is listed as unavailable.
pub fn list(folder: &Path, data: &GameData) -> Vec<Slot> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut slots: Vec<Slot> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            if !meta.is_file() || meta.len() != 16 {
                return None;
            }
            let path = entry.path();
            let name = path.file_name()?.to_string_lossy().into_owned();
            if name.starts_with('.') {
                return None;
            }
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            let save = SaveGame::read(&path).ok();
            Some(Slot {
                preview: save.and_then(|save| preview(data, save)),
                path,
                name,
                save,
                date: date(modified),
                modified,
            })
        })
        .collect();
    let order = read_order(folder);
    let place = |slot: &Slot| order.iter().position(|name| *name == slot.name);
    slots.sort_by_cached_key(|slot| {
        let newest = std::cmp::Reverse(slot.modified);
        (place(slot), newest, slot.name.to_lowercase())
    });
    slots
}

/// The names in the order the player gave them. Without the file, or with
/// a damaged one, only the arrangement is lost.
fn read_order(folder: &Path) -> Vec<String> {
    std::fs::read(folder.join(ORDER)).map_or_else(
        |_| Vec::new(),
        |bytes| {
            let text = String::from_utf8_lossy(&bytes);
            text.lines().map(str::to_string).collect()
        },
    )
}

/// Keep this order for the next time the saves are listed, written whole or
/// not at all.
pub fn write_order(folder: &Path, names: &[String]) -> Result<(), String> {
    use std::io::Write;
    let path = folder.join(ORDER);
    let write = || -> std::io::Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(folder)?;
        for name in names {
            writeln!(temp, "{name}")?;
        }
        temp.as_file().sync_all()?;
        temp.persist(&path)?;
        Ok(())
    };
    write().map_err(|e| format!("{}: {e}", path.display()))
}

/// A save's place goes to the name it takes, or to none: a new save of an
/// old one's name starts at the top like any other.
fn replace_in_order(path: &Path, with: Option<&Path>) {
    let name = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned());
    let (Some(folder), Some(old)) = (path.parent(), name(path)) else {
        return;
    };
    let mut order = read_order(folder);
    let Some(at) = order.iter().position(|name| *name == old) else {
        return;
    };
    match with.and_then(name) {
        Some(new) => order[at] = new,
        None => {
            order.remove(at);
        }
    }
    // The save itself is already as it should be.
    let _ = write_order(folder, &order);
}

/// Where a new save of this name goes, at the top of the list.
pub fn new_save(folder: &Path, name: &str) -> PathBuf {
    let path = new_path(folder, name);
    replace_in_order(&path, None);
    path
}

/// The room a save starts in, drawn as the game draws it, at half size.
pub fn preview(data: &GameData, save: SaveGame) -> Option<Photo> {
    let mut session = Session::new(data, HighScores::default()).ok()?;
    session.challenge = false;
    session.open(data, save).ok()?;
    let mut screen = Screen::new(data.palette);
    session.render(data, &mut screen);
    let mut rgb = vec![0; WIDTH * pop1mac::screen::HEIGHT * 3];
    screen.rgb(&mut rgb);
    // The room without the strip below it.
    rgb.truncate(WIDTH * VIEW.bottom as usize * 3);
    Some(Photo::new(WIDTH, VIEW.bottom as usize, rgb))
}

/// A file name for a save's name: characters no system takes in a file
/// name become spaces, and none ends in a dot or a space.
pub fn file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']).trim();
    let reserved = {
        let upper = trimmed.to_uppercase();
        let stem = upper.split('.').next().unwrap_or("");
        matches!(stem, "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit())
    };
    if trimmed.is_empty() || reserved {
        format!("Prince {trimmed}").trim().to_string()
    } else {
        trimmed.to_string()
    }
}

/// Where a new save of this name goes, numbered after any of the same name.
fn new_path(folder: &Path, name: &str) -> PathBuf {
    free_path(folder, name, None)
}

/// A path for `name` that no file in the folder takes, apart from `own`.
fn free_path(folder: &Path, name: &str, own: Option<&OsStr>) -> PathBuf {
    let base = file_name(name);
    let taken = |candidate: &str| {
        std::fs::read_dir(folder).is_ok_and(|entries| {
            entries.flatten().any(|e| {
                Some(e.file_name().as_os_str()) != own
                    && e.file_name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(candidate)
            })
        })
    };
    let mut candidate = base.clone();
    let mut number = 2;
    while taken(&candidate) {
        candidate = format!("{base} {number}");
        number += 1;
    }
    folder.join(candidate)
}

/// Give a save another name. The name is the file's, so the file moves to
/// it, holding the same game and keeping its date and its place in the
/// list. A name another save has gets the next number, as a new save does.
pub fn rename(path: &Path, name: &str) -> Result<PathBuf, String> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let own = path.file_name();
    let target = free_path(folder, name, own);
    if target.file_name() == own {
        return Ok(path.to_path_buf());
    }
    std::fs::rename(path, &target).map_err(|e| format!("{}: {e}", path.display()))?;
    replace_in_order(path, Some(&target));
    Ok(target)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The day and time a save was written, in the computer's own time zone.
pub fn date(time: SystemTime) -> String {
    let nanos = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i64);
    let mut dt = sdl3::sys::time::SDL_DateTime::default();
    // SAFETY: SDL_TimeToDateTime only writes the structure it is given.
    let ok = unsafe { sdl3::sys::time::SDL_TimeToDateTime(nanos, &mut dt, true) };
    if !ok {
        return String::new();
    }
    let month = MONTHS
        .get(dt.month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("");
    format!(
        "{} {month} {}  {:02}:{:02}",
        dt.day, dt.year, dt.hour, dt.minute
    )
}

pub enum Reply {
    None,
    Back,
    Command(Command),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Tab(usize),
    List,
    /// The chosen save's name, with its quill.
    Rename,
    Button(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Button {
    Back,
    Delete,
    Overwrite,
    NewSave,
    Load,
}

/// What is under the pointer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    /// An answer of the open question.
    Answer(usize),
    /// A save of the list.
    Row(usize),
    /// The bar beside the list.
    Bar,
    Control(Focus),
}

enum Dialog {
    /// A name for a new save, or a new name for the chosen one.
    Name {
        text: String,
        caret: usize,
        rename: bool,
    },
    Delete,
    Overwrite,
}

/// The page fills the room above the strip where the game shows its time.
const PANEL: Rect = Rect::new(16, 8, 623, 375);
const TABS: [Rect; 2] = [Rect::new(36, 44, 140, 70), Rect::new(146, 44, 250, 70)];
/// The line under the tabs.
const RULE_Y: i32 = 79;
const LIST_LEFT: i32 = 36;
const LIST_RIGHT: i32 = 266;
/// The list as narrow as it gets, with the name beside the preview.
const NARROW_RIGHT: i32 = 234;
const LIST_TOP: i32 = 90;
const ROW: i32 = 42;
const VISIBLE: usize = 5;
/// How far the pointer goes, pressed on a save, before the save follows it.
const LIFT: i32 = 4;
/// A save held this near the list's top or foot scrolls it, at most this
/// many units a second, as in the PoP2 port.
const EDGE: i32 = 16;
const EDGE_SPEED: f32 = 260.0;
/// Between the list and the preview.
const GAP: i32 = 16;
/// The preview's frame, around the room at half the page's size: at twice
/// that, in the window as it opens, it shows the game's own pixels.
const PREVIEW: Rect = Rect::new(
    603 - PREVIEW_WIDTH as i32 - 1,
    LIST_TOP,
    603,
    LIST_TOP + PREVIEW_HEIGHT as i32 + 1,
);
/// How much narrower the preview is in a 16:9 window, which leaves the name
/// and details beside it the room they have in the PoP2 port.
const PREVIEW_GIVES: i32 = 28;
/// How tall the chosen save's name is with the quill that renames it,
/// whether it takes one line or two.
const NAME_HEIGHT: i32 = 22;
/// How far down a long name's second line is.
const NAME_LINE: i32 = 11;
/// Where the lettering starts, past the quill.
const NAME_INDENT: i32 = 24;
const RENAME_TIP: &str = "Rename save";
/// How much wider than the classic page the wide page grows, as the PoP2
/// port's saves page grows up to about 2:1: here a little further.
pub const WIDE_LIMIT: i32 = 220;
/// From how much wider (a 16:9 window) the name and details go beside the
/// preview, as on the PoP2 port's wide page; a narrower wide page gives the
/// list its room instead.
const BESIDE_FROM: i32 = ui::WIDE_SPREAD;
/// Rows between the details, under the preview and beside it.
const DETAIL_LINE: i32 = 12;
const DETAIL_LINE_BESIDE: i32 = 14;
const DIALOG: Rect = Rect::centred(400, 166);
const FIELD: Rect = Rect::new(
    DIALOG.left + 24,
    DIALOG.top + 54,
    DIALOG.right - 24,
    DIALOG.top + 84,
);

/// A save the pointer pressed and may be moving.
struct Hold {
    row: usize,
    /// Where it was pressed, and how far down its row.
    from: i32,
    grip: i32,
    /// Where the pointer is now.
    y: i32,
    moving: bool,
    /// When the list last scrolled under it.
    pulled: Option<Instant>,
}

pub struct SaveBrowser {
    save_mode: bool,
    can_save: bool,
    slots: Vec<Slot>,
    selected: usize,
    scroll: Scroll,
    hold: Option<Hold>,
    /// The save of the last whole click: a double click is two on one.
    clicked: Option<PathBuf>,
    focus: Focus,
    /// The pointer rests on the name, which shows how to rename it.
    over_name: bool,
    /// How much wider than the classic page it was last drawn.
    spread: Cell<i32>,
    dialog: Option<Dialog>,
    dialog_focus: usize,
    status: String,
    error: bool,
    current: Option<PathBuf>,
    default_name: String,
    back: &'static str,
}

impl SaveBrowser {
    /// `can_save`: a game is being played. `default_name` names a new save.
    pub fn new(
        save_mode: bool,
        can_save: bool,
        slots: Vec<Slot>,
        current: Option<PathBuf>,
        default_name: String,
        back_to_menu: bool,
    ) -> Self {
        let save_mode = save_mode && can_save;
        let selected = current
            .as_ref()
            .and_then(|path| slots.iter().position(|s| &s.path == path))
            .unwrap_or(0);
        let mut browser = Self {
            save_mode,
            can_save,
            slots,
            selected,
            scroll: Scroll::default(),
            hold: None,
            clicked: None,
            focus: Focus::List,
            over_name: false,
            spread: Cell::new(0),
            dialog: None,
            dialog_focus: 1,
            status: String::new(),
            error: false,
            current,
            default_name,
            back: if back_to_menu { "Back" } else { "Close" },
        };
        browser.focus = if browser.slots.is_empty() {
            Focus::Button(browser.buttons().len() - 1)
        } else {
            Focus::List
        };
        browser.keep_visible();
        browser.scroll.settle();
        browser
    }

    /// The list read again after a change, keeping `select` chosen.
    pub fn refresh(&mut self, slots: Vec<Slot>, select: Option<&Path>, status: &str, error: bool) {
        let previous = self.selected;
        self.slots = slots;
        self.hold = None;
        self.selected = select
            .and_then(|path| self.slots.iter().position(|s| s.path == path))
            .unwrap_or(previous.min(self.slots.len().saturating_sub(1)));
        if let Some(path) = select.filter(|_| !error && self.save_mode) {
            self.current = Some(path.to_path_buf());
        }
        self.status = status.into();
        self.error = error;
        self.dialog = None;
        if self.slots.is_empty() && matches!(self.focus, Focus::List | Focus::Rename) {
            self.focus = Focus::Button(self.buttons().len() - 1);
        }
        self.keep_visible();
    }

    /// The list read again after the chosen save took another name.
    pub fn renamed(&mut self, slots: Vec<Slot>, from: &Path, to: &Path) {
        let current = self
            .current
            .take()
            .map(|c| if c == from { to.to_path_buf() } else { c });
        self.refresh(slots, Some(to), "Save renamed", false);
        self.current = current;
    }

    /// Whether the Save tab is open.
    pub fn saving(&self) -> bool {
        self.save_mode
    }

    /// Whether the chosen save can take another name: it holds a game.
    fn can_rename(&self) -> bool {
        self.slot().is_some_and(|s| s.save.is_some())
    }

    fn rename(&mut self) -> Reply {
        if let Some(text) = self
            .slot()
            .filter(|_| self.can_rename())
            .map(|s| s.name.clone())
        {
            self.dialog_focus = 1;
            self.dialog = Some(Dialog::Name {
                caret: text.chars().count(),
                text,
                rename: true,
            });
        }
        Reply::None
    }

    /// A save's name is being typed.
    pub fn typing(&self) -> bool {
        matches!(self.dialog, Some(Dialog::Name { .. }))
    }

    fn buttons(&self) -> &'static [Button] {
        if self.save_mode {
            &[
                Button::Back,
                Button::Delete,
                Button::Overwrite,
                Button::NewSave,
            ]
        } else {
            &[Button::Back, Button::Delete, Button::Load]
        }
    }

    fn button_rects(&self) -> Vec<Rect> {
        let (top, bottom) = (PANEL.bottom - 40, PANEL.bottom - 12);
        // A wide page keeps the buttons' sizes and moves the actions to its
        // right edge.
        let spread = self.spread.get();
        let mut rects = vec![
            Rect::new(36, top, 106, bottom),
            Rect::new(114, top, 196, bottom),
        ];
        if self.save_mode {
            rects.push(Rect::new(348, top, 470, bottom).moved(spread));
        }
        rects.push(Rect::new(478, top, 603, bottom).moved(spread));
        rects
    }

    /// The panel, as wide as the page.
    fn panel(&self) -> Rect {
        Rect::new(
            PANEL.left,
            PANEL.top,
            PANEL.right + self.spread.get(),
            PANEL.bottom,
        )
    }

    /// The name and details stand beside the preview on a page wide enough.
    fn beside(&self) -> bool {
        self.spread.get() >= BESIDE_FROM
    }

    /// Past a 16:9 page, the preview first takes back its full size, then
    /// the list and the name beside the preview share what is left.
    fn list_right(&self) -> i32 {
        let spread = self.spread.get();
        if self.beside() {
            NARROW_RIGHT + (spread - BESIDE_FROM - PREVIEW_GIVES).max(0) / 2
        } else {
            LIST_RIGHT + spread
        }
    }

    fn preview(&self) -> Rect {
        let left = self.list_right() + GAP;
        let width = if self.beside() {
            let gives = PREVIEW_GIVES - (self.spread.get() - BESIDE_FROM);
            PREVIEW.width() - gives.max(0)
        } else {
            PREVIEW.width()
        };
        // The frame around the room in its own shape.
        let room = (width - 1) * PREVIEW_HEIGHT as i32 / PREVIEW_WIDTH as i32;
        Rect::new(left, PREVIEW.top, left + width, PREVIEW.top + room + 1)
    }

    /// The chosen save's name with its quill: under the preview, or at the
    /// top of the column beside it.
    fn name_rect(&self) -> Rect {
        let preview = self.preview();
        let (left, top) = if self.beside() {
            (preview.right + 10, LIST_TOP)
        } else {
            (preview.left, preview.bottom + 1)
        };
        let right = PREVIEW.right + self.spread.get();
        Rect::new(left, top, right, top + NAME_HEIGHT)
    }

    /// Dialogs stay in the middle of a wide page.
    fn dialog(&self) -> Rect {
        DIALOG.moved(self.spread.get() / 2)
    }

    fn field(&self) -> Rect {
        FIELD.moved(self.spread.get() / 2)
    }

    fn label(button: Button) -> &'static str {
        match button {
            Button::Back => "Back",
            Button::Delete => "Delete",
            Button::Overwrite => "Overwrite",
            Button::NewSave => "New save",
            Button::Load => "Load",
        }
    }

    fn slot(&self) -> Option<&Slot> {
        self.slots.get(self.selected)
    }

    fn enabled(&self, button: Button) -> bool {
        match button {
            Button::Back | Button::NewSave => true,
            Button::Delete => self.slot().is_some(),
            Button::Overwrite => self.slot().is_some(),
            Button::Load => self.slot().is_some_and(|s| s.save.is_some()),
        }
    }

    fn keep_visible(&mut self) {
        self.scroll
            .measure(self.slots.len() as i32 * ROW, VISIBLE as i32 * ROW);
        let top = self.selected as i32 * ROW;
        self.scroll.reveal(top, top + ROW);
    }

    /// Glide `notches` of the wheel up, a save each.
    pub fn wheel(&mut self, notches: f32) {
        if self.dialog.is_none() {
            self.scroll.by(-notches * ROW as f32);
        }
    }

    /// Move the page on to `now`. True when it needs drawing.
    pub fn animate(&mut self, now: Instant) -> bool {
        let pull = self.pull();
        let Some(hold) = self.hold.as_mut().filter(|_| pull != 0.0) else {
            if let Some(hold) = &mut self.hold {
                hold.pulled = None;
            }
            return self.scroll.animate(now);
        };
        // The save stays under the pointer and the list itself moves.
        let seconds = hold.pulled.replace(now).map_or(0.0, |before| {
            now.saturating_duration_since(before).as_secs_f32()
        });
        self.scroll.push(pull * EDGE_SPEED * seconds.min(0.05));
        true
    }

    /// Whether the page is on its way somewhere.
    pub fn moving(&self) -> bool {
        self.holding() || self.scroll.target() != self.scroll.offset()
    }

    /// The pointer holds a save or the bar.
    pub fn holding(&self) -> bool {
        self.hold.is_some() || self.scroll.held()
    }

    /// How fast the list scrolls under a save held at its top or foot, from
    /// -1 to 1.
    fn pull(&self) -> f32 {
        let Some(hold) = self.hold.as_ref().filter(|hold| hold.moving) else {
            return 0.0;
        };
        let list = self.list();
        let past = |distance: i32| (distance as f32 / EDGE as f32).clamp(0.25, 1.0);
        let (top, foot) = (list.top + EDGE - hold.y, hold.y - (list.bottom - EDGE));
        let most = (self.slots.len() as i32 - VISIBLE as i32) * ROW;
        if top > 0 && self.scroll.offset() > 0 {
            -past(top)
        } else if foot > 0 && self.scroll.offset() < most {
            past(foot)
        } else {
            0.0
        }
    }

    /// Where the save being moved is: the top of its row, from the top of
    /// the list.
    fn held_top(&self, hold: &Hold) -> i32 {
        let top = hold.y - hold.grip - LIST_TOP + self.scroll.offset();
        top.clamp(0, (self.slots.len() as i32 - 1).max(0) * ROW)
    }

    /// The place it would take: the row nearest to it.
    fn place(&self, hold: &Hold) -> usize {
        ((self.held_top(hold) + ROW / 2) / ROW) as usize
    }

    /// The save drawn at a place of the list: while one is moved, the others
    /// close up around the place it would take.
    fn shown(&self, at: usize) -> usize {
        let Some(hold) = self.hold.as_ref().filter(|hold| hold.moving) else {
            return at;
        };
        let place = self.place(hold);
        if at == place {
            return hold.row;
        }
        let others = if at < place { at } else { at - 1 };
        if others < hold.row {
            others
        } else {
            others + 1
        }
    }

    /// Put a save in another place of the list, to be kept.
    fn arrange(&mut self, from: usize, to: usize) -> Reply {
        let slot = self.slots.remove(from);
        self.slots.insert(to, slot);
        self.selected = to;
        self.focus = Focus::List;
        self.status.clear();
        self.error = false;
        self.keep_visible();
        let names = self.slots.iter().map(|slot| slot.name.clone()).collect();
        Reply::Command(Command::Arrange(names))
    }

    /// Ctrl with Up or Down moves the chosen save, as dragging it does.
    pub fn nudge(&mut self, down: bool) -> Reply {
        if self.dialog.is_some() || self.slots.is_empty() {
            return Reply::None;
        }
        self.cancel();
        let to = if down {
            self.selected + 1
        } else {
            self.selected.wrapping_sub(1)
        };
        if to < self.slots.len() {
            self.arrange(self.selected, to)
        } else {
            Reply::None
        }
    }

    /// Let go of what the pointer holds, and leave it where it was.
    pub fn cancel(&mut self) {
        self.hold = None;
        self.clicked = None;
        self.scroll.let_go();
    }

    /// The left button came up at x, y, `double` when it ends a double
    /// click: a save moved stays in its new place, and one clicked twice on
    /// the Load tab is loaded.
    pub fn release(&mut self, x: i32, y: i32, double: bool) -> Reply {
        self.drag(y);
        self.scroll.let_go();
        let Some(hold) = self.hold.take() else {
            return Reply::None;
        };
        if hold.moving {
            self.clicked = None;
            let place = self.place(&hold);
            return if place == hold.row {
                Reply::None
            } else {
                self.arrange(hold.row, place)
            };
        }
        let path = self.slots.get(hold.row).map(|slot| slot.path.clone());
        let again = self.clicked == path;
        self.clicked = path;
        if double && again && !self.save_mode && self.hit(x, y) == Some(Hit::Row(hold.row)) {
            return self.press(Button::Load);
        }
        Reply::None
    }

    fn switch(&mut self, save: bool) {
        if save && !self.can_save {
            self.status = "Save unavailable right now".into();
            self.error = false;
            return;
        }
        if self.save_mode != save {
            self.save_mode = save;
            self.status.clear();
        }
    }

    fn press(&mut self, button: Button) -> Reply {
        if !self.enabled(button) {
            return Reply::None;
        }
        self.dialog_focus = 1;
        match button {
            Button::Back => Reply::Back,
            Button::Delete => {
                self.dialog = Some(Dialog::Delete);
                Reply::None
            }
            Button::Overwrite => {
                self.dialog = Some(Dialog::Overwrite);
                Reply::None
            }
            Button::NewSave => {
                let text = self.default_name.clone();
                self.dialog = Some(Dialog::Name {
                    caret: text.chars().count(),
                    text,
                    rename: false,
                });
                Reply::None
            }
            Button::Load => match self.slot() {
                Some(slot) => Reply::Command(Command::Load(slot.path.clone())),
                None => Reply::None,
            },
        }
    }

    /// Enter on the list: overwrite when saving, load when loading.
    fn primary(&mut self) -> Reply {
        if self.save_mode {
            self.press(Button::Overwrite)
        } else {
            self.press(Button::Load)
        }
    }

    fn answer(&mut self) -> Reply {
        let Some(dialog) = self.dialog.take() else {
            return Reply::None;
        };
        if self.dialog_focus == 0 {
            return Reply::None;
        }
        let path = self.slot().map(|s| s.path.clone());
        match dialog {
            Dialog::Name {
                text,
                caret,
                rename,
            } => {
                let name = text.trim().to_string();
                if name.is_empty() {
                    self.dialog = Some(Dialog::Name {
                        text,
                        caret,
                        rename,
                    });
                    return Reply::None;
                }
                match (rename, path) {
                    (false, _) => Reply::Command(Command::SaveNew(name)),
                    // The same name leaves the file as it is.
                    (true, Some(path)) if self.slot().is_some_and(|s| s.name != name) => {
                        Reply::Command(Command::Rename(path, name))
                    }
                    (true, _) => Reply::None,
                }
            }
            Dialog::Delete => path.map_or(Reply::None, |p| Reply::Command(Command::Delete(p))),
            Dialog::Overwrite => {
                path.map_or(Reply::None, |p| Reply::Command(Command::Overwrite(p)))
            }
        }
    }

    /// Characters typed into the name of a new save.
    pub fn text(&mut self, typed: &str) {
        if let Some(Dialog::Name { text, caret, .. }) = &mut self.dialog {
            for c in typed.chars().filter(|c| !c.is_control()) {
                if text.chars().count() >= NAME_LIMIT {
                    break;
                }
                let at = text
                    .char_indices()
                    .nth(*caret)
                    .map_or(text.len(), |(i, _)| i);
                text.insert(at, c);
                *caret += 1;
            }
        }
    }

    /// A controller button in the name dialog: the D-pad writes the name
    /// one letter at a time, as in the Hall of Fame's.
    pub fn pad(&mut self, button: sdl3::gamepad::Button) -> Reply {
        let Some(Dialog::Name { text, caret, .. }) = &mut self.dialog else {
            return Reply::None;
        };
        match crate::pad::name_button(button, text, NAME_LIMIT) {
            Some(crate::pad::Naming::Submit) => {
                self.dialog_focus = 1;
                self.answer()
            }
            Some(crate::pad::Naming::Cancel) => {
                self.dialog = None;
                Reply::None
            }
            Some(crate::pad::Naming::Edit) | None => {
                *caret = text.chars().count();
                Reply::None
            }
        }
    }

    pub fn key(&mut self, key: Keycode, shift: bool) -> Reply {
        self.cancel();
        if let Some(Dialog::Name { text, caret, .. }) = &mut self.dialog {
            let count = text.chars().count();
            let at =
                |text: &str, n: usize| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
            match key {
                Keycode::Escape => self.dialog = None,
                Keycode::Return | Keycode::KpEnter => {
                    self.dialog_focus = 1;
                    return self.answer();
                }
                Keycode::Backspace if *caret > 0 => {
                    let start = at(text, *caret - 1);
                    text.remove(start);
                    *caret -= 1;
                }
                Keycode::Delete if *caret < count => {
                    let start = at(text, *caret);
                    text.remove(start);
                }
                Keycode::Left => *caret = caret.saturating_sub(1),
                Keycode::Right => *caret = (*caret + 1).min(count),
                Keycode::Home => *caret = 0,
                Keycode::End => *caret = count,
                _ => (),
            }
            return Reply::None;
        }
        if self.dialog.is_some() {
            match key {
                Keycode::Escape => self.dialog = None,
                Keycode::Left => self.dialog_focus = 0,
                Keycode::Right => self.dialog_focus = 1,
                Keycode::Tab | Keycode::Up | Keycode::Down => {
                    self.dialog_focus = 1 - self.dialog_focus;
                }
                Keycode::Return | Keycode::KpEnter | Keycode::Space => return self.answer(),
                _ => (),
            }
            return Reply::None;
        }
        let buttons = self.buttons().len();
        match key {
            Keycode::Escape => return Reply::Back,
            Keycode::Delete if self.slot().is_some() => return self.press(Button::Delete),
            Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                return match self.focus {
                    Focus::Tab(i) => {
                        self.switch(i == 0);
                        Reply::None
                    }
                    Focus::List => self.primary(),
                    Focus::Rename => self.rename(),
                    Focus::Button(i) => self.press(self.buttons()[i]),
                };
            }
            Keycode::Tab => {
                // Tabs, the list, the name and the buttons, in turn.
                let order = |f: Focus| match f {
                    Focus::Tab(_) => 0,
                    Focus::List => 1,
                    Focus::Rename => 2,
                    Focus::Button(_) => 3,
                };
                let mut next = order(self.focus);
                self.focus = loop {
                    next = (next + if shift { 3 } else { 1 }) % 4;
                    match next {
                        0 => break Focus::Tab(usize::from(!self.save_mode)),
                        1 if !self.slots.is_empty() => break Focus::List,
                        2 if self.can_rename() => break Focus::Rename,
                        3 => break Focus::Button(buttons - 1),
                        _ => (),
                    }
                };
            }
            Keycode::Up => match self.focus {
                Focus::List if self.selected == 0 => {
                    self.focus = Focus::Tab(usize::from(!self.save_mode));
                }
                Focus::List => self.selected -= 1,
                Focus::Rename => self.focus = Focus::Tab(1),
                Focus::Button(_) if !self.slots.is_empty() => self.focus = Focus::List,
                Focus::Button(_) => self.focus = Focus::Tab(usize::from(!self.save_mode)),
                Focus::Tab(_) => (),
            },
            Keycode::Down => match self.focus {
                Focus::Tab(_) if !self.slots.is_empty() => self.focus = Focus::List,
                Focus::Tab(_) | Focus::Rename => self.focus = Focus::Button(buttons - 1),
                Focus::List if self.selected + 1 < self.slots.len() => self.selected += 1,
                Focus::List => self.focus = Focus::Button(buttons - 1),
                Focus::Button(_) => (),
            },
            Keycode::PageUp => self.selected = self.selected.saturating_sub(VISIBLE),
            Keycode::PageDown => {
                self.selected = (self.selected + VISIBLE).min(self.slots.len().saturating_sub(1));
            }
            Keycode::Left | Keycode::Right => {
                let right = key == Keycode::Right;
                match self.focus {
                    // The name stands to the right of the list.
                    Focus::Tab(1) | Focus::List if right && self.can_rename() => {
                        self.focus = Focus::Rename;
                    }
                    Focus::Tab(_) => self.focus = Focus::Tab(usize::from(right)),
                    Focus::Rename if !right => self.focus = Focus::List,
                    Focus::Button(i) => {
                        self.focus = Focus::Button(if right {
                            (i + 1).min(buttons - 1)
                        } else {
                            i.saturating_sub(1)
                        });
                    }
                    Focus::List | Focus::Rename => (),
                }
            }
            _ => (),
        }
        if self.focus == Focus::Rename && !self.can_rename() {
            self.focus = Focus::List;
        }
        self.keep_visible();
        Reply::None
    }

    /// The part of the page the saves pass through, and the bar's track.
    fn list(&self) -> Rect {
        let bottom = LIST_TOP + VISIBLE as i32 * ROW - 4;
        Rect::new(LIST_LEFT, LIST_TOP, self.list_right(), bottom)
    }

    fn track(&self) -> Rect {
        let list = self.list();
        Rect::new(list.right + 6, list.top, list.right + 8, list.bottom)
    }

    /// A place of the list, if any of it is in sight.
    fn row_rect(&self, index: usize) -> Option<Rect> {
        let top = LIST_TOP + index as i32 * ROW - self.scroll.offset();
        let rect = Rect::new(LIST_LEFT, top, self.list_right(), top + ROW - 4);
        rect.meets(self.list()).then_some(rect)
    }

    fn dialog_buttons(&self) -> [Rect; 2] {
        let dialog = self.dialog();
        let (top, bottom) = (dialog.top + 120, dialog.top + 150);
        let middle = (dialog.left + dialog.right) / 2;
        [
            Rect::new(dialog.left + 24, top, middle - 6, bottom),
            Rect::new(middle + 6, top, dialog.right - 24, bottom),
        ]
    }

    fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        let within = |r: &Rect| r.contains(x, y);
        if self.dialog.is_some() {
            let answer = self.dialog_buttons().iter().position(within);
            return answer.map(Hit::Answer);
        }
        if self.can_rename() && within(&self.name_rect()) {
            return Some(Hit::Control(Focus::Rename));
        }
        if let Some(i) = TABS.iter().position(within) {
            return Some(Hit::Control(Focus::Tab(i)));
        }
        if self.scroll.near(self.track(), x, y) {
            return Some(Hit::Bar);
        }
        if within(&self.list()) {
            let row =
                (0..self.slots.len()).find(|&i| self.row_rect(i).as_ref().is_some_and(within));
            return row.map(Hit::Row);
        }
        let button = self.button_rects().iter().position(within);
        button.map(|i| Hit::Control(Focus::Button(i)))
    }

    /// What can be pressed of it, for the menus' sounds.
    fn target(&self, hit: Hit) -> Option<Target> {
        let item = match hit {
            Hit::Answer(i) => return Some(Target::new(1, i)),
            Hit::Row(i) => 10 + i,
            Hit::Control(Focus::Tab(0)) if !self.can_save => return None,
            Hit::Control(Focus::Tab(i)) => i,
            Hit::Control(Focus::Rename) => 2,
            Hit::Control(Focus::Button(i)) if !self.enabled(self.buttons()[i]) => return None,
            Hit::Control(Focus::Button(i)) => 3 + i,
            Hit::Bar | Hit::Control(Focus::List) => return None,
        };
        Some(Target::new(0, item))
    }

    pub fn pointed(&self, x: i32, y: i32) -> Option<Target> {
        self.target(self.hit(x, y)?)
    }

    pub fn focused(&self) -> Option<Target> {
        self.target(match self.focus {
            _ if self.dialog.is_some() => Hit::Answer(self.dialog_focus),
            Focus::List if self.slots.is_empty() => return None,
            Focus::List => Hit::Row(self.selected),
            focus => Hit::Control(focus),
        })
    }

    pub fn pointer(&mut self, x: i32, y: i32, click: bool) -> Reply {
        if !click && self.holding() {
            self.drag(y);
            return Reply::None;
        }
        let hit = self.hit(x, y);
        if self.dialog.is_none() {
            self.over_name = hit == Some(Hit::Control(Focus::Rename));
        }
        // The pointer lights the answers and the buttons as it passes.
        match hit {
            Some(Hit::Answer(i)) => self.dialog_focus = i,
            Some(Hit::Control(Focus::Button(i))) => self.focus = Focus::Button(i),
            _ => (),
        }
        match hit.filter(|_| click) {
            Some(Hit::Answer(0)) => self.dialog = None,
            Some(Hit::Answer(_)) => return self.answer(),
            Some(Hit::Row(index)) => {
                self.selected = index;
                self.focus = Focus::List;
                let row = self.row_rect(index);
                self.hold = row.map(|rect| Hold {
                    row: index,
                    from: y,
                    grip: y - rect.top,
                    y,
                    moving: false,
                    pulled: None,
                });
            }
            Some(Hit::Bar) => self.scroll.grab(self.track(), y),
            Some(Hit::Control(focus)) => {
                self.focus = focus;
                match focus {
                    Focus::Rename => return self.rename(),
                    Focus::Tab(i) => self.switch(i == 0),
                    Focus::Button(i) => return self.press(self.buttons()[i]),
                    Focus::List => (),
                }
            }
            None => (),
        }
        Reply::None
    }

    /// The pointer, still pressed, is at `y`.
    fn drag(&mut self, y: i32) {
        self.scroll.drag(self.track(), y);
        let more = self.slots.len() > 1;
        if let Some(hold) = &mut self.hold {
            hold.moving |= more && (y - hold.from).abs() >= LIFT;
            hold.y = y;
        }
        self.over_name = false;
    }

    /// A save of the list, `lifted` while the pointer moves it.
    fn render_row(&self, canvas: &mut Canvas<'_>, index: usize, rect: Rect, lifted: bool) {
        let slot = &self.slots[index];
        let chosen = index == self.selected;
        let focused = chosen && self.focus == Focus::List && self.dialog.is_none();
        canvas.rectangle(
            rect,
            if chosen { ui::ACTIVE_FILL } else { ui::ROW },
            if focused || lifted {
                ui::ACCENT
            } else if chosen {
                ui::ACTIVE
            } else {
                ui::ROW_EDGE_SOFT
            },
        );
        if lifted {
            canvas.lift(rect);
        }
        let name_colour = if chosen { ui::ACTIVE } else { ui::TEXT };
        // The name over the level and what is left of the hour.
        let (left, right) = (rect.left + 8, rect.right - 8);
        let (first, second) = (rect.top + 8, rect.top + 24);
        let room = Some(right - left);
        canvas.small(&slot.name, (left, first), name_colour, Align::Left, room);
        let level = match slot.save {
            Some(save) => format!("Level {}", save.level),
            None => "Unavailable".into(),
        };
        canvas.small(&level, (left, second), ui::ACCENT, Align::Left, None);
        let (note, colour) = if self.current.as_ref() == Some(&slot.path) {
            ("Current".to_string(), ui::ACTIVE)
        } else if let Some(save) = slot.save {
            (format!("{} min", save.minutes_left()), ui::MUTED)
        } else {
            return;
        };
        canvas.small(&note, (right, second), colour, Align::Right, None);
    }

    /// The saves, with the one being moved over the place it would take.
    fn render_list(&self, canvas: &mut Canvas<'_>) {
        canvas.clip(Some(self.list()));
        let moved = self.hold.as_ref().filter(|hold| hold.moving);
        let place = moved.map(|hold| self.place(hold));
        for at in 0..self.slots.len() {
            let Some(rect) = self.row_rect(at) else {
                continue;
            };
            if place == Some(at) {
                canvas.rectangle(rect, ui::PANEL, ui::SELECTED);
            } else {
                self.render_row(canvas, self.shown(at), rect, false);
            }
        }
        if let Some(hold) = moved {
            let top = LIST_TOP + self.held_top(hold) - self.scroll.offset();
            let rect = Rect::new(LIST_LEFT, top, self.list_right(), top + ROW - 4);
            self.render_row(canvas, hold.row, rect, true);
        }
        canvas.clip(None);
        self.scroll.render(canvas, self.track());
    }

    pub fn render(&self, canvas: &mut Canvas<'_>) {
        // The page lays itself out for its width, as the PoP2 port's does,
        // and answers the pointer as it was last drawn.
        self.spread.set(canvas.spread());
        let panel = self.panel();
        let (list_right, preview) = (self.list_right(), self.preview());
        canvas.panel(panel);
        canvas.heading("Saved Games", 36, 20, ui::ACCENT, Align::Left);
        let count = match self.slots.len() {
            1 => "1 save".to_string(),
            n => format!("{n} saves"),
        };
        let at = (panel.right - 20, 22);
        canvas.small(&count, at, ui::MUTED, Align::Right, None);
        for (i, (rect, label)) in TABS.into_iter().zip(["Save", "Load"]).enumerate() {
            let shown = usize::from(!self.save_mode) == i;
            let focused = self.focus == Focus::Tab(i) && self.dialog.is_none();
            let usable = i == 1 || self.can_save;
            canvas.rectangle(
                rect,
                if shown { ui::ACTIVE_FILL } else { ui::ROW },
                if focused {
                    ui::ACCENT
                } else if shown {
                    ui::ACTIVE
                } else {
                    ui::ROW_EDGE
                },
            );
            let colour = if usable { ui::TEXT } else { ui::MUTED };
            canvas.text(
                label,
                rect.left + 12,
                rect.top + 8,
                colour,
                Align::Left,
                None,
            );
        }
        canvas.line((36, RULE_Y), (panel.right - 20, RULE_Y), ui::RULE);
        if self.slots.is_empty() {
            let at = ((LIST_LEFT + list_right) / 2, LIST_TOP + 60);
            canvas.small("No saved games yet", at, ui::MUTED, Align::Centre, None);
        }
        self.render_list(canvas);
        canvas.rectangle(preview, ui::WELL, ui::ROW_EDGE);
        if let Some(slot) = self.slot() {
            if let Some(photo) = &slot.preview {
                let inside = Rect::new(
                    preview.left + 1,
                    preview.top + 1,
                    preview.right - 1,
                    preview.bottom - 1,
                );
                canvas.photo(inside, photo);
            }
            if self.beside() {
                self.render_details_beside(canvas, slot);
            } else {
                self.render_details_below(canvas, slot);
            }
        }
        if !self.status.is_empty() {
            let colour = if self.error { ui::ERROR } else { ui::ACCENT };
            let at = (LIST_LEFT, LIST_TOP + VISIBLE as i32 * ROW + 6);
            let room = Some(list_right - LIST_LEFT);
            canvas.small(&self.status, at, colour, Align::Left, room);
        }
        for (i, (rect, &button)) in self.button_rects().iter().zip(self.buttons()).enumerate() {
            let focused = self.focus == Focus::Button(i) && self.dialog.is_none();
            let label = if button == Button::Back {
                self.back
            } else {
                Self::label(button)
            };
            canvas.button(*rect, label, focused);
            if !self.enabled(button) {
                let (x, y) = rect.middle();
                canvas.rectangle(*rect, ui::ROW, ui::ROW_EDGE_SOFT);
                canvas.text_middle(label, x, y, ui::MUTED, rect.width() - 12);
            }
        }
        self.render_name(canvas);
        if let Some(dialog) = &self.dialog {
            self.render_dialog(canvas, dialog);
        }
    }

    /// Under the name, in line with it, as on the PoP2 port's classic page.
    fn render_details_below(&self, canvas: &mut Canvas<'_>, slot: &Slot) {
        let name = self.name_rect();
        let (left, right) = (name.left + NAME_INDENT, name.right);
        let first = name.bottom + 3;
        let second = first + DETAIL_LINE;
        canvas.small(&slot.date, (right, first), ui::MUTED, Align::Right, None);
        let Some(save) = slot.save else {
            let at = (left, first);
            canvas.small("Save unavailable", at, ui::ERROR, Align::Left, None);
            return;
        };
        let minutes = format!("{} minutes left", save.minutes_left());
        let life = format!("Life {}", save.hp);
        canvas.small(resume(save), (left, first), ui::MUTED, Align::Left, None);
        canvas.small(&minutes, (left, second), ui::MUTED, Align::Left, None);
        canvas.small(&life, (right, second), ui::MUTED, Align::Right, None);
    }

    /// Beside the preview, as on the PoP2 port's wide page: one detail on
    /// each line, the last level with the preview's foot, clear of the name
    /// and of the Rename tip under it, so that pointing moves nothing.
    fn render_details_beside(&self, canvas: &mut Canvas<'_>, slot: &Slot) {
        let name = self.name_rect();
        let (left, room) = (name.left, name.width());
        let mut lines: Vec<(String, Rgb)> = Vec::new();
        match slot.save {
            Some(save) => lines.push((resume(save).into(), ui::MUTED)),
            None => lines.push(("Save unavailable".into(), ui::ERROR)),
        }
        // A date too long for the column gives its time a line of its own.
        if canvas.small_width(&slot.date) <= room {
            lines.push((slot.date.clone(), ui::MUTED));
        } else {
            for part in slot.date.splitn(2, "  ") {
                lines.push((part.trim().to_string(), ui::MUTED));
            }
        }
        if let Some(save) = slot.save {
            lines.push((format!("{} minutes left", save.minutes_left()), ui::MUTED));
            lines.push((format!("Life {}", save.hp), ui::MUTED));
        }
        let last = self.preview().bottom - 6;
        let below_tip = name.bottom + 2 + 17 + 6;
        let top = (last - (lines.len() as i32 - 1) * DETAIL_LINE_BESIDE).max(below_tip);
        for (i, (line, colour)) in lines.iter().enumerate() {
            let at = (left, top + i as i32 * DETAIL_LINE_BESIDE);
            canvas.small(line, at, *colour, Align::Left, Some(room));
        }
    }

    /// The chosen save's full name, on two lines when it is long, with the
    /// quill that renames it, as the PoP2 port shows them: lit while
    /// chosen, and while the pointer is on it a tip says what a click does.
    /// Drawn last, so the tip stays over the preview.
    fn render_name(&self, canvas: &mut Canvas<'_>) {
        let Some(slot) = self.slot() else {
            return;
        };
        let usable = self.can_rename();
        let modal = self.dialog.is_some();
        let name = self.name_rect();
        let left = if usable || !self.beside() {
            name.left + NAME_INDENT
        } else {
            name.left
        };
        let room = name.right - left;
        let lines = name_lines(canvas, &slot.name, room);
        let lit = usable && !modal && self.focus == Focus::Rename;
        if lit {
            canvas.fill(name, ui::ACTIVE_FIELD);
        }
        let middle = (name.top + name.bottom + 1) as f32 / 2.0;
        if usable && let Some(quill) = rename_quill() {
            let height = quill.height_at(quill_width(&quill) as f32);
            let top = (middle - height / 2.0).round() as i32;
            canvas.cut_out(name.left + 2, top, quill_width(&quill), &quill);
        }
        let colour = if lit { ui::ACTIVE } else { ui::ACCENT };
        // Level with the middle of the quill, one line or two.
        let height = 7 + (lines.len() as i32 - 1) * NAME_LINE;
        let top = (middle - height as f32 / 2.0).round() as i32;
        for (i, line) in lines.iter().enumerate() {
            let at = (left, top + i as i32 * NAME_LINE);
            if lit {
                canvas.small_underlined(line, at, colour, room);
            } else {
                canvas.small(line, at, colour, Align::Left, Some(room));
            }
        }
        if usable && self.over_name && !modal {
            let width = canvas.small_width(RENAME_TIP) + 16;
            let top = if self.beside() {
                name.bottom + 2
            } else {
                name.top - 19
            };
            let tip = Rect::new(name.right - width, top, name.right, top + 17);
            canvas.fill(tip, ui::SELECTED);
            canvas.lift(tip);
            canvas.small_middle(RENAME_TIP, tip.middle(), ui::TEXT, width);
        }
    }

    fn render_dialog(&self, canvas: &mut Canvas<'_>, dialog: &Dialog) {
        let (dialog_rect, field) = (self.dialog(), self.field());
        canvas.dim(140);
        let bounds = canvas.panel(dialog_rect);
        let middle = (dialog_rect.left + dialog_rect.right) / 2;
        let name = self.slot().map_or("", |s| s.name.as_str());
        let (title, action) = match dialog {
            Dialog::Name { rename: false, .. } => ("New save", "Save"),
            Dialog::Name { rename: true, .. } => ("Rename save", "Rename"),
            Dialog::Delete => ("Delete save?", "Delete"),
            Dialog::Overwrite => ("Overwrite save?", "Overwrite"),
        };
        canvas.heading(
            title,
            middle,
            dialog_rect.top + 20,
            ui::ACCENT,
            Align::Centre,
        );
        match dialog {
            Dialog::Name { text, caret, .. } => {
                canvas.rectangle(field, ui::ACTIVE_FIELD, ui::ACCENT);
                let x = field.left + 10;
                let y = field.top + 8;
                // A name wider than the field scrolls to keep the caret in
                // sight; its letters are never squeezed.
                let room = field.width() - 20;
                let chars: Vec<char> = text.chars().collect();
                let span = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
                let caret = (*caret).min(chars.len());
                let mut start = 0;
                while start < caret && canvas.text_width(&span(start, caret)) > room {
                    start += 1;
                }
                let mut end = chars.len();
                while end > caret && canvas.text_width(&span(start, end)) > room {
                    end -= 1;
                }
                canvas.text(&span(start, end), x, y, ui::TEXT, Align::Left, None);
                let cursor = x + canvas.text_width(&span(start, caret));
                canvas.line(
                    (cursor, field.top + 5),
                    (cursor, field.bottom - 5),
                    ui::ACCENT,
                );
                canvas.text(
                    "Type a name, then press Enter",
                    middle,
                    dialog_rect.top + 96,
                    ui::MUTED,
                    Align::Centre,
                    Some(352),
                );
            }
            Dialog::Delete | Dialog::Overwrite => {
                canvas.text(
                    name,
                    middle,
                    dialog_rect.top + 57,
                    ui::TEXT,
                    Align::Centre,
                    Some(352),
                );
                let warning = if matches!(dialog, Dialog::Delete) {
                    "This cannot be undone."
                } else {
                    "It will hold this game instead."
                };
                canvas.text(
                    warning,
                    middle,
                    dialog_rect.top + 79,
                    ui::MUTED,
                    Align::Centre,
                    Some(352),
                );
            }
        }
        for (i, (rect, label)) in self
            .dialog_buttons()
            .into_iter()
            .zip(["Cancel", action])
            .enumerate()
        {
            canvas.button(rect, label, i == self.dialog_focus);
        }
        canvas.lift(bounds);
    }
}

/// Where a save resumes, as its details say.
fn resume(save: SaveGame) -> &'static str {
    if save.checkpoint {
        "Checkpoint"
    } else {
        "Level start"
    }
}

/// The PoP2 port's rename quill, as it draws it from its own file.
static QUILL_PNG: &[u8] = include_bytes!("../icons/save_quill.png");

/// The quill as the PoP2 port takes it from its file, or None if it could
/// not be read.
fn rename_quill() -> Option<Photo> {
    thread_local! {
        static QUILL: Option<Photo> = load_quill();
    }
    QUILL.with(Clone::clone)
}

fn load_quill() -> Option<Photo> {
    use sdl3::{iostream::IOStream, pixels::PixelFormat, surface::Surface};
    let mut stream = IOStream::from_bytes(QUILL_PNG).ok()?;
    let surface = Surface::load_png_io(&mut stream)
        .ok()?
        .convert_format(PixelFormat::RGBA32)
        .ok()?;
    let (width, height) = (surface.width() as usize, surface.height() as usize);
    let pitch = surface.pitch() as usize;
    let rgba: Vec<u8> = surface.with_lock(|pixels| {
        pixels
            .chunks(pitch)
            .take(height)
            .flat_map(|row| &row[..width * 4])
            .copied()
            .collect()
    });
    Photo::cut_out(width, height, &rgba)
}

/// The quill fits 16 by 20, as in the PoP2 port.
fn quill_width(quill: &Photo) -> i32 {
    (16.0f32)
        .min(20.0 * quill.width as f32 / quill.height as f32)
        .round() as i32
}

/// A save's name as lines `room` wide: one, or for a name too long for
/// it two, broken where the two come out most alike, at a space if there
/// is one, as the PoP2 port breaks it.
fn name_lines(canvas: &Canvas<'_>, name: &str, room: i32) -> Vec<String> {
    if canvas.small_width(name) <= room {
        return vec![name.to_string()];
    }
    let breaks: Vec<usize> = name.char_indices().skip(1).map(|(i, _)| i).collect();
    let spaces: Vec<usize> = breaks
        .iter()
        .copied()
        .filter(|&i| name[i..].starts_with(char::is_whitespace))
        .collect();
    let candidates = if spaces.is_empty() { breaks } else { spaces };
    let split = |i: usize| (name[..i].trim_end(), name[i..].trim_start());
    let Some(best) = candidates.into_iter().min_by_key(|&i| {
        let (a, b) = split(i);
        canvas.text_width(a).max(canvas.text_width(b))
    }) else {
        return vec![name.to_string()];
    };
    let (a, b) = split(best);
    vec![a.to_string(), b.to_string()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_names_become_file_names_every_system_takes() {
        assert_eq!(file_name("Level 3"), "Level 3");
        assert_eq!(file_name("a/b:c?"), "a b c");
        assert_eq!(file_name("  Tower...  "), "Tower");
        assert_eq!(file_name("CON"), "Prince CON");
        assert_eq!(file_name("com1.txt"), "Prince com1.txt");
        assert_eq!(file_name("???"), "Prince");
    }

    #[test]
    fn a_new_save_takes_the_next_free_number() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(new_save(dir.path(), "Level 3"), dir.path().join("Level 3"));
        std::fs::write(dir.path().join("Level 3"), [0; 16]).unwrap();
        std::fs::write(dir.path().join("Level 3 2"), [0; 16]).unwrap();
        assert_eq!(
            new_path(dir.path(), "level 3"),
            dir.path().join("level 3 3")
        );
    }

    #[test]
    fn a_renamed_save_keeps_its_game_and_date_and_takes_a_free_name() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let bytes: Vec<u8> = (0..16).collect();
        std::fs::write(folder.join("Level 3"), &bytes).unwrap();
        std::fs::write(folder.join("Tower"), [0; 16]).unwrap();
        let date = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
        let before = date(&folder.join("Level 3"));
        // The same name leaves the file alone; another case is its own.
        assert_eq!(
            rename(&folder.join("Level 3"), " Level 3 ").unwrap(),
            folder.join("Level 3")
        );
        let lower = rename(&folder.join("Level 3"), "level 3").unwrap();
        assert_eq!(lower.file_name().unwrap(), "level 3");
        // A name another save has gets the next number.
        let moved = rename(&lower, "tower").unwrap();
        assert_eq!(moved, folder.join("tower 2"));
        assert_eq!(std::fs::read(&moved).unwrap(), bytes);
        assert_eq!(date(&moved), before);
        assert!(!lower.exists() && folder.join("Tower").exists());
    }

    fn browser(slots: usize, save_mode: bool) -> SaveBrowser {
        let slots = (0..slots)
            .map(|i| Slot {
                path: PathBuf::from(format!("s{i}")),
                name: format!("Save {i}"),
                save: (i > 0).then_some(SaveGame {
                    level: 2,
                    hp: 3,
                    checkpoint: false,
                    kills: 0,
                    deaths: 0,
                    remaining: 0,
                }),
                date: String::new(),
                modified: UNIX_EPOCH,
                preview: None,
            })
            .collect();
        SaveBrowser::new(save_mode, true, slots, None, "Level 2".into(), true)
    }

    #[test]
    fn only_what_can_be_pressed_is_a_target() {
        let mut page = browser(2, false);
        // The first save cannot be read: it is chosen, not loaded or renamed.
        assert_eq!(page.focused(), Some(Target::new(0, 10)));
        let at = |page: &SaveBrowser, rect: Rect| {
            let (x, y) = rect.middle();
            page.pointed(x, y)
        };
        let load = page.button_rects()[2];
        assert_eq!(at(&page, load), None);
        assert_eq!(at(&page, page.name_rect()), None);
        page.key(Keycode::Down, false);
        assert_eq!(page.focused(), Some(Target::new(0, 11)));
        assert_eq!(at(&page, page.row_rect(1).unwrap()), page.focused());
        assert!(at(&page, load).is_some() && at(&page, page.name_rect()).is_some());
        assert_eq!(at(&page, TABS[0]), Some(Target::new(0, 0)));
        page.can_save = false;
        assert_eq!(at(&page, TABS[0]), None);
        // A question takes the pointer and the keys to itself.
        page.key(Keycode::Delete, false);
        assert_eq!(page.focused(), Some(Target::new(1, page.dialog_focus)));
        assert_eq!(at(&page, page.dialog_buttons()[0]), Some(Target::new(1, 0)));
        assert_eq!(at(&page, TABS[1]), None);
        // An empty list leaves the buttons that work without a save.
        let page = browser(0, true);
        let found = page.button_rects().into_iter().map(|rect| at(&page, rect));
        let found: Vec<bool> = found.map(|target| target.is_some()).collect();
        assert_eq!(found, [true, false, false, true]);
    }

    #[test]
    fn the_quill_is_the_pop2_ports_own_cut_out() {
        let quill = rename_quill().expect("the quill reads");
        // As the PoP2 port takes it: half-clear pixels cut, the border gone,
        // fitted to 16 by 20.
        assert_eq!((quill.width, quill.height), (735, 846));
        assert_eq!(quill_width(&quill), 16);
        assert_eq!(quill.height_at(16.0).round(), 18.0);
    }

    #[test]
    fn a_long_name_takes_two_lines_and_the_tip_stays_whole_over_the_preview() {
        let font = pop1mac::lettering::ours();
        let mut pixels = vec![0; WIDTH * pop1mac::screen::HEIGHT * 3];
        let mut canvas = Canvas::new(&mut pixels, &font, &font);
        let mut page = browser(2, false);
        let name = page.name_rect();
        assert_eq!(name.right, 603);
        let room = name.width() - NAME_INDENT;
        // The longest name the page lets a player type takes one line.
        let typed = "W".repeat(NAME_LIMIT);
        assert_eq!(name_lines(&canvas, &typed, room), [typed]);
        let long = "The long climb to the vizier's tower at dawn, before the hour is out";
        let lines = name_lines(&canvas, long, room);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|line| canvas.small_width(line) <= room));
        page.slots[1].name = long.into();
        page.slots[1].preview = Some(Photo::new(4, 2, vec![90; 24]));
        page.selected = 1;
        page.pointer(name.left + 60, name.top + 5, false);
        assert!(page.over_name);
        page.render(&mut canvas);
        let overlays = canvas.take_overlays();
        // The preview's picture fills its frame, which ends on the margin.
        let photo = overlays
            .iter()
            .position(|o| o.photo().is_some_and(|p| p.mask.is_none()))
            .unwrap();
        assert_eq!(overlays[photo].rect.top, PREVIEW.top + 1);
        assert_eq!(overlays[photo].rect.right, 602);
        // The tip goes over it, over the preview's foot, and its words last.
        let (words, tip) = (&overlays[overlays.len() - 1], &overlays[overlays.len() - 2]);
        assert!(tip.lifted() && overlays.len() - 2 > photo);
        assert!(tip.rect.bottom < PREVIEW.bottom && tip.rect.right == name.right);
        assert!(words.rect.left > tip.rect.left && words.rect.right < tip.rect.right);
        // Nothing under the preview reaches the buttons or crosses another
        // line: two of the name's and two of details.
        let foot = page.button_rects()[0].top;
        let mut below: Vec<f32> = overlays
            .iter()
            .filter_map(|o| match &o.layer {
                crate::overlay::Layer::Words(words) => Some((o.rect.left, words.y)),
                _ => None,
            })
            .filter(|&(x, y)| x >= name.left && y > name.top as f32 && y < foot as f32)
            .map(|(_, y)| y)
            .collect();
        below.sort_by(f32::total_cmp);
        below.dedup();
        assert_eq!(below.len(), 4, "{below:?}");
        assert!(below.windows(2).all(|pair| pair[1] - pair[0] >= 10.0));
        assert!(below[3] + 7.0 < foot as f32 - 4.0);
    }

    #[test]
    fn a_wide_page_puts_the_name_beside_the_preview_and_grows_the_list_after() {
        let font = pop1mac::lettering::ours();
        let page = |units: usize| {
            let (spread, shift) = ui::wide_layout(units as i32, WIDE_LIMIT);
            let mut pixels = vec![0; units * pop1mac::screen::HEIGHT * 3];
            let mut canvas = Canvas::wide(
                &mut pixels,
                units,
                shift,
                WIDTH as i32 + spread,
                &font,
                &font,
            );
            let mut browser = browser(2, true);
            browser.slots[0].preview = Some(Photo::new(4, 2, vec![90; 24]));
            browser.render(&mut canvas);
            let overlays = canvas.take_overlays();
            (browser, shift, overlays)
        };
        let photo = |overlays: &[crate::overlay::Overlay]| {
            overlays
                .iter()
                .find(|o| o.photo().is_some_and(|p| p.mask.is_none()))
                .unwrap()
                .rect
        };
        // Short of 16:9 the list takes the room and the name stays below.
        let (wide, _, _) = page(680);
        assert_eq!((wide.beside(), wide.spread.get()), (false, 40));
        assert_eq!(wide.list_right(), LIST_RIGHT + 40);
        assert_eq!(wide.preview(), PREVIEW.moved(40));
        // 16:9: the name and details stand beside the preview.
        let (wide, shift, overlays) = page(711);
        assert_eq!((wide.spread.get(), shift), (71, 0));
        assert!(wide.beside());
        let (preview, name) = (wide.preview(), wide.name_rect());
        assert_eq!(preview.width(), PREVIEW.width() - PREVIEW_GIVES);
        assert_eq!((name.left, name.top), (preview.right + 10, LIST_TOP));
        assert_eq!(name.right, 603 + 71);
        assert!(name.width() >= 120, "{}", name.width());
        assert_eq!(photo(&overlays).left, preview.left + 1);
        assert_eq!(wide.button_rects().last().unwrap().right, 603 + 71);
        // 21:9: the page stops growing and stands in the middle, with the
        // preview at its full size.
        let (wide, shift, overlays) = page(955);
        assert_eq!(
            (wide.spread.get(), shift),
            (WIDE_LIMIT, (315 - WIDE_LIMIT) / 2)
        );
        let preview = wide.preview();
        assert_eq!(preview.width(), PREVIEW.width());
        assert_eq!(preview.bottom, PREVIEW.bottom);
        assert!(wide.list_right() > LIST_RIGHT && wide.name_rect().width() > 180);
        // Photos are placed in the window's picture, past the page's margin.
        assert_eq!(photo(&overlays).left, preview.left + 1 + shift);
        // Dialogs stay in the middle of the page.
        assert_eq!(wide.dialog().middle().0, (WIDTH as i32 + WIDE_LIMIT) / 2);
    }

    #[test]
    fn enter_on_a_save_asks_before_overwriting_and_names_a_new_one() {
        let mut page = browser(3, true);
        page.key(Keycode::Down, false);
        assert!(matches!(page.key(Keycode::Return, false), Reply::None));
        assert!(matches!(page.dialog, Some(Dialog::Overwrite)));
        match page.key(Keycode::Return, false) {
            Reply::Command(Command::Overwrite(path)) => assert_eq!(path, PathBuf::from("s1")),
            _ => panic!("expected an overwrite"),
        }
        page.focus = Focus::Button(3);
        page.key(Keycode::Return, false);
        assert!(page.typing());
        page.key(Keycode::Backspace, false);
        page.text("3!");
        match page.key(Keycode::Return, false) {
            Reply::Command(Command::SaveNew(name)) => assert_eq!(name, "Level 3!"),
            _ => panic!("expected a new save"),
        }
    }

    #[test]
    fn the_quill_renames_the_chosen_save_by_keyboard_pointer_or_pad() {
        use sdl3::gamepad::Button as Pad;
        let mut page = browser(3, false);
        // A save that cannot be read cannot be renamed.
        page.key(Keycode::Right, false);
        assert_eq!(page.focus, Focus::List);
        page.key(Keycode::Down, false);
        page.key(Keycode::Right, false);
        assert_eq!(page.focus, Focus::Rename);
        page.key(Keycode::Return, false);
        assert!(page.typing());
        // The same name changes nothing.
        assert!(matches!(page.key(Keycode::Return, false), Reply::None));
        assert!(page.dialog.is_none());
        let name = page.name_rect();
        page.pointer(name.left + 40, name.top + 10, true);
        page.text(" B");
        match page.key(Keycode::Return, false) {
            Reply::Command(Command::Rename(path, name)) => {
                assert_eq!((path, name.as_str()), (PathBuf::from("s1"), "Save 1 B"));
            }
            _ => panic!("expected a rename"),
        }
        // The D-pad writes letters at the end; A confirms, B cancels.
        page.key(Keycode::Return, false);
        page.pad(Pad::DPadRight);
        page.pad(Pad::DPadUp);
        page.pad(Pad::DPadUp);
        match page.pad(Pad::South) {
            Reply::Command(Command::Rename(_, name)) => assert_eq!(name, "Save 1C"),
            _ => panic!("expected a rename"),
        }
        page.key(Keycode::Return, false);
        page.pad(Pad::East);
        assert!(!page.typing());
        page.key(Keycode::Left, false);
        assert_eq!(page.focus, Focus::List);
    }

    #[test]
    fn renaming_the_current_save_keeps_it_current() {
        let mut page = browser(3, true);
        page.current = Some(PathBuf::from("s1"));
        let mut slots = browser(3, true).slots;
        slots[1].path = PathBuf::from("renamed");
        page.renamed(slots, Path::new("s1"), Path::new("renamed"));
        assert_eq!(page.current, Some(PathBuf::from("renamed")));
        assert_eq!(page.selected, 1);
        let slots = browser(3, true).slots;
        page.renamed(slots, Path::new("s2"), Path::new("s2"));
        assert_eq!(page.current, Some(PathBuf::from("renamed")));
    }

    #[test]
    fn the_list_scrolls_to_keep_the_chosen_save_in_sight() {
        let mut page = browser(9, false);
        for _ in 0..7 {
            page.key(Keycode::Down, false);
        }
        // It glides there, and only then is the save whole in the list.
        assert_eq!((page.selected, page.scroll.target()), (7, 3 * ROW));
        assert!(page.moving() && page.scroll.offset() == 0);
        page.scroll.settle();
        assert_eq!(page.row_rect(7).unwrap().bottom, page.list().bottom);
        page.key(Keycode::PageUp, false);
        assert_eq!((page.selected, page.scroll.target()), (2, 2 * ROW));
        // Half a notch of a trackpad goes half a save.
        page.scroll.settle();
        page.wheel(-0.5);
        assert_eq!(page.scroll.target(), 2 * ROW + ROW / 2);
        // The bar answers just beside the list, and silently.
        let (x, y) = (page.track().left - 2, page.track().bottom - 3);
        assert_eq!(page.pointed(x, y), None);
        page.pointer(x, y, true);
        page.pointer(0, 1000, false);
        assert_eq!((page.scroll.offset(), page.selected), (4 * ROW, 2));
        page.release(0, 1000, false);
        assert!(!page.holding());
        assert!(matches!(page.key(Keycode::Escape, false), Reply::Back));
    }

    #[test]
    fn two_clicks_on_a_save_load_it_and_one_only_chooses_it() {
        let mut page = browser(4, false);
        let click = |page: &mut SaveBrowser, row: usize, double: bool| {
            let (x, y) = page.row_rect(row).unwrap().middle();
            assert!(matches!(page.pointer(x, y, true), Reply::None));
            // A hand that shakes a little still clicks.
            page.pointer(x, y + LIFT - 1, false);
            matches!(page.release(x, y, double), Reply::Command(Command::Load(_)))
        };
        assert!(!click(&mut page, 1, false) && page.selected == 1);
        assert!(!click(&mut page, 1, false), "two slow clicks");
        assert!(click(&mut page, 1, true));
        // The second click has to be on the same save.
        assert!(!click(&mut page, 2, false) && !click(&mut page, 3, true));
        // The first save here cannot be read.
        assert!(!click(&mut page, 0, false) && !click(&mut page, 0, true));
        let mut page = browser(4, true);
        assert!(!click(&mut page, 1, false) && !click(&mut page, 1, true));
    }

    fn names(page: &SaveBrowser) -> Vec<&str> {
        page.slots.iter().map(|slot| &slot.name[5..]).collect()
    }

    #[test]
    fn a_save_follows_the_pointer_to_its_new_place() {
        let mut page = browser(9, false);
        let (x, y) = page.row_rect(1).unwrap().middle();
        page.pointer(x, y, true);
        page.pointer(x, y + 2 * ROW + 5, false);
        // The others close up around the place it would take.
        let shown: Vec<usize> = (0..5).map(|at| page.shown(at)).collect();
        assert_eq!(shown, [0, 2, 3, 1, 4]);
        assert_eq!(names(&page)[1], "1", "nothing moves before it is let go");
        let font = pop1mac::lettering::ours();
        let mut pixels = vec![0; WIDTH * pop1mac::screen::HEIGHT * 3];
        page.render(&mut Canvas::new(&mut pixels, &font, &font));
        let Reply::Command(Command::Arrange(order)) = page.release(x, y + 2 * ROW, false) else {
            panic!("the order is kept");
        };
        assert_eq!(order[..4], ["Save 0", "Save 2", "Save 3", "Save 1"]);
        assert_eq!((names(&page)[3], page.selected), ("1", 3));
        // Let go where it was, or after a key, nothing changes.
        page.pointer(x, y, true);
        page.pointer(x, y + 10, false);
        assert!(matches!(page.release(x, y, false), Reply::None));
        page.pointer(x, y, true);
        page.pointer(x, y + 2 * ROW, false);
        page.key(Keycode::Down, false);
        assert!(!page.holding() && matches!(page.release(x, y, false), Reply::None));
        assert_eq!(names(&page), ["0", "2", "3", "1", "4", "5", "6", "7", "8"]);
    }

    #[test]
    fn a_save_held_at_the_lists_foot_scrolls_it_to_the_end() {
        let mut page = browser(9, false);
        let (x, y) = page.row_rect(0).unwrap().middle();
        page.pointer(x, y, true);
        page.pointer(x, 1000, false);
        let start = Instant::now();
        let tick = std::time::Duration::from_millis(16);
        for frame in 0..30 {
            assert!(page.animate(start + tick * frame));
        }
        let halfway = page.scroll.offset();
        assert!((100..140).contains(&halfway), "{halfway}");
        for frame in 30..120 {
            page.animate(start + tick * frame);
        }
        assert_eq!(page.scroll.offset(), 4 * ROW);
        page.release(x, 1000, false);
        assert_eq!((names(&page)[8], page.selected), ("0", 8));
    }

    #[test]
    fn ctrl_with_the_arrows_moves_the_chosen_save() {
        let mut page = browser(3, true);
        assert!(matches!(page.nudge(false), Reply::None));
        let moved = page.nudge(true);
        assert!(matches!(moved, Reply::Command(Command::Arrange(_))));
        assert_eq!((names(&page), page.selected), (vec!["1", "0", "2"], 1));
        page.nudge(true);
        assert!(matches!(page.nudge(true), Reply::None));
        assert_eq!((names(&page), page.selected), (vec!["1", "2", "0"], 2));
        // A question waits for its answer first.
        page.key(Keycode::Delete, false);
        assert!(matches!(page.nudge(false), Reply::None));
    }

    #[test]
    fn the_order_outlives_a_new_name_and_new_saves_start_at_the_top() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let kept = ["Tower", "Gate", "Cell"].map(String::from);
        for name in &kept {
            std::fs::write(folder.join(name), [0; 16]).unwrap();
        }
        assert!(read_order(folder).is_empty());
        write_order(folder, &kept).unwrap();
        rename(&folder.join("Gate"), "Garden").unwrap();
        assert_eq!(read_order(folder), ["Tower", "Garden", "Cell"]);
        // A name given up earlier does not give a new save its old place.
        std::fs::remove_file(folder.join("Tower")).unwrap();
        assert_eq!(new_save(folder, "Tower"), folder.join("Tower"));
        assert_eq!(read_order(folder), ["Garden", "Cell"]);
        // A damaged file loses the arrangement alone.
        std::fs::write(folder.join(ORDER), [0xff, 0xfe, 0]).unwrap();
        assert_eq!(read_order(folder).len(), 1);
    }
}
