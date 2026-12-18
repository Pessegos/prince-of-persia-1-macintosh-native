//! Saved games in a folder beside the import, and the page that lists them
//! as the PoP2 port's does. The files are the Mac's own 16-byte saves,
//! named after the save, so they still open in the original game.
use crate::{
    menu::Command,
    ui::{self, Align, Canvas, Photo, Rect, Rgb},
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
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const FOLDER: &str = "Saves";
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

/// Every save in the folder, the newest first. A file that is not a saved
/// game is left out; one that cannot be read is listed as unavailable.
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
    slots.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    slots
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
pub fn new_path(folder: &Path, name: &str) -> PathBuf {
    free_path(folder, name, None)
}

/// A path for `name` that no file in the folder takes, apart from `own`.
fn free_path(folder: &Path, name: &str, own: Option<&std::ffi::OsStr>) -> PathBuf {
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
    /// The chosen save's name beside the tabs, with its quill.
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
const TABS: [Rect; 2] = [Rect::new(36, 44, 166, 72), Rect::new(176, 44, 306, 72)];
const LIST_LEFT: i32 = 36;
const LIST_RIGHT: i32 = 276;
const LIST_TOP: i32 = 94;
const ROW: i32 = 42;
const VISIBLE: usize = 5;
const PREVIEW: Rect = Rect::new(
    292,
    LIST_TOP,
    292 + PREVIEW_WIDTH as i32 + 1,
    LIST_TOP + PREVIEW_HEIGHT as i32 + 1,
);
/// The chosen save's full name and the quill that renames it, beside the
/// tabs and over the preview.
const NAME: Rect = Rect::new(318, 44, 603, 72);
/// How far down a long name's second line is.
const NAME_LINE: i32 = 14;
const RENAME_TIP: &str = "Rename save";
/// How much wider than the classic page the wide page grows, as the PoP2
/// port's saves page grows up to about 2:1: here a little further, so that
/// the name beside the preview has room for its lettering.
pub const WIDE_LIMIT: i32 = 220;
/// From how much wider (a 2:1 window) the name and details go beside the
/// preview, as on the PoP2 port's wide page; a narrower wide page gives the
/// list and the name its room instead.
const BESIDE_FROM: i32 = 160;
/// Rows between the details beside the preview.
const DETAIL_LINE: i32 = 18;
const DIALOG: Rect = Rect::centred(400, 166);
const FIELD: Rect = Rect::new(
    DIALOG.left + 24,
    DIALOG.top + 54,
    DIALOG.right - 24,
    DIALOG.top + 84,
);

pub struct SaveBrowser {
    save_mode: bool,
    can_save: bool,
    slots: Vec<Slot>,
    selected: usize,
    scroll: usize,
    focus: Focus,
    /// The pointer rests on the name, which shows how to rename it.
    over_name: bool,
    /// The lines the chosen save's name took when last drawn.
    name_rows: Cell<usize>,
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
            scroll: 0,
            focus: Focus::List,
            over_name: false,
            name_rows: Cell::new(1),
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
        browser
    }

    /// The list read again after a change, keeping `select` chosen.
    pub fn refresh(&mut self, slots: Vec<Slot>, select: Option<&Path>, status: &str, error: bool) {
        let previous = self.selected;
        self.slots = slots;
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
        let (top, bottom) = (PANEL.bottom - 42, PANEL.bottom - 12);
        // A wide page keeps the buttons' sizes and moves the actions to its
        // right edge.
        let spread = self.spread.get();
        let mut rects = vec![
            Rect::new(36, top, 148, bottom),
            Rect::new(158, top, 270, bottom),
        ];
        if self.save_mode {
            rects.push(Rect::new(330, top, 466, bottom).moved(spread));
        }
        rects.push(Rect::new(476, top, 603, bottom).moved(spread));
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

    /// How much wider than the classic list the list is: all of a wide
    /// page's extra room, until the name goes beside the preview.
    fn list_growth(&self) -> i32 {
        if self.beside() { 0 } else { self.spread.get() }
    }

    fn list_right(&self) -> i32 {
        LIST_RIGHT + self.list_growth()
    }

    fn preview(&self) -> Rect {
        PREVIEW.moved(self.list_growth())
    }

    /// The chosen save's name with its quill: beside the tabs, as wide as
    /// the page allows, or at the top of the column beside the preview.
    fn name_rect(&self) -> Rect {
        let right = NAME.right + self.spread.get();
        if self.beside() {
            let left = self.preview().right + 10;
            Rect::new(left, LIST_TOP, right, LIST_TOP + NAME.bottom - NAME.top)
        } else {
            Rect::new(NAME.left, NAME.top, right, NAME.bottom)
        }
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
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + VISIBLE {
            self.scroll = self.selected + 1 - VISIBLE;
        }
        let most = self.slots.len().saturating_sub(VISIBLE);
        self.scroll = self.scroll.min(most);
    }

    pub fn wheel(&mut self, steps: i32) {
        let most = self.slots.len().saturating_sub(VISIBLE) as i32;
        self.scroll = (self.scroll as i32 - steps).clamp(0, most) as usize;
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
                Focus::Tab(_) | Focus::Rename if !self.slots.is_empty() => {
                    self.focus = Focus::List;
                }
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
                    // The name stands to the right of the tabs and the list.
                    Focus::Tab(1) | Focus::List if right && self.can_rename() => {
                        self.focus = Focus::Rename;
                    }
                    Focus::Tab(_) => self.focus = Focus::Tab(usize::from(right)),
                    Focus::Rename if !right => self.focus = Focus::Tab(1),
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

    fn row_rect(&self, index: usize) -> Option<Rect> {
        let shown = index.checked_sub(self.scroll).filter(|&i| i < VISIBLE)?;
        let top = LIST_TOP + shown as i32 * ROW;
        Some(Rect::new(LIST_LEFT, top, self.list_right(), top + ROW - 4))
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

    pub fn pointer(&mut self, x: i32, y: i32, click: bool) -> Reply {
        if self.dialog.is_some() {
            if let Some(i) = self.dialog_buttons().iter().position(|r| r.contains(x, y)) {
                self.dialog_focus = i;
                if click {
                    if i == 0 {
                        self.dialog = None;
                        return Reply::None;
                    }
                    return self.answer();
                }
            }
            return Reply::None;
        }
        self.over_name = self.can_rename() && self.name_area().contains(x, y);
        if self.over_name {
            if click {
                self.focus = Focus::Rename;
                return self.rename();
            }
            return Reply::None;
        }
        if let Some(i) = TABS.iter().position(|r| r.contains(x, y)) {
            if click {
                self.focus = Focus::Tab(i);
                self.switch(i == 0);
            }
            return Reply::None;
        }
        if let Some(index) = (self.scroll..self.slots.len())
            .find(|&i| self.row_rect(i).is_some_and(|r| r.contains(x, y)))
        {
            if click {
                let again = self.selected == index && self.focus == Focus::List;
                self.selected = index;
                self.focus = Focus::List;
                if again && !self.save_mode {
                    return self.press(Button::Load);
                }
            }
            return Reply::None;
        }
        if let Some(i) = self.button_rects().iter().position(|r| r.contains(x, y)) {
            self.focus = Focus::Button(i);
            if click {
                return self.press(self.buttons()[i]);
            }
        }
        Reply::None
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
        canvas.text(&count, panel.right - 20, 20, ui::MUTED, Align::Right, None);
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
        canvas.line((36, 83), (panel.right - 20, 83), ui::RULE);
        if self.slots.is_empty() {
            canvas.text(
                "No saved games yet",
                (LIST_LEFT + list_right) / 2,
                LIST_TOP + 60,
                ui::MUTED,
                Align::Centre,
                None,
            );
        }
        for (index, slot) in self.slots.iter().enumerate() {
            let Some(rect) = self.row_rect(index) else {
                continue;
            };
            let chosen = index == self.selected;
            let focused = chosen && self.focus == Focus::List && self.dialog.is_none();
            canvas.rectangle(
                rect,
                if chosen { ui::ACTIVE_FILL } else { ui::ROW },
                if focused {
                    ui::ACCENT
                } else if chosen {
                    ui::ACTIVE
                } else {
                    ui::ROW_EDGE_SOFT
                },
            );
            let name_colour = if chosen { ui::ACTIVE } else { ui::TEXT };
            canvas.text(
                &slot.name,
                rect.left + 10,
                rect.top + 4,
                name_colour,
                Align::Left,
                Some(rect.width() - 20),
            );
            let level = match slot.save {
                Some(save) => format!("Level {}", save.level),
                None => "Unavailable".into(),
            };
            canvas.text(
                &level,
                rect.left + 10,
                rect.top + 21,
                ui::ACCENT,
                Align::Left,
                None,
            );
            if self.current.as_ref() == Some(&slot.path) {
                canvas.text(
                    "Current",
                    rect.right - 10,
                    rect.top + 21,
                    ui::ACTIVE,
                    Align::Right,
                    None,
                );
            } else if let Some(save) = slot.save {
                let left = format!("{} min", save.minutes_left());
                canvas.text(
                    &left,
                    rect.right - 10,
                    rect.top + 21,
                    ui::MUTED,
                    Align::Right,
                    None,
                );
            }
        }
        if self.scroll > 0 {
            canvas.polygon(
                &[
                    (list_right + 4, LIST_TOP + 8),
                    (list_right + 10, LIST_TOP + 8),
                    (list_right + 7, LIST_TOP + 4),
                ],
                ui::ACCENT,
                None,
            );
        }
        if self.scroll + VISIBLE < self.slots.len() {
            let bottom = LIST_TOP + VISIBLE as i32 * ROW - 10;
            canvas.polygon(
                &[
                    (list_right + 4, bottom),
                    (list_right + 10, bottom),
                    (list_right + 7, bottom + 4),
                ],
                ui::ACCENT,
                None,
            );
        }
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
                let y = preview.bottom + 8;
                canvas.text(&slot.date, preview.right, y, ui::MUTED, Align::Right, None);
                if let Some(save) = slot.save {
                    let details =
                        format!("{} minutes left   Life {}", save.minutes_left(), save.hp);
                    canvas.text(resume(save), preview.left, y, ui::MUTED, Align::Left, None);
                    canvas.text(&details, preview.left, y + 20, ui::MUTED, Align::Left, None);
                } else {
                    canvas.text(
                        "Save unavailable",
                        preview.left,
                        y,
                        ui::ERROR,
                        Align::Left,
                        None,
                    );
                }
            }
        }
        if !self.status.is_empty() {
            let colour = if self.error { ui::ERROR } else { ui::ACCENT };
            canvas.text(
                &self.status,
                LIST_LEFT,
                LIST_TOP + VISIBLE as i32 * ROW + 4,
                colour,
                Align::Left,
                Some(list_right - LIST_LEFT),
            );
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

    /// Beside the preview, as on the PoP2 port's wide page: one detail on
    /// each line, the last level with the preview's foot, clear of the name
    /// and of the Rename tip under it, so that pointing moves nothing.
    fn render_details_beside(&self, canvas: &mut Canvas<'_>, slot: &Slot) {
        let name = self.name_area();
        let (left, room) = (name.left, name.width());
        let mut lines: Vec<(String, Rgb)> = Vec::new();
        match slot.save {
            Some(save) => lines.push((resume(save).into(), ui::MUTED)),
            None => lines.push(("Save unavailable".into(), ui::ERROR)),
        }
        // A date too long for the column gives its time a line of its own.
        if canvas.text_width(&slot.date) <= room {
            lines.push((slot.date.clone(), ui::MUTED));
        } else {
            let mut parts = slot.date.splitn(2, "  ");
            for part in parts.by_ref().take(2) {
                lines.push((part.trim().to_string(), ui::MUTED));
            }
        }
        if let Some(save) = slot.save {
            lines.push((format!("{} minutes left", save.minutes_left()), ui::MUTED));
            lines.push((format!("Life {}", save.hp), ui::MUTED));
        }
        let last = self.preview().bottom - 13;
        let below_tip = name.bottom + 2 + 17 + 8;
        let top = (last - (lines.len() as i32 - 1) * DETAIL_LINE).max(below_tip);
        for (i, (line, colour)) in lines.iter().enumerate() {
            let y = top + i as i32 * DETAIL_LINE;
            canvas.text(line, left, y, *colour, Align::Left, Some(room));
        }
    }

    /// The chosen save's full name, on two lines when it is long, with the
    /// quill that renames it, as the PoP2 port shows them: lit while
    /// chosen, and while the pointer is on it a tip says what a click does.
    /// Drawn last, so the tip stays over the preview.
    fn render_name(&self, canvas: &mut Canvas<'_>) {
        let Some(slot) = self.slot() else {
            self.name_rows.set(1);
            return;
        };
        let usable = self.can_rename();
        let modal = self.dialog.is_some();
        let name = self.name_rect();
        let left = if usable {
            name.left + 30
        } else {
            name.left + 8
        };
        let room = name.right - 8 - left;
        let lines = name_lines(canvas, &slot.name, room);
        self.name_rows.set(lines.len());
        let area = self.name_area();
        let lit = usable && !modal && self.focus == Focus::Rename;
        if lit {
            canvas.fill(area, ui::ACTIVE_FIELD);
        }
        if usable && let Some(quill) = rename_quill() {
            // Level with the middle of the name, one line or two.
            let height = quill.height_at(quill_width(&quill) as f32);
            let top = (area.top + area.bottom + 1) as f32 / 2.0 - height / 2.0;
            canvas.cut_out(
                name.left + 8,
                top.round() as i32,
                quill_width(&quill),
                &quill,
            );
        }
        let colour = if lit { ui::ACTIVE } else { ui::ACCENT };
        for (i, line) in lines.iter().enumerate() {
            let y = name.top + 8 + i as i32 * NAME_LINE;
            let end = canvas.text(line, left, y, colour, Align::Left, Some(room));
            if lit {
                canvas.line((left, y + 13), (end - 1, y + 13), ui::ACTIVE);
            }
        }
        if usable && self.over_name && !modal {
            let width = canvas.text_width(RENAME_TIP) + 16;
            let tip = Rect::new(
                name.right - width,
                area.bottom + 2,
                name.right,
                area.bottom + 19,
            );
            canvas.fill(tip, ui::SELECTED);
            let (x, y) = tip.middle();
            canvas.text_middle(RENAME_TIP, x, y, ui::TEXT, width);
            canvas.lift(tip);
        }
    }

    /// The name with its quill: one line high, or two for a long name.
    fn name_area(&self) -> Rect {
        let extra = (self.name_rows.get().clamp(1, 2) as i32 - 1) * NAME_LINE;
        let name = self.name_rect();
        Rect::new(name.left, name.top, name.right, name.bottom + extra)
    }

    fn render_dialog(&self, canvas: &mut Canvas<'_>, dialog: &Dialog) {
        let (dialog_rect, field) = (self.dialog(), self.field());
        canvas.dim(140);
        canvas.panel(dialog_rect);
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
    if canvas.text_width(name) <= room {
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
        assert_eq!(new_path(dir.path(), "Level 3"), dir.path().join("Level 3"));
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
        let long = "The long climb to the vizier's tower at dawn";
        page.slots[1].name = long.into();
        page.slots[1].preview = Some(Photo::new(4, 2, vec![90; 24]));
        page.selected = 1;
        let room = NAME.right - 8 - (NAME.left + 30);
        let lines = name_lines(&canvas, long, room);
        assert_eq!(lines, ["The long climb to the", "vizier's tower at dawn"]);
        assert!(lines.iter().all(|line| canvas.text_width(line) <= room));
        page.render(&mut canvas);
        assert_eq!(page.name_rows.get(), 2);
        canvas.take_overlays();
        // The second line is part of the name too.
        page.pointer(NAME.left + 60, NAME.bottom + 8, false);
        assert!(page.over_name);
        page.render(&mut canvas);
        let overlays = canvas.take_overlays();
        // The preview's picture fills its frame.
        let preview = overlays
            .iter()
            .position(|o| !o.lifted && o.rect.top == PREVIEW.top + 1)
            .unwrap();
        let tip = overlays.last().unwrap();
        assert!(tip.lifted && overlays.len() - 1 > preview);
        assert!(tip.rect.top < PREVIEW.top && tip.rect.bottom > PREVIEW.top);
        assert_eq!(
            tip.rect.width(),
            canvas.text_width(RENAME_TIP) + 16,
            "the tip is as wide as its words"
        );
        assert_eq!(tip.rect.right, NAME.right);
        // A short name keeps one line, and its tip stays clear of the preview.
        page.selected = 0;
        page.render(&mut canvas);
        assert_eq!(page.name_rows.get(), 1);
    }

    #[test]
    fn a_wide_page_widens_the_list_then_puts_the_name_beside_the_preview() {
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
        // 16:9: the list and the name take the room; the preview keeps its size.
        let (wide, shift, overlays) = page(711);
        assert_eq!((wide.spread.get(), shift), (71, 0));
        assert!(!wide.beside());
        assert_eq!(wide.list_right(), LIST_RIGHT + 71);
        assert_eq!(
            wide.name_rect(),
            Rect::new(NAME.left, NAME.top, NAME.right + 71, NAME.bottom)
        );
        assert_eq!(wide.preview().width(), PREVIEW.width());
        let photo = |overlays: &[ui::Overlay]| {
            overlays
                .iter()
                .find(|o| o.photo.mask.is_none())
                .unwrap()
                .rect
        };
        assert_eq!(photo(&overlays).left, PREVIEW.left + 71 + 1);
        assert_eq!(wide.button_rects().last().unwrap().right, 603 + 71);
        // 21:9: the page stops growing and stands in the middle; the name
        // goes beside the full-size preview.
        let (wide, shift, overlays) = page(955);
        assert_eq!(
            (wide.spread.get(), shift),
            (WIDE_LIMIT, (315 - WIDE_LIMIT) / 2)
        );
        assert!(wide.beside());
        assert_eq!(wide.preview(), PREVIEW);
        let name = wide.name_rect();
        assert_eq!((name.left, name.top), (PREVIEW.right + 10, LIST_TOP));
        // Photos are placed in the window's picture, past the page's margin.
        assert_eq!(photo(&overlays).left, PREVIEW.left + 1 + shift);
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
        page.pointer(NAME.left + 40, NAME.top + 10, true);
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
        assert_eq!(page.focus, Focus::Tab(1));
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
        assert_eq!((page.selected, page.scroll), (7, 3));
        page.key(Keycode::PageUp, false);
        assert_eq!((page.selected, page.scroll), (2, 2));
        assert!(matches!(page.key(Keycode::Escape, false), Reply::Back));
    }
}
