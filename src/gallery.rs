//! The F2 page: the screenshots in their folder, as the PoP2 port shows
//! them, with the size of new ones and what those taken here have in them.
use crate::{
    menu::Command,
    pictures::{Key, Reader, Wanted, fitted},
    saves,
    scroll::Scroll,
    ui::{self, Align, Answers, Canvas, Cut, Photo, Rect, Target},
};
use pop1mac::{
    preferences::Preferences,
    screen::{HEIGHT, WIDTH},
};
use sdl3::keyboard::Keycode;
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub struct Shot {
    pub path: PathBuf,
    pub name: String,
    date: String,
    bytes: u64,
    modified: SystemTime,
    /// The picture, read while it is on the page or near it: its size, a
    /// copy no taller than the game's own picture and, while it is the
    /// chosen one, the whole of it if it is larger.
    size: Option<(usize, usize)>,
    small: Option<Photo>,
    full: Option<Photo>,
    /// The picture could not be read.
    broken: bool,
}

impl Shot {
    fn key(&self) -> Key {
        Key {
            path: self.path.clone(),
            modified: self.modified,
            bytes: self.bytes,
        }
    }

    /// The whole picture, once it is read.
    fn whole(&self) -> Option<&Photo> {
        let small = self.small.as_ref();
        let same = small.filter(|p| self.size == Some((p.width, p.height)));
        self.full.as_ref().or(same)
    }
}

/// Every PNG in the folder, the newest first.
pub fn list(folder: &Path) -> Vec<Shot> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut shots: Vec<Shot> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let path = entry.path();
            let name = path.file_name()?.to_string_lossy().into_owned();
            let png = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png"));
            if !meta.is_file() || !png || name.starts_with('.') {
                return None;
            }
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            Some(Shot {
                path,
                name,
                date: short_date(&saves::date(modified)),
                bytes: meta.len(),
                modified,
                size: None,
                small: None,
                full: None,
                broken: false,
            })
        })
        .collect();
    shots.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| b.name.to_lowercase().cmp(&a.name.to_lowercase()))
    });
    shots
}

/// "17 Dec 2026  02:57" without the year, as the PoP2 port labels pictures.
fn short_date(date: &str) -> String {
    let parts: Vec<&str> = date.split_whitespace().collect();
    match parts.as_slice() {
        [day, month, _year, time] => format!("{day} {month} {time}"),
        _ => date.to_string(),
    }
}

/// The buttons along the bottom, each as wide as its label in the small
/// print needs: what acts on the page on the left, and on pictures and
/// their folder on the right, as in the PoP2 port.
fn button_rects(labels: [i32; 5], spread: i32) -> [Rect; 5] {
    const GAP: i32 = 8;
    let widths = labels.map(|w| (w + 2 * 12).max(64));
    let (top, bottom) = (PANEL.bottom - 28, PANEL.bottom - 8);
    let mut left = GRID_LEFT;
    let mut rects = widths.map(|width| {
        let rect = Rect::new(left, top, left + width, bottom);
        left += width + GAP;
        rect
    });
    let right = PREVIEW.right + spread - rects[4].right;
    for rect in &mut rects[2..] {
        *rect = rect.moved(right);
    }
    rects
}

/// A file's name as the page shows it: the menu lettering may have no
/// underscore, and the PoP2 port shows spaces instead.
fn spaced(name: &str) -> String {
    name.replace('_', " ")
}

/// How screenshots are taken, kept in Preferences.txt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShotSettings {
    /// Times the game's own size.
    pub scale: usize,
    /// Whether one taken on this page has the page in it, and the filter
    /// the player chose. The keys do as they always do.
    pub menus: bool,
    pub filter: bool,
}

impl ShotSettings {
    pub fn read(prefs: &Preferences) -> Self {
        let on = |name| prefs.get(name) == Some("on");
        let scale = prefs.get("screenshot scale").and_then(|s| s.parse().ok());
        Self {
            scale: scale.filter(|s| (1..=4).contains(s)).unwrap_or(1),
            menus: on("screenshot menus"),
            filter: on("screenshot filter"),
        }
    }

    pub fn store(self, prefs: &mut Preferences) {
        let on = |on| if on { "on" } else { "off" };
        prefs.set("screenshot scale", &self.scale.to_string());
        prefs.set("screenshot menus", on(self.menus));
        prefs.set("screenshot filter", on(self.filter));
    }
}

pub enum Reply {
    None,
    Back,
    Command(Command),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Size(usize),
    Menus,
    Filter,
    Refresh,
    Grid,
    Button(usize),
}

/// What is under the pointer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    /// An answer of the open question.
    Answer(usize),
    Picture(usize),
    /// The bar beside the pictures.
    Bar,
    Control(Focus),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Button {
    Back,
    Delete,
    Open,
    Folder,
    Capture,
}

const BUTTONS: [Button; 5] = [
    Button::Back,
    Button::Delete,
    Button::Open,
    Button::Folder,
    Button::Capture,
];

/// The page fills the room above the strip where the game shows its time.
const PANEL: Rect = Rect::new(16, 8, 623, 375);
const REFRESH: Rect = Rect::new(515, 18, 603, 38);
const SIZES: [Rect; 4] = [
    Rect::new(84, 46, 118, 68),
    Rect::new(120, 46, 154, 68),
    Rect::new(156, 46, 190, 68),
    Rect::new(192, 46, 226, 68),
];
const MENUS: Rect = Rect::new(375, 46, 485, 68);
const FILTER: Rect = Rect::new(493, 46, 603, 68);
/// The folder's line, above the pictures.
const FOLDER_Y: i32 = 75;
const GRID_LEFT: i32 = 36;
const GRID_TOP: i32 = 90;
const COLUMNS: usize = 2;
const ROWS: usize = 3;
const CELL: i32 = 104;
const ROW_HEIGHT: i32 = 82;
const THUMB: (i32, i32) = (96, 60);
/// From how much wider (a 16:9 window) the page has a third column of
/// pictures, as the PoP2 port's wide page shows more columns; the preview
/// gives the little room the column still needs.
const THIRD_COLUMN_FROM: i32 = ui::WIDE_SPREAD;
/// The chosen picture's frame, in the shape of the page: its name and size
/// go under it, over the buttons.
const PREVIEW: Rect = Rect::new(258, GRID_TOP, 603, GRID_TOP + 216);
const DIALOG: Rect = Rect::centred(400, 166);

/// The room inside a frame.
fn inside(frame: Rect) -> Rect {
    Rect::new(
        frame.left + 1,
        frame.top + 1,
        frame.right - 1,
        frame.bottom - 1,
    )
}

pub struct Gallery {
    folder: PathBuf,
    shots: Vec<Shot>,
    selected: usize,
    scroll: Scroll,
    reader: Reader,
    focus: Focus,
    settings: ShotSettings,
    confirm: bool,
    dialog_focus: usize,
    status: String,
    error: bool,
    back: &'static str,
    /// The buttons along the bottom, as wide as their labels need.
    buttons: Cell<[Rect; 5]>,
    /// How much wider than the classic page it was last drawn.
    spread: Cell<i32>,
}

impl Gallery {
    pub fn new(folder: PathBuf, settings: ShotSettings, back_to_menu: bool) -> Self {
        let mut gallery = Self {
            shots: list(&folder),
            folder,
            selected: 0,
            scroll: Scroll::default(),
            reader: Reader::new(),
            focus: Focus::Grid,
            settings,
            confirm: false,
            dialog_focus: 1,
            status: String::new(),
            error: false,
            back: if back_to_menu { "Back" } else { "Close" },
            buttons: Cell::new(button_rects([0; 5], 0)),
            spread: Cell::new(0),
        };
        if gallery.shots.is_empty() {
            gallery.focus = Focus::Button(BUTTONS.len() - 1);
        }
        gallery.settle();
        gallery.scroll.settle();
        gallery
    }

    /// The folder read again, choosing `select` if it is there.
    pub fn refresh(&mut self, folder: Option<PathBuf>, select: Option<&str>, status: &str) {
        if let Some(folder) = folder {
            self.folder = folder;
            self.selected = 0;
            self.scroll = Scroll::default();
        }
        let previous = self.shot().map(|s| s.path.clone());
        let before = std::mem::replace(&mut self.shots, list(&self.folder));
        // A picture already read stays on the page.
        for old in before.into_iter().filter(|old| old.size.is_some()) {
            let key = old.key();
            if let Some(shot) = self.shots.iter_mut().find(|shot| shot.key() == key) {
                let (name, date) = (shot.name.clone(), shot.date.clone());
                *shot = Shot { name, date, ..old };
            }
        }
        self.selected = select
            .and_then(|name| self.shots.iter().position(|s| s.name == name))
            .or_else(|| previous.and_then(|path| self.shots.iter().position(|s| s.path == path)))
            .unwrap_or(self.selected.min(self.shots.len().saturating_sub(1)));
        self.status = status.into();
        self.error = false;
        self.confirm = false;
        if self.shots.is_empty() && self.focus == Focus::Grid {
            self.focus = Focus::Button(BUTTONS.len() - 1);
        }
        self.settle();
    }

    /// Say something went wrong.
    pub fn fail(&mut self, message: &str) {
        self.status = message.into();
        self.error = true;
    }

    fn shot(&self) -> Option<&Shot> {
        self.shots.get(self.selected)
    }

    fn rows(&self) -> usize {
        self.shots.len().div_ceil(self.columns())
    }

    /// Pictures across: a page wide enough, as the PoP2 port's, has a
    /// column more.
    fn columns(&self) -> usize {
        if self.spread.get() >= THIRD_COLUMN_FROM {
            COLUMNS + 1
        } else {
            COLUMNS
        }
    }

    fn grid_width(&self) -> i32 {
        self.columns() as i32 * CELL
    }

    /// Lay the page out `spread` units wider than the classic one, and read
    /// the pictures a column more shows.
    pub fn set_spread(&mut self, spread: i32) {
        if spread != self.spread.get() {
            self.spread.set(spread);
            self.settle();
        }
    }

    /// The picture at the right edge, as large as on the classic page, or
    /// narrower beside a third column, in the same shape.
    fn preview(&self) -> Rect {
        let right = PREVIEW.right + self.spread.get();
        let beside =
            GRID_LEFT + self.grid_width() + (PREVIEW.left - GRID_LEFT - COLUMNS as i32 * CELL);
        let left = beside.max(right - PREVIEW.width());
        let height = (right - left - 1) * HEIGHT as i32 / WIDTH as i32;
        Rect::new(left, PREVIEW.top, right, PREVIEW.top + height + 1)
    }

    fn dialog(&self) -> Rect {
        DIALOG.moved(self.spread.get() / 2)
    }

    /// Bring the chosen picture into sight and read the pictures there.
    fn settle(&mut self) {
        let length = self.rows() as i32 * ROW_HEIGHT;
        self.scroll.measure(length, ROWS as i32 * ROW_HEIGHT);
        let top = (self.selected / self.columns()) as i32 * ROW_HEIGHT;
        self.scroll.reveal(top, top + ROW_HEIGHT);
        self.read_shown();
    }

    /// Move the page on to `now` and show the pictures read since. True
    /// when it needs drawing.
    pub fn animate(&mut self, now: Instant) -> bool {
        let moved = self.scroll.animate(now);
        if moved {
            self.read_shown();
        }
        let mut read = false;
        while let Some((key, picture)) = self.reader.next() {
            read |= self.take(&key, picture);
        }
        moved || read
    }

    /// Whether the page is on its way somewhere.
    pub fn moving(&self) -> bool {
        self.scroll.target() != self.scroll.offset() || self.scroll.held()
    }

    /// Keep a picture just read, if its file is still listed.
    fn take(&mut self, key: &Key, picture: Option<crate::pictures::Picture>) -> bool {
        let Some(index) = self.shots.iter().position(|shot| shot.key() == *key) else {
            return false;
        };
        let chosen = index == self.selected;
        let shot = &mut self.shots[index];
        let Some(picture) = picture else {
            shot.broken = true;
            return true;
        };
        shot.size = Some((picture.width, picture.height));
        shot.small = Some(picture.small);
        shot.full = picture.full.filter(|_| chosen).or(shot.full.take());
        true
    }

    /// Wait for every picture asked for.
    #[cfg(test)]
    fn read_all(&mut self) {
        while let Some((key, picture)) = self.reader.wait() {
            self.take(&key, picture);
        }
    }

    /// Ask for the pictures on the page, where it is and where it is going,
    /// then for a page more on either side, and let the far ones go.
    fn read_shown(&mut self) {
        let columns = self.columns();
        let near = |place: i32, more: usize| {
            let first = (place / ROW_HEIGHT) as usize;
            let rows = first.saturating_sub(more)..first + ROWS + 1 + more;
            rows.start * columns..rows.end * columns
        };
        let (to, from) = (self.scroll.target(), self.scroll.offset());
        let ranges = [near(to, 0), near(from, 0), near(to, ROWS), near(from, ROWS)];
        let preview = inside(self.preview());
        let room = |rect: Rect| (rect.right - rect.left + 1, rect.bottom - rect.top + 1);
        let mut wanted = Vec::new();
        let chosen = std::iter::once(self.selected);
        for i in chosen.chain(ranges.iter().cloned().flatten()) {
            let Some(shot) = self.shots.get(i).filter(|shot| !shot.broken) else {
                continue;
            };
            let large = i == self.selected && shot.whole().is_none();
            if (large || shot.small.is_none()) && !wanted.iter().any(|(n, _)| *n == i) {
                let one = Wanted {
                    key: shot.key(),
                    cell: (THUMB.0, THUMB.1),
                    large: large.then(|| room(preview)),
                };
                wanted.push((i, one));
            }
        }
        for (i, shot) in self.shots.iter_mut().enumerate() {
            if i != self.selected {
                shot.full = None;
                if !ranges.iter().any(|range| range.contains(&i)) {
                    shot.small = None;
                }
            }
        }
        self.reader
            .want(wanted.into_iter().map(|(_, one)| one).collect());
    }

    /// Glide `notches` of the wheel up, a row each.
    pub fn wheel(&mut self, notches: f32) {
        if !self.confirm {
            self.scroll.by(-notches * ROW_HEIGHT as f32);
            self.read_shown();
        }
    }

    /// The left button came up.
    pub fn release(&mut self) {
        self.scroll.let_go();
    }

    /// The pointer holds the bar.
    pub fn holding(&self) -> bool {
        self.scroll.held()
    }

    /// The part of the page the pictures pass through, and the bar's track.
    fn grid(&self) -> Rect {
        let right = GRID_LEFT + self.grid_width() - 1;
        let bottom = GRID_TOP + ROWS as i32 * ROW_HEIGHT - 1;
        Rect::new(GRID_LEFT, GRID_TOP, right, bottom)
    }

    fn track(&self) -> Rect {
        let left = GRID_LEFT + self.grid_width();
        Rect::new(left, GRID_TOP, left + 2, self.grid().bottom - 14)
    }

    fn enabled(&self, button: Button) -> bool {
        button != Button::Delete || self.shot().is_some()
    }

    fn label(&self, button: Button) -> &'static str {
        match button {
            Button::Back => self.back,
            Button::Delete => "Delete",
            Button::Open => "Open folder",
            Button::Folder => "Change folder",
            Button::Capture => "Capture PNG",
        }
    }

    fn button_rects(&self) -> [Rect; 5] {
        self.buttons.get()
    }

    fn press(&mut self, button: Button) -> Reply {
        if !self.enabled(button) {
            return Reply::None;
        }
        match button {
            Button::Back => Reply::Back,
            Button::Delete => {
                self.confirm = true;
                self.dialog_focus = 1;
                Reply::None
            }
            Button::Open => Reply::Command(Command::Screenshots),
            Button::Folder => Reply::Command(Command::ShotFolder),
            Button::Capture => Reply::Command(Command::Capture),
        }
    }

    /// Every choice is kept at once.
    fn set(&mut self, settings: ShotSettings) -> Reply {
        self.settings = settings;
        if self.error {
            self.status.clear();
        }
        Reply::Command(Command::Shots(settings))
    }

    /// The choices could not be written and last until the game ends.
    pub fn unsaved(&mut self) {
        self.fail("PNG options for this session only.");
    }

    fn delete(&mut self) -> Reply {
        self.confirm = false;
        let Some(shot) = self.shot() else {
            return Reply::None;
        };
        let name = shot.name.clone();
        match std::fs::remove_file(&shot.path) {
            Ok(()) => {
                self.shots.remove(self.selected);
                self.selected = self.selected.min(self.shots.len().saturating_sub(1));
                self.status = format!("Deleted {name}");
                self.error = false;
                if self.shots.is_empty() && self.focus == Focus::Grid {
                    self.focus = Focus::Button(BUTTONS.len() - 1);
                }
                self.settle();
            }
            Err(e) => self.fail(&format!("{name}: {e}")),
        }
        Reply::None
    }

    fn activate(&mut self) -> Reply {
        match self.focus {
            Focus::Size(i) => self.set(ShotSettings {
                scale: i + 1,
                ..self.settings
            }),
            Focus::Menus => self.set(ShotSettings {
                menus: !self.settings.menus,
                ..self.settings
            }),
            Focus::Filter => self.set(ShotSettings {
                filter: !self.settings.filter,
                ..self.settings
            }),
            Focus::Refresh => {
                self.refresh(None, None, "");
                Reply::None
            }
            Focus::Grid => Reply::None,
            Focus::Button(i) => self.press(BUTTONS[i]),
        }
    }

    pub fn key(&mut self, key: Keycode, shift: bool) -> Reply {
        if self.confirm {
            match key {
                Keycode::Escape => self.confirm = false,
                Keycode::Left => self.dialog_focus = 0,
                Keycode::Right => self.dialog_focus = 1,
                Keycode::Tab | Keycode::Up | Keycode::Down => {
                    self.dialog_focus = 1 - self.dialog_focus;
                }
                Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                    if self.dialog_focus == 1 {
                        return self.delete();
                    }
                    self.confirm = false;
                }
                _ => (),
            }
            return Reply::None;
        }
        let last = self.shots.len().saturating_sub(1);
        let columns = self.columns();
        let before = self.selected;
        let header = |gallery: &Self| Focus::Size(gallery.settings.scale - 1);
        match key {
            Keycode::Escape => return Reply::Back,
            Keycode::Delete if self.shot().is_some() => return self.press(Button::Delete),
            Keycode::Return | Keycode::KpEnter | Keycode::Space => return self.activate(),
            Keycode::F5 => self.refresh(None, None, ""),
            Keycode::Tab => {
                let order = |f: Focus| match f {
                    Focus::Size(_) | Focus::Menus | Focus::Filter | Focus::Refresh => 0,
                    Focus::Grid => 1,
                    Focus::Button(_) => 2,
                };
                let next = (order(self.focus) + if shift { 2 } else { 1 }) % 3;
                self.focus = match next {
                    0 => header(self),
                    1 if !self.shots.is_empty() => Focus::Grid,
                    _ => Focus::Button(BUTTONS.len() - 1),
                };
            }
            Keycode::Up => match self.focus {
                Focus::Grid if self.selected < columns => self.focus = header(self),
                Focus::Grid => self.selected -= columns,
                Focus::Button(_) if !self.shots.is_empty() => self.focus = Focus::Grid,
                Focus::Button(_) => self.focus = header(self),
                Focus::Refresh => (),
                Focus::Size(_) | Focus::Menus | Focus::Filter => self.focus = Focus::Refresh,
            },
            Keycode::Down => match self.focus {
                Focus::Refresh => self.focus = header(self),
                Focus::Size(_) | Focus::Menus | Focus::Filter => {
                    self.focus = if self.shots.is_empty() {
                        Focus::Button(BUTTONS.len() - 1)
                    } else {
                        Focus::Grid
                    };
                }
                Focus::Grid if self.selected + columns <= last => self.selected += columns,
                Focus::Grid if self.selected / columns + 1 < self.rows() => self.selected = last,
                Focus::Grid => self.focus = Focus::Button(BUTTONS.len() - 1),
                Focus::Button(_) => (),
            },
            Keycode::Left | Keycode::Right => {
                let right = key == Keycode::Right;
                self.focus = match self.focus {
                    Focus::Size(i) if right && i == 3 => Focus::Menus,
                    Focus::Size(i) if right => Focus::Size(i + 1),
                    Focus::Size(i) => Focus::Size(i.saturating_sub(1)),
                    Focus::Menus if right => Focus::Filter,
                    Focus::Menus => Focus::Size(3),
                    Focus::Filter if !right => Focus::Menus,
                    Focus::Grid => {
                        if right {
                            self.selected = (self.selected + 1).min(last);
                        } else {
                            self.selected = self.selected.saturating_sub(1);
                        }
                        Focus::Grid
                    }
                    Focus::Button(i) if right => Focus::Button((i + 1).min(BUTTONS.len() - 1)),
                    Focus::Button(i) => Focus::Button(i.saturating_sub(1)),
                    other => other,
                };
            }
            Keycode::Home if self.focus == Focus::Grid => self.selected = 0,
            Keycode::End if self.focus == Focus::Grid => self.selected = last,
            Keycode::PageUp => self.selected = self.selected.saturating_sub(ROWS * columns),
            Keycode::PageDown => self.selected = (self.selected + ROWS * columns).min(last),
            _ => (),
        }
        self.left(before);
        self.settle();
        Reply::None
    }

    /// Once another picture than `before` is chosen, the message makes way
    /// for that one's size and weight.
    fn left(&mut self, before: usize) {
        if self.selected != before {
            self.status.clear();
            self.error = false;
        }
    }

    /// Where a picture is, if any of it or of its date is in sight.
    fn cell(&self, index: usize) -> Option<Rect> {
        let columns = self.columns();
        let left = GRID_LEFT + (index % columns) as i32 * CELL;
        let top = GRID_TOP + (index / columns) as i32 * ROW_HEIGHT - self.scroll.offset();
        let rect = Rect::new(left, top, left + THUMB.0 + 1, top + THUMB.1 + 1);
        let whole = Rect::new(left, top, rect.right, top + ROW_HEIGHT - 1);
        whole.meets(self.grid()).then_some(rect)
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
        if self.confirm {
            let answer = self.dialog_buttons().iter().position(within);
            return answer.map(Hit::Answer);
        }
        let spread = self.spread.get();
        let control = if let Some(i) = SIZES.iter().position(within) {
            Focus::Size(i)
        } else if within(&MENUS.moved(spread)) {
            Focus::Menus
        } else if within(&FILTER.moved(spread)) {
            Focus::Filter
        } else if within(&REFRESH.moved(spread)) {
            Focus::Refresh
        } else if self.scroll.near(self.track(), x, y) {
            return Some(Hit::Bar);
        } else if within(&self.grid()) {
            let picture =
                (0..self.shots.len()).find(|&i| self.cell(i).as_ref().is_some_and(within));
            return picture.map(Hit::Picture);
        } else {
            Focus::Button(self.button_rects().iter().position(within)?)
        };
        Some(Hit::Control(control))
    }

    /// What can be pressed of it, for the menus' sounds.
    fn target(&self, hit: Hit) -> Option<Target> {
        let item = match hit {
            Hit::Answer(i) => return Some(Target::new(1, i)),
            // Enter does nothing with a picture that is already shown.
            Hit::Picture(i) => {
                return Some(Target {
                    answers: Answers::Click,
                    ..Target::new(0, 20 + i)
                });
            }
            Hit::Control(Focus::Size(i)) => i,
            Hit::Control(Focus::Menus) => SIZES.len(),
            Hit::Control(Focus::Filter) => SIZES.len() + 1,
            Hit::Control(Focus::Refresh) => SIZES.len() + 2,
            Hit::Control(Focus::Button(i)) if !self.enabled(BUTTONS[i]) => return None,
            Hit::Control(Focus::Button(i)) => 10 + i,
            Hit::Bar | Hit::Control(Focus::Grid) => return None,
        };
        Some(Target::new(0, item))
    }

    pub fn pointed(&self, x: i32, y: i32) -> Option<Target> {
        self.target(self.hit(x, y)?)
    }

    pub fn focused(&self) -> Option<Target> {
        self.target(match self.focus {
            _ if self.confirm => Hit::Answer(self.dialog_focus),
            Focus::Grid if self.shots.is_empty() => return None,
            Focus::Grid => Hit::Picture(self.selected),
            focus => Hit::Control(focus),
        })
    }

    pub fn pointer(&mut self, x: i32, y: i32, click: bool) -> Reply {
        if self.scroll.held() && !click {
            self.scroll.drag(self.track(), y);
            self.read_shown();
            return Reply::None;
        }
        let hit = self.hit(x, y);
        // The pointer lights the answers and the buttons as it passes.
        match hit {
            Some(Hit::Answer(i)) => self.dialog_focus = i,
            Some(Hit::Control(Focus::Button(i))) => self.focus = Focus::Button(i),
            _ => (),
        }
        match hit.filter(|_| click) {
            Some(Hit::Answer(1)) => return self.delete(),
            Some(Hit::Answer(_)) => self.confirm = false,
            Some(Hit::Picture(index)) => {
                let before = std::mem::replace(&mut self.selected, index);
                self.left(before);
                self.focus = Focus::Grid;
                self.settle();
            }
            Some(Hit::Bar) => {
                self.scroll.grab(self.track(), y);
                self.read_shown();
            }
            Some(Hit::Control(focus)) => {
                self.focus = focus;
                return self.activate();
            }
            None => (),
        }
        Reply::None
    }

    fn lit(&self, focus: Focus) -> bool {
        self.focus == focus && !self.confirm
    }

    pub fn render(&self, canvas: &mut Canvas<'_>) {
        // The page lays itself out for its width, as the PoP2 port's does:
        // a wide one has a column more and its controls at its right edge.
        let spread = canvas.spread();
        self.spread.set(spread);
        let (refresh, preview) = (REFRESH.moved(spread), self.preview());
        let grid_right = GRID_LEFT + self.grid_width();
        canvas.panel(Rect::new(
            PANEL.left,
            PANEL.top,
            PANEL.right + spread,
            PANEL.bottom,
        ));
        canvas.heading("Screenshots", 36, 22, ui::ACCENT, Align::Left);
        let count = match self.shots.len() {
            1 => "1 PNG".to_string(),
            n => format!("{n} PNG"),
        };
        let at = (refresh.left - 12, 25);
        canvas.small(&count, at, ui::MUTED, Align::Right, None);
        canvas.small_button(refresh, "Refresh", self.lit(Focus::Refresh), true);
        canvas.small("Size", (36, 54), ui::MUTED, Align::Left, None);
        for (i, rect) in SIZES.into_iter().enumerate() {
            let chosen = self.settings.scale == i + 1;
            let lit = self.lit(Focus::Size(i));
            canvas.rectangle(
                rect,
                if chosen { ui::ACTIVE_FILL } else { ui::ROW },
                if lit {
                    ui::ACCENT
                } else if chosen {
                    ui::ACTIVE
                } else {
                    ui::ROW_EDGE
                },
            );
            let label = format!("{}x", i + 1);
            canvas.small_middle(&label, rect.middle(), ui::TEXT, rect.width() - 6);
        }
        let ShotSettings {
            scale,
            menus,
            filter,
        } = self.settings;
        let size = format!("{} x {}", WIDTH * scale, HEIGHT * scale);
        let at = (SIZES[3].right + 12, 54);
        canvas.small(&size, at, ui::MUTED, Align::Left, None);
        for (focus, rect, label, checked) in [
            (Focus::Menus, MENUS, "With menus", menus),
            (Focus::Filter, FILTER, "With filter", filter),
        ] {
            let rect = rect.moved(spread);
            let (fill, edge) = if self.lit(focus) {
                (ui::SELECTED, ui::ACCENT)
            } else {
                (ui::ROW, ui::ROW_EDGE)
            };
            canvas.rectangle(rect, fill, edge);
            canvas.check(rect.left + 10, rect.top + 6, checked);
            let at = (rect.left + 28, 54);
            canvas.small(label, at, ui::TEXT, Align::Left, None);
        }
        let path = self.folder.to_string_lossy().replace('\\', "/");
        let room = PREVIEW.right + spread - GRID_LEFT;
        let path = canvas.small_fit(&path, room, Cut::Middle);
        let at = (GRID_LEFT, FOLDER_Y);
        canvas.small(&path, at, ui::MUTED, Align::Left, Some(room));

        canvas.clip(Some(self.grid()));
        for (index, shot) in self.shots.iter().enumerate() {
            let Some(rect) = self.cell(index) else {
                continue;
            };
            let chosen = index == self.selected;
            let edge = if chosen && self.lit(Focus::Grid) {
                ui::ACCENT
            } else if chosen {
                ui::ACTIVE
            } else {
                ui::ROW_EDGE
            };
            canvas.rectangle(rect, ui::WELL, edge);
            self.picture(canvas, shot.small.as_ref(), shot.broken, inside(rect));
            let colour = if chosen { ui::ACTIVE } else { ui::MUTED };
            let at = (rect.left, rect.bottom + 4);
            canvas.small(&shot.date, at, colour, Align::Left, Some(CELL - 6));
        }
        canvas.clip(None);
        if self.shots.is_empty() {
            let (x, y) = ((GRID_LEFT + grid_right) / 2, GRID_TOP + 60);
            for (line, y) in [("No screenshots yet", y), ("Take one with F8", y + 16)] {
                canvas.small(line, (x, y), ui::MUTED, Align::Centre, None);
            }
        }
        self.scroll.render(canvas, self.track());

        canvas.rectangle(preview, ui::WELL, ui::ROW_EDGE);
        if let Some(shot) = self.shot() {
            // Until the whole of it is read, the small copy stands in.
            let photo = shot.whole().or(shot.small.as_ref());
            self.picture(canvas, photo, shot.broken, inside(preview));
            // Its name, and its size and weight under it, as in the PoP2 port.
            let name = canvas.small_fit(&spaced(&shot.name), preview.width(), Cut::Middle);
            let at = (preview.left, preview.bottom + 6);
            let room = Some(preview.width());
            canvas.small(&name, at, ui::ACCENT, Align::Left, room);
            if self.status.is_empty() {
                let kb = shot.bytes.div_ceil(1024);
                let details = match shot.size {
                    Some((width, height)) => format!("{width} x {height}   {kb} KB"),
                    None => format!("{kb} KB"),
                };
                let at = (preview.left, preview.bottom + 19);
                canvas.small(&details, at, ui::MUTED, Align::Left, None);
            }
        }
        if !self.status.is_empty() {
            // In the place of the size and weight, as in the PoP2 port. One
            // too long keeps both its ends: an error's reason comes last.
            let colour = if self.error { ui::ERROR } else { ui::ACCENT };
            let room = preview.width();
            let status = canvas.small_fit(&spaced(&self.status), room, Cut::Middle);
            let at = (preview.left, preview.bottom + 19);
            canvas.small(&status, at, colour, Align::Left, Some(room));
        }
        self.buttons.set(button_rects(
            BUTTONS.map(|button| canvas.small_width(self.label(button))),
            spread,
        ));
        for (i, (rect, button)) in self.button_rects().into_iter().zip(BUTTONS).enumerate() {
            let lit = self.lit(Focus::Button(i));
            canvas.small_button(rect, self.label(button), lit, self.enabled(button));
        }
        if self.confirm {
            self.render_confirm(canvas);
        } else {
            hint(canvas, spread);
        }
    }

    /// A picture fitted inside `rect`, keeping its shape.
    fn picture(&self, canvas: &mut Canvas<'_>, photo: Option<&Photo>, broken: bool, rect: Rect) {
        let (width, height) = (rect.right - rect.left + 1, rect.bottom - rect.top + 1);
        match photo {
            Some(photo) => {
                let (w, h) = fitted((photo.width, photo.height), (width, height));
                let left = rect.left + (width - w) / 2;
                let top = rect.top + (height - h) / 2;
                canvas.plain_photo(Rect::new(left, top, left + w - 1, top + h - 1), photo);
            }
            None => {
                let text = if broken { "Unreadable" } else { "" };
                canvas.small_middle(text, rect.middle(), ui::ERROR, width - 8);
            }
        }
    }

    fn render_confirm(&self, canvas: &mut Canvas<'_>) {
        let dialog = self.dialog();
        canvas.dim(140);
        let bounds = canvas.panel(dialog);
        let middle = (dialog.left + dialog.right) / 2;
        canvas.heading(
            "Delete screenshot?",
            middle,
            dialog.top + 20,
            ui::ACCENT,
            Align::Centre,
        );
        let name = self.shot().map_or(String::new(), |s| spaced(&s.name));
        canvas.text(
            &name,
            middle,
            dialog.top + 57,
            ui::TEXT,
            Align::Centre,
            Some(352),
        );
        canvas.text(
            "This cannot be undone.",
            middle,
            dialog.top + 79,
            ui::MUTED,
            Align::Centre,
            Some(352),
        );
        for (i, (rect, label)) in self
            .dialog_buttons()
            .into_iter()
            .zip(["Cancel", "Delete"])
            .enumerate()
        {
            canvas.button(rect, label, i == self.dialog_focus);
        }
        canvas.lift(bounds);
    }
}

/// How to take a screenshot, as the PoP2 port's page says it: in the
/// toast's yellow under the page, at its right edge, in the status strip,
/// which a menu leaves blank.
const HINT: &str = "Take Screenshots with F8";

fn hint(canvas: &mut Canvas<'_>, spread: i32) {
    let strip = i32::from(pop1mac::screen::VIEW.bottom);
    let height = i32::from(canvas.font.height());
    let right = WIDTH as i32 + spread - 8;
    let left = right - canvas.text_width(HINT);
    // The strip's own black under the words, over an enemy's health there.
    canvas.fill(
        Rect::new(left - 4, strip, right + 4, HEIGHT as i32 - 1),
        ui::BLACK,
    );
    let y = strip + (HEIGHT as i32 - strip - height) / 2 + canvas.cap();
    canvas.text(HINT, left + 1, y + 1, ui::BLACK, Align::Left, None);
    canvas.text(HINT, left, y, ui::TOAST, Align::Left, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::host;

    /// Neither the page nor the filter, at this size.
    fn plain(scale: usize) -> ShotSettings {
        ShotSettings {
            scale,
            menus: false,
            filter: false,
        }
    }

    fn png(folder: &Path, name: &str) {
        let rgb = vec![90u8; WIDTH * HEIGHT * 3];
        let saved = host::save_screenshot(folder, rgb, WIDTH).unwrap();
        std::fs::rename(folder.join(saved), folder.join(name)).unwrap();
    }

    #[test]
    fn the_bottom_buttons_give_every_label_its_room_in_two_groups() {
        for (labels, spread) in [([30, 37, 69, 83, 75], 0), ([33, 40, 74, 87, 78], 71)] {
            let rects = button_rects(labels, spread);
            assert_eq!((rects[0].left, rects[4].right), (36, 603 + spread));
            for (rect, label) in rects.iter().zip(labels) {
                assert!(rect.width() >= label + 24, "{rect:?} {label}");
                assert!(rect.bottom < PANEL.bottom && rect.top > PREVIEW.bottom + 26);
            }
            for pair in [0, 2, 3] {
                assert_eq!(rects[pair + 1].left - rects[pair].right, 8);
            }
            assert!(rects[2].left - rects[1].right > 8);
        }
        // Short labels share one width.
        let rects = button_rects([30, 37, 69, 83, 75], 0);
        assert_eq!(rects[0].width(), rects[1].width());
    }

    #[test]
    fn a_wide_page_has_a_column_more_and_its_controls_at_the_right_edge() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..30 {
            png(dir.path(), &format!("Shot {i}.png"));
        }
        let mut gallery = Gallery::new(dir.path().to_path_buf(), plain(2), true);
        let read = |g: &mut Gallery| {
            g.read_all();
            g.shots.iter().filter(|s| s.small.is_some()).count()
        };
        // The page and the pictures just past it.
        assert_eq!((gallery.columns(), read(&mut gallery)), (2, 14));
        // A window between the game's shape and 16:9 keeps two columns.
        gallery.set_spread(40);
        assert_eq!(gallery.columns(), 2);
        assert_eq!(gallery.preview(), PREVIEW.moved(40));
        // 16:9 reads the pictures a third column shows.
        gallery.set_spread(ui::WIDE_SPREAD);
        assert_eq!((gallery.columns(), read(&mut gallery)), (3, 21));
        let preview = gallery.preview();
        assert_eq!(preview.right, PREVIEW.right + ui::WIDE_SPREAD);
        assert!(preview.left > gallery.cell(2).unwrap().right);
        assert!(preview.width() > PREVIEW.width() * 9 / 10);
        // The frame keeps the picture's shape, and a date fits under each.
        assert_eq!(
            preview.bottom - preview.top - 1,
            (preview.width() - 1) * 5 / 8
        );
        let font = pop1mac::lettering::ours();
        let date = f32::from(font.width("28 Nov 23:58")) * crate::overlay::SMALL;
        assert!(date <= (CELL - 6) as f32, "{date}");
        // Keys move by the columns shown.
        gallery.key(Keycode::Down, false);
        assert_eq!(gallery.selected, 3);
    }

    #[test]
    fn the_small_print_stays_on_the_page_at_every_window_size() {
        let dir = tempfile::tempdir().unwrap();
        let long = "a folder with a name as long as any".repeat(4);
        let folder = dir.path().join(&long[..120]);
        std::fs::create_dir(&folder).unwrap();
        png(&folder, &format!("{}.png", &long[..60]));
        let mut gallery = Gallery::new(folder, plain(2), true);
        gallery.fail(&long);
        let font = pop1mac::lettering::ours();
        for (units, spread) in [(640, 0), (711, ui::WIDE_SPREAD)] {
            gallery.set_spread(spread);
            let mut pixels = vec![0; units * HEIGHT * 3];
            let mut canvas =
                Canvas::wide(&mut pixels, units, 0, WIDTH as i32 + spread, &font, &font);
            gallery.render(&mut canvas);
            for overlay in canvas.take_overlays() {
                let crate::overlay::Layer::Words(words) = &overlay.layer else {
                    continue;
                };
                // From the game's own size to a 4K screen.
                for window in [1.0, 2.0, 2.25, 2.7, 3.6, 5.4] {
                    let raster = words.raster(window).unwrap();
                    let right = (raster.x + raster.width as i32) as f32 / window;
                    let edge = (PREVIEW.right + spread + 2) as f32;
                    assert!(right <= edge && raster.x >= 0, "{right} at {window}");
                }
            }
        }
    }

    #[test]
    fn a_message_fits_whole_under_the_picture_until_another_is_chosen() {
        let dir = tempfile::tempdir().unwrap();
        png(dir.path(), "PoP1_2026-12-28_20.48.56.png");
        let name = "PoP1_2026-12-28_20.48.56_88.png";
        png(dir.path(), name);
        let mut gallery = Gallery::new(dir.path().to_path_buf(), plain(1), true);
        let font = pop1mac::lettering::ours();
        // The words that start under the picture, below its name.
        let under = |gallery: &mut Gallery, spread: i32| {
            gallery.set_spread(spread);
            let units = WIDTH + spread as usize;
            let mut pixels = vec![0; units * HEIGHT * 3];
            let mut canvas = Canvas::wide(&mut pixels, units, 0, units as i32, &font, &font);
            gallery.render(&mut canvas);
            let preview = gallery.preview();
            let saved = canvas.small_width(&format!("Saved {}", spaced(name)));
            assert!(saved <= preview.width(), "{saved} in {}", preview.width());
            let place = Rect::new(
                preview.left - 1,
                preview.bottom + 15,
                preview.right + 4,
                preview.bottom + 30,
            );
            let overlays = canvas.take_overlays();
            let lines = overlays.iter().filter(|overlay| {
                matches!(overlay.layer, crate::overlay::Layer::Words(_))
                    && place.contains(overlay.rect.left, overlay.rect.top)
            });
            lines
                .map(|overlay| overlay.rect.width())
                .collect::<Vec<_>>()
        };
        let size = under(&mut gallery, 0);
        assert_eq!(size.len(), 1);
        for spread in [0, ui::WIDE_SPREAD] {
            gallery.refresh(None, Some(name), &format!("Saved {name}"));
            let saved = under(&mut gallery, spread);
            assert!(saved.len() == 1 && saved[0] > 2 * size[0], "{saved:?}");
            // Staying on the picture keeps it; another one's size takes over.
            gallery.key(Keycode::Tab, false);
            assert!(!gallery.status.is_empty());
            gallery.focus = Focus::Grid;
            gallery.key(Keycode::Right, false);
            gallery.key(Keycode::Left, false);
            assert!(gallery.status.is_empty());
        }
        gallery.fail("no room");
        let other = gallery.cell(1 - gallery.selected).unwrap();
        gallery.pointer(other.left + 2, other.top + 2, true);
        assert!(gallery.status.is_empty() && !gallery.error);
    }

    #[test]
    fn the_strip_says_how_to_take_a_screenshot_as_in_the_pop2_port() {
        let dir = tempfile::tempdir().unwrap();
        png(dir.path(), "Shot.png");
        let mut gallery = Gallery::new(dir.path().to_path_buf(), plain(2), true);
        let font = pop1mac::lettering::ours();
        let strip = |gallery: &Gallery, units: usize, spread: i32| {
            let mut pixels = vec![0; units * HEIGHT * 3];
            let mut canvas =
                Canvas::wide(&mut pixels, units, 0, WIDTH as i32 + spread, &font, &font);
            gallery.render(&mut canvas);
            drop(canvas);
            let strip = usize::from(pop1mac::screen::VIEW.bottom.unsigned_abs());
            let yellow: Vec<usize> = pixels[strip * units * 3..]
                .as_chunks::<3>()
                .0
                .iter()
                .enumerate()
                .filter(|(_, rgb)| **rgb == ui::TOAST)
                .map(|(i, _)| i % units)
                .collect();
            (yellow.iter().min().copied(), yellow.iter().max().copied())
        };
        let width = font.width(HINT) as usize;
        let (left, right) = strip(&gallery, WIDTH, 0);
        assert!(right.unwrap() <= WIDTH - 8 && left.unwrap() >= WIDTH - 8 - width);
        // A wide page keeps it at its own right edge.
        gallery.set_spread(ui::WIDE_SPREAD);
        let (_, right) = strip(&gallery, 711, ui::WIDE_SPREAD);
        assert!(right.unwrap() > WIDTH && right.unwrap() <= 711 - 8);
        // Asking before deleting covers it.
        gallery.set_spread(0);
        gallery.confirm = true;
        assert_eq!(strip(&gallery, WIDTH, 0), (None, None));
    }

    #[test]
    fn pictures_list_newest_first_and_read_only_when_shown() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..9 {
            png(dir.path(), &format!("Shot {i}.png"));
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
        let mut gallery = Gallery::new(dir.path().to_path_buf(), plain(2), true);
        assert_eq!(gallery.shots.len(), 9);
        assert_eq!(gallery.shots[0].name, "Shot 8.png");
        assert_eq!(short_date("17 Dec 2026  02:57"), "17 Dec 02:57");
        assert_eq!(spaced("PoP1_2026_1.png"), "PoP1 2026 1.png");
        // The page never waits for them: they come when they are ready.
        assert!(gallery.shots.iter().all(|s| s.small.is_none()));
        gallery.read_all();
        let read = |g: &Gallery| g.shots.iter().filter(|s| s.small.is_some()).count();
        assert_eq!(read(&gallery), 9);
        let photo = gallery.shots[0].whole().unwrap();
        assert_eq!((photo.width, photo.height), (WIDTH, HEIGHT));
        gallery.key(Keycode::End, false);
        assert_eq!(gallery.selected, 8);
        // It glides there: the last row ends at the foot of the page.
        assert_eq!(gallery.scroll.target(), 2 * ROW_HEIGHT);
        assert!(gallery.moving() && gallery.cell(0).is_some());
        gallery.scroll.settle();
        assert!(gallery.cell(0).is_none() && gallery.cell(8).is_some());
        assert_eq!(gallery.cell(4).unwrap().top, GRID_TOP);
        // The bar follows the pointer, and its release.
        let track = gallery.track();
        gallery.pointer(track.left, track.bottom - 4, true);
        assert!(gallery.holding());
        gallery.pointer(0, 0, false);
        assert_eq!((gallery.scroll.offset(), gallery.selected), (0, 8));
        gallery.release();
        assert!(!gallery.holding());
        gallery.wheel(-1.0);
        assert_eq!(gallery.scroll.target(), ROW_HEIGHT);
    }

    #[test]
    fn pictures_far_from_the_page_are_let_go_and_the_chosen_one_is_whole() {
        let dir = tempfile::tempdir().unwrap();
        let rgb = vec![90u8; WIDTH * HEIGHT * 12];
        for i in 0..40 {
            let saved = host::save_screenshot(dir.path(), rgb.clone(), WIDTH * 2).unwrap();
            let name = format!("Shot {i}.png");
            std::fs::rename(dir.path().join(saved), dir.path().join(name)).unwrap();
        }
        let mut gallery = Gallery::new(dir.path().to_path_buf(), plain(2), true);
        gallery.read_all();
        let full = |g: &Gallery| g.shots.iter().filter(|s| s.full.is_some()).count();
        assert_eq!(
            (gallery.shots[0].size, full(&gallery)),
            (Some((1280, 800)), 1)
        );
        assert_eq!(gallery.shots[0].small.as_ref().unwrap().width, WIDTH);
        // Another chosen shows its small copy until the whole is read.
        gallery.key(Keycode::Right, false);
        assert!(gallery.shots[1].whole().is_none() && gallery.shots[1].small.is_some());
        gallery.read_all();
        assert!(gallery.shots[1].whole().is_some());
        assert_eq!(full(&gallery), 1);
        // Read again, the folder keeps what was read.
        let before = gallery.shots[1].whole().unwrap().rgb.as_ptr();
        gallery.refresh(None, None, "");
        assert_eq!(gallery.shots[1].whole().unwrap().rgb.as_ptr(), before);
        gallery.key(Keycode::End, false);
        gallery.scroll.settle();
        gallery.settle();
        gallery.read_all();
        assert!(gallery.shots[0].small.is_none() && gallery.shots[39].full.is_some());
        let kept = gallery.shots.iter().filter(|s| s.small.is_some()).count();
        assert!(kept <= 2 * (3 * ROWS + 1), "{kept}");
    }

    #[test]
    fn delete_asks_first_and_size_changes_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        png(dir.path(), "One.png");
        let mut gallery = Gallery::new(dir.path().to_path_buf(), plain(1), false);
        assert!(matches!(gallery.key(Keycode::Delete, false), Reply::None));
        assert!(gallery.confirm);
        gallery.key(Keycode::Escape, false);
        assert!(!gallery.confirm && dir.path().join("One.png").exists());
        gallery.key(Keycode::Delete, false);
        gallery.key(Keycode::Return, false);
        assert!(!dir.path().join("One.png").exists());
        assert!(gallery.shots.is_empty());
        // Each choice is told at once, with the others as they were.
        let mut click = |rect: Rect| match gallery.pointer(rect.left + 2, rect.top + 2, true) {
            Reply::Command(Command::Shots(settings)) => settings,
            _ => panic!("nothing to keep"),
        };
        let settings = |scale, menus, filter| ShotSettings {
            scale,
            menus,
            filter,
        };
        assert_eq!(click(SIZES[2]), settings(3, false, false));
        assert_eq!(click(FILTER), settings(3, false, true));
        assert_eq!(click(MENUS), settings(3, true, true));
        assert_eq!(click(FILTER), settings(3, true, false));
        assert_eq!(click(SIZES[0]), settings(1, true, false));
        // The folder is another matter.
        gallery.refresh(Some(dir.path().join("Other")), None, "");
        assert_eq!(gallery.settings, settings(1, true, false));
        // What could not be written says so until the next choice.
        gallery.unsaved();
        assert!(gallery.error && gallery.status == "PNG options for this session only.");
        gallery.pointer(MENUS.left, MENUS.top, true);
        assert!(gallery.status.is_empty());
        assert!(matches!(gallery.key(Keycode::Escape, false), Reply::Back));
    }

    #[test]
    fn the_arrows_reach_both_boxes_and_the_file_keeps_them() {
        let dir = tempfile::tempdir().unwrap();
        let mut gallery = Gallery::new(dir.path().to_path_buf(), plain(4), true);
        gallery.key(Keycode::Up, false);
        assert_eq!(gallery.focus, Focus::Size(3));
        let mut seen = vec![gallery.focused().unwrap()];
        for (key, focus) in [
            (Keycode::Right, Focus::Menus),
            (Keycode::Right, Focus::Filter),
            (Keycode::Right, Focus::Filter),
            (Keycode::Up, Focus::Refresh),
        ] {
            gallery.key(key, false);
            assert_eq!(gallery.focus, focus);
            let target = gallery.focused().unwrap();
            if focus != Focus::Filter || seen.last() != Some(&target) {
                assert!(!seen.contains(&target), "{target:?}");
                seen.push(target);
            }
        }
        gallery.focus = Focus::Filter;
        let Reply::Command(Command::Shots(settings)) = gallery.key(Keycode::Return, false) else {
            panic!("nothing to keep");
        };
        // Another folder changes none of them.
        let other = tempfile::tempdir().unwrap();
        gallery.refresh(Some(other.path().to_path_buf()), None, "");
        assert_eq!(gallery.settings, settings);
        gallery.focus = Focus::Filter;
        gallery.key(Keycode::Left, false);
        assert_eq!(gallery.focus, Focus::Menus);
        gallery.key(Keycode::Left, false);
        assert_eq!(gallery.focus, Focus::Size(3));
        // Kept with the lines already there, and read back the same.
        let mut prefs = Preferences::parse("screenshot folder = D:/Shots\nscreenshot menus = on\n");
        let old = ShotSettings::read(&prefs);
        assert_eq!((old.scale, old.menus, old.filter), (1, true, false));
        assert_eq!(ShotSettings::read(&Preferences::default()), plain(1));
        settings.store(&mut prefs);
        prefs.write(dir.path()).unwrap();
        let read = Preferences::read(dir.path()).unwrap();
        assert_eq!(ShotSettings::read(&read), settings);
        assert_eq!((settings.scale, settings.filter), (4, true));
        assert_eq!(read.get("screenshot folder"), Some("D:/Shots"));
    }

    #[test]
    fn pictures_answer_a_click_and_the_rest_enter_too() {
        let dir = tempfile::tempdir().unwrap();
        let mut gallery = Gallery::new(dir.path().to_path_buf(), plain(2), true);
        let (x, y) = gallery.button_rects()[1].middle();
        assert_eq!(gallery.pointed(x, y), None, "nothing to delete");
        for name in ["One.png", "Two.png"] {
            png(dir.path(), name);
        }
        gallery.refresh(None, None, "");
        gallery.focus = Focus::Grid;
        let first = gallery.focused().unwrap();
        assert_eq!(first.answers, Answers::Click);
        gallery.key(Keycode::Right, false);
        let (x, y) = gallery.cell(1).unwrap().middle();
        assert_eq!(gallery.pointed(x, y), gallery.focused());
        assert_ne!(gallery.focused(), Some(first));
        let (x, y) = SIZES[2].middle();
        assert_eq!(gallery.pointed(x, y), Some(Target::new(0, 2)));
        gallery.key(Keycode::Delete, false);
        assert_eq!(gallery.focused(), Some(Target::new(1, 1)));
        assert_eq!(gallery.pointed(x, y), None);
    }

    #[test]
    fn captures_are_whole_multiples_of_the_picture() {
        let dir = tempfile::tempdir().unwrap();
        let mut rgb = vec![0u8; WIDTH * HEIGHT * 3];
        rgb[..3].copy_from_slice(&[200, 100, 50]);
        let rgb = host::enlarged(&rgb, WIDTH, 3);
        let name = host::save_screenshot(dir.path(), rgb, WIDTH * 3).unwrap();
        let (w, h, read) = host::load_png(&dir.path().join(name)).unwrap();
        assert_eq!((w, h), (WIDTH * 3, HEIGHT * 3));
        assert_eq!(&read[..9], &[200, 100, 50, 200, 100, 50, 200, 100, 50]);
        assert_eq!(&read[w * 3 * 2..w * 3 * 2 + 3], &[200, 100, 50]);
        assert_eq!(&read[9..12], &[0, 0, 0]);
    }
}
