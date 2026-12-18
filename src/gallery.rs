//! The F2 page: the screenshots in their folder, as the PoP2 port shows
//! them, with the size and the menus that F8 captures.
use crate::{
    host,
    menu::Command,
    saves,
    ui::{self, Align, Canvas, Cut, Photo, Rect},
};
use pop1mac::screen::{HEIGHT, WIDTH};
use sdl3::keyboard::Keycode;
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub struct Shot {
    pub path: PathBuf,
    pub name: String,
    date: String,
    bytes: u64,
    modified: SystemTime,
    /// The picture, read while it is on the page.
    photo: Option<Photo>,
    /// The picture could not be read.
    broken: bool,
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
                photo: None,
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

/// "17 Dec 02:57" as "17/12 02:57", for a narrow label.
fn numeric_date(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    match date.split_whitespace().collect::<Vec<_>>().as_slice() {
        [day, month, time] => match MONTHS.iter().position(|m| m == month) {
            Some(i) => format!("{day}/{:02} {time}", i + 1),
            None => date.to_string(),
        },
        _ => date.to_string(),
    }
}

/// The buttons along the bottom between the panel's margins. Short labels
/// share one width; a longer one gets what its lettering needs, so no
/// label is ever squeezed or cut.
fn button_rects(labels: [i32; 5], spread: i32) -> [Rect; 5] {
    const LEFT: i32 = 36;
    const RIGHT: i32 = 602;
    const GAP: i32 = 9;
    // A wide page's row reaches its right edge.
    let room = RIGHT + spread - LEFT - GAP * 4;
    // The most blank columns each side of a label, inside the outline,
    // that leave every label whole: a wide menu font gets fewer.
    let need = (4..=10)
        .rev()
        .map(|pad| labels.map(|w| w + 2 * pad + 2))
        .find(|need| need.iter().sum::<i32>() <= room);
    let mut widths = match need {
        Some(need) => {
            let total = |common: i32| need.iter().map(|&n| n.max(common)).sum::<i32>();
            let mut common = room / 5;
            while total(common) > room {
                common -= 1;
            }
            need.map(|n| n.max(common))
        }
        None => [room / 5; 5],
    };
    // The pixels left over go to the first buttons, so the row ends on
    // the margin.
    let mut spare = room - widths.iter().sum::<i32>();
    for width in &mut widths {
        if spare > 0 {
            *width += 1;
            spare -= 1;
        }
    }
    let (top, bottom) = (PANEL.bottom - 42, PANEL.bottom - 12);
    let mut left = LEFT;
    widths.map(|width| {
        let rect = Rect::new(left, top, left + width, bottom);
        left += width + GAP;
        rect
    })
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
    Refresh,
    Grid,
    Button(usize),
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
const REFRESH: Rect = Rect::new(503, 16, 603, 38);
const SIZES: [Rect; 4] = [
    Rect::new(84, 46, 122, 68),
    Rect::new(128, 46, 166, 68),
    Rect::new(172, 46, 210, 68),
    Rect::new(216, 46, 254, 68),
];
const MENUS: Rect = Rect::new(463, 46, 603, 68);
const GRID_LEFT: i32 = 36;
const GRID_TOP: i32 = 94;
const COLUMNS: usize = 2;
const ROWS: usize = 3;
const CELL: i32 = 104;
const ROW_HEIGHT: i32 = 80;
const THUMB: (i32, i32) = (96, 60);
/// A third column's cells on a wide page, as the PoP2 port's wide page
/// shows more columns: just wide enough for a date such as "28/11 23:58".
const WIDE_CELL: i32 = 98;
/// From how much wider (a 16:9 window) the page has its third column; the
/// preview gives the little room the column still needs.
const THIRD_COLUMN_FROM: i32 = ui::WIDE_SPREAD;
const PREVIEW: Rect = Rect::new(262, 94, 603, 307);
const DIALOG: Rect = Rect::centred(400, 166);

pub struct Gallery {
    folder: PathBuf,
    shots: Vec<Shot>,
    selected: usize,
    /// The first row shown.
    scroll: usize,
    focus: Focus,
    /// F8 saves pictures this many times the game's size.
    pub scale: usize,
    /// F8 keeps the menus and notices in the picture.
    pub with_menus: bool,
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
    pub fn new(folder: PathBuf, scale: usize, with_menus: bool, back_to_menu: bool) -> Self {
        let mut gallery = Self {
            shots: list(&folder),
            folder,
            selected: 0,
            scroll: 0,
            focus: Focus::Grid,
            scale: scale.clamp(1, 4),
            with_menus,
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
        gallery
    }

    /// The folder read again, choosing `select` if it is there.
    pub fn refresh(&mut self, folder: Option<PathBuf>, select: Option<&str>, status: &str) {
        if let Some(folder) = folder {
            self.folder = folder;
            self.selected = 0;
            self.scroll = 0;
        }
        let previous = self.shot().map(|s| s.path.clone());
        self.shots = list(&self.folder);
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

    fn cell_width(&self) -> i32 {
        if self.columns() > COLUMNS {
            WIDE_CELL
        } else {
            CELL
        }
    }

    fn grid_width(&self) -> i32 {
        self.columns() as i32 * self.cell_width()
    }

    /// Lay the page out `spread` units wider than the classic one, and read
    /// the pictures a column more shows.
    pub fn set_spread(&mut self, spread: i32) {
        if spread != self.spread.get() {
            self.spread.set(spread);
            self.settle();
        }
    }

    /// A picture's frame in its cell, no larger than on the classic page.
    fn thumb(&self) -> (i32, i32) {
        let width = (self.cell_width() - 8).min(THUMB.0);
        (width, width * THUMB.1 / THUMB.0)
    }

    /// The picture at the right edge, as large as on the classic page, or
    /// a little narrower beside a third column.
    fn preview(&self) -> Rect {
        let right = PREVIEW.right + self.spread.get();
        let beside =
            GRID_LEFT + self.grid_width() + (PREVIEW.left - GRID_LEFT - COLUMNS as i32 * CELL);
        let left = beside.max(right - PREVIEW.width());
        Rect::new(left, PREVIEW.top, right, PREVIEW.bottom)
    }

    fn dialog(&self) -> Rect {
        DIALOG.moved(self.spread.get() / 2)
    }

    /// Keep the chosen picture in sight and read the pictures on the page.
    fn settle(&mut self) {
        let row = self.selected / self.columns();
        if row < self.scroll {
            self.scroll = row;
        } else if row >= self.scroll + ROWS {
            self.scroll = row + 1 - ROWS;
        }
        self.scroll = self.scroll.min(self.rows().saturating_sub(ROWS));
        self.read_shown();
    }

    /// Read the pictures shown and let the others go.
    fn read_shown(&mut self) {
        let columns = self.columns();
        let first = self.scroll * columns;
        let shown = first..first + ROWS * columns;
        let selected = self.selected;
        for (i, shot) in self.shots.iter_mut().enumerate() {
            if shown.contains(&i) || i == selected {
                if shot.photo.is_none() && !shot.broken {
                    match host::load_png(&shot.path) {
                        Some((w, h, rgb)) => shot.photo = Some(Photo::new(w, h, rgb)),
                        None => shot.broken = true,
                    }
                }
            } else {
                shot.photo = None;
            }
        }
    }

    pub fn wheel(&mut self, steps: i32) {
        let most = self.rows().saturating_sub(ROWS) as i32;
        self.scroll = (self.scroll as i32 - steps).clamp(0, most) as usize;
        self.read_shown();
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

    fn set_scale(&mut self, scale: usize) -> Reply {
        self.scale = scale;
        Reply::Command(Command::ShotSettings(self.scale, self.with_menus))
    }

    fn toggle_menus(&mut self) -> Reply {
        self.with_menus = !self.with_menus;
        Reply::Command(Command::ShotSettings(self.scale, self.with_menus))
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
            Focus::Size(i) => self.set_scale(i + 1),
            Focus::Menus => self.toggle_menus(),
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
        let header = |gallery: &Self| Focus::Size(gallery.scale - 1);
        match key {
            Keycode::Escape => return Reply::Back,
            Keycode::Delete if self.shot().is_some() => return self.press(Button::Delete),
            Keycode::Return | Keycode::KpEnter | Keycode::Space => return self.activate(),
            Keycode::F5 => self.refresh(None, None, ""),
            Keycode::Tab => {
                let order = |f: Focus| match f {
                    Focus::Size(_) | Focus::Menus | Focus::Refresh => 0,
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
                Focus::Size(_) | Focus::Menus => self.focus = Focus::Refresh,
            },
            Keycode::Down => match self.focus {
                Focus::Refresh => self.focus = header(self),
                Focus::Size(_) | Focus::Menus if !self.shots.is_empty() => self.focus = Focus::Grid,
                Focus::Size(_) | Focus::Menus => self.focus = Focus::Button(BUTTONS.len() - 1),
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
                    Focus::Menus if !right => Focus::Size(3),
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
        self.settle();
        Reply::None
    }

    fn cell(&self, index: usize) -> Option<Rect> {
        let columns = self.columns();
        let row = (index / columns)
            .checked_sub(self.scroll)
            .filter(|&r| r < ROWS)?;
        let left = GRID_LEFT + (index % columns) as i32 * self.cell_width();
        let top = GRID_TOP + row as i32 * ROW_HEIGHT;
        let (width, height) = self.thumb();
        Some(Rect::new(left, top, left + width + 1, top + height + 1))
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
        if self.confirm {
            if let Some(i) = self.dialog_buttons().iter().position(|r| r.contains(x, y)) {
                self.dialog_focus = i;
                if click {
                    if i == 1 {
                        return self.delete();
                    }
                    self.confirm = false;
                }
            }
            return Reply::None;
        }
        if !click {
            if let Some(i) = self.button_rects().iter().position(|r| r.contains(x, y)) {
                self.focus = Focus::Button(i);
            }
            return Reply::None;
        }
        if let Some(i) = SIZES.iter().position(|r| r.contains(x, y)) {
            self.focus = Focus::Size(i);
            return self.set_scale(i + 1);
        }
        let spread = self.spread.get();
        if MENUS.moved(spread).contains(x, y) {
            self.focus = Focus::Menus;
            return self.toggle_menus();
        }
        if REFRESH.moved(spread).contains(x, y) {
            self.focus = Focus::Refresh;
            self.refresh(None, None, "");
            return Reply::None;
        }
        if let Some(index) = (self.scroll * self.columns()..self.shots.len())
            .find(|&i| self.cell(i).is_some_and(|r| r.contains(x, y)))
        {
            self.selected = index;
            self.focus = Focus::Grid;
            self.settle();
            return Reply::None;
        }
        if let Some(i) = self.button_rects().iter().position(|r| r.contains(x, y)) {
            self.focus = Focus::Button(i);
            return self.press(BUTTONS[i]);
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
        let (refresh, menus, preview) =
            (REFRESH.moved(spread), MENUS.moved(spread), self.preview());
        let (columns, cell) = (self.columns(), self.cell_width());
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
        canvas.text(&count, refresh.left - 12, 22, ui::MUTED, Align::Right, None);
        canvas.button(refresh, "Refresh", self.lit(Focus::Refresh));
        canvas.text("Size", 36, 52, ui::MUTED, Align::Left, None);
        for (i, rect) in SIZES.into_iter().enumerate() {
            let chosen = self.scale == i + 1;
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
            let (x, y) = rect.middle();
            canvas.text_middle(&format!("{}x", i + 1), x, y, ui::TEXT, rect.width() - 6);
        }
        let size = format!("{} x {}", WIDTH * self.scale, HEIGHT * self.scale);
        canvas.text(&size, SIZES[3].right + 14, 52, ui::MUTED, Align::Left, None);
        canvas.rectangle(
            menus,
            if self.lit(Focus::Menus) {
                ui::SELECTED
            } else {
                ui::ROW
            },
            if self.lit(Focus::Menus) {
                ui::ACCENT
            } else {
                ui::ROW_EDGE
            },
        );
        canvas.check(menus.left + 10, menus.top + 6, self.with_menus);
        canvas.text(
            "With menus",
            menus.left + 28,
            52,
            ui::TEXT,
            Align::Left,
            None,
        );
        let path = self.folder.to_string_lossy().replace('\\', "/");
        let path = canvas.fit(&path, 567 + spread, Cut::Middle);
        canvas.text(&path, 36, 76, ui::MUTED, Align::Left, None);

        let first = self.scroll * columns;
        for index in first..(first + ROWS * columns).min(self.shots.len()) {
            let Some(rect) = self.cell(index) else {
                continue;
            };
            let shot = &self.shots[index];
            let chosen = index == self.selected;
            let edge = if chosen && self.lit(Focus::Grid) {
                ui::ACCENT
            } else if chosen {
                ui::ACTIVE
            } else {
                ui::ROW_EDGE
            };
            canvas.rectangle(rect, ui::WELL, edge);
            let inside = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
            self.picture(canvas, shot, inside);
            let colour = if chosen { ui::ACTIVE } else { ui::MUTED };
            // "17/12 19:37" where "17 Dec 19:37" would not fit.
            let date = if canvas.text_width(&shot.date) <= cell - 6 {
                shot.date.clone()
            } else {
                numeric_date(&shot.date)
            };
            canvas.text(
                &date,
                rect.left,
                rect.bottom + 4,
                colour,
                Align::Left,
                Some(cell - 6),
            );
        }
        if self.shots.is_empty() {
            canvas.text(
                "No screenshots yet",
                (GRID_LEFT + grid_right) / 2,
                GRID_TOP + 60,
                ui::MUTED,
                Align::Centre,
                None,
            );
            canvas.text(
                "Take one with F8",
                (GRID_LEFT + grid_right) / 2,
                GRID_TOP + 82,
                ui::MUTED,
                Align::Centre,
                None,
            );
        }
        // The scroll bar beside the pictures.
        let rows = self.rows();
        if rows > ROWS {
            let track = Rect::new(
                grid_right,
                GRID_TOP,
                grid_right + 3,
                GRID_TOP + ROWS as i32 * ROW_HEIGHT - 14,
            );
            canvas.fill(track, ui::RULE);
            let length = track.bottom - track.top;
            let thumb = (length * ROWS as i32 / rows as i32).max(10);
            let top = track.top + (length - thumb) * self.scroll as i32 / (rows - ROWS) as i32;
            canvas.fill(
                Rect::new(track.left, top, track.right, top + thumb),
                ui::MUTED,
            );
        }

        canvas.rectangle(preview, ui::WELL, ui::ROW_EDGE);
        if let Some(shot) = self.shot() {
            let inside = Rect::new(
                preview.left + 1,
                preview.top + 1,
                preview.right - 1,
                preview.bottom - 1,
            );
            self.picture(canvas, shot, inside);
            let y = preview.bottom + 6;
            let kb = shot.bytes.div_ceil(1024);
            // The name comes first: the details give way to it, the weight
            // before the size, before it is ever cut.
            let mut options = match &shot.photo {
                Some(photo) => vec![
                    format!("{} x {}   {kb} KB", photo.width, photo.height),
                    format!("{}x{}  {kb} KB", photo.width, photo.height),
                    format!("{} x {}", photo.width, photo.height),
                ],
                None => vec![format!("{kb} KB")],
            };
            options.push(String::new());
            let line = preview.right - preview.left;
            let room = |details: &str| line - canvas.text_width(details) - 12;
            let details = options
                .iter()
                .find(|d| canvas.text_width(&shot.name) <= room(d))
                .unwrap_or(&options[0])
                .clone();
            let name = canvas.fit(&shot.name, room(&details), Cut::Middle);
            canvas.text(&name, preview.left, y, ui::ACCENT, Align::Left, None);
            canvas.text(&details, preview.right, y, ui::MUTED, Align::Right, None);
        }
        if !self.status.is_empty() {
            let colour = if self.error { ui::ERROR } else { ui::ACCENT };
            canvas.text(
                &self.status,
                36,
                PANEL.bottom - 62,
                colour,
                Align::Left,
                Some(preview.left - 48),
            );
        }
        self.buttons.set(button_rects(
            BUTTONS.map(|button| canvas.text_width(self.label(button))),
            spread,
        ));
        for (i, (rect, button)) in self.button_rects().into_iter().zip(BUTTONS).enumerate() {
            let label = self.label(button);
            canvas.button(rect, label, self.lit(Focus::Button(i)));
            if !self.enabled(button) {
                let (x, y) = rect.middle();
                canvas.rectangle(rect, ui::ROW, ui::ROW_EDGE_SOFT);
                canvas.text_middle(label, x, y, ui::MUTED, rect.width() - 12);
            }
        }
        if self.confirm {
            self.render_confirm(canvas);
        } else {
            hint(canvas, spread);
        }
    }

    /// A picture fitted inside `rect`, keeping its shape.
    fn picture(&self, canvas: &mut Canvas<'_>, shot: &Shot, rect: Rect) {
        let (width, height) = (rect.right - rect.left + 1, rect.bottom - rect.top + 1);
        match &shot.photo {
            Some(photo) => {
                let (pw, ph) = (photo.width as i32, photo.height as i32);
                let (w, h) = if pw * height > ph * width {
                    (width, (ph * width / pw).max(1))
                } else {
                    ((pw * height / ph).max(1), height)
                };
                let left = rect.left + (width - w) / 2;
                let top = rect.top + (height - h) / 2;
                canvas.photo(Rect::new(left, top, left + w - 1, top + h - 1), photo);
            }
            None => {
                let (x, y) = rect.middle();
                let text = if shot.broken { "Unreadable" } else { "" };
                canvas.text_middle(text, x, y, ui::ERROR, width - 8);
            }
        }
    }

    fn render_confirm(&self, canvas: &mut Canvas<'_>) {
        let dialog = self.dialog();
        canvas.dim(140);
        canvas.panel(dialog);
        let middle = (dialog.left + dialog.right) / 2;
        canvas.heading(
            "Delete screenshot?",
            middle,
            dialog.top + 20,
            ui::ACCENT,
            Align::Centre,
        );
        let name = self.shot().map_or("", |s| s.name.as_str());
        canvas.text(
            name,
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

    fn png(folder: &Path, name: &str) {
        let rgb = vec![90u8; WIDTH * HEIGHT * 3];
        let saved = host::save_screenshot(folder, &rgb, WIDTH, 1).unwrap();
        std::fs::rename(folder.join(saved), folder.join(name)).unwrap();
    }

    #[test]
    fn the_bottom_buttons_give_every_label_its_whole_width() {
        for labels in [[42, 52, 98, 118, 106], [47, 57, 105, 123, 111], [0; 5]] {
            let rects = button_rects(labels, 0);
            assert_eq!((rects[0].left, rects[4].right), (36, 602));
            for (rect, label) in rects.iter().zip(labels) {
                assert!(rect.width() > label + 8, "{rect:?} {label}");
            }
            for pair in rects.windows(2) {
                assert_eq!(pair[1].left - pair[0].right, 9);
            }
        }
        // Labels of one length share one width.
        let rects = button_rects([42, 42, 98, 118, 106], 0);
        assert!(rects[0].width().abs_diff(rects[1].width()) <= 1);
        assert_eq!(numeric_date("17 Dec 02:57"), "17/12 02:57");
        assert_eq!(numeric_date("3 Jan 10:00"), "3/01 10:00");
    }

    #[test]
    fn a_wide_page_has_a_column_more_and_its_controls_at_the_right_edge() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..9 {
            png(dir.path(), &format!("Shot {i}.png"));
        }
        let mut gallery = Gallery::new(dir.path().to_path_buf(), 2, false, true);
        let read = |g: &Gallery| g.shots.iter().filter(|s| s.photo.is_some()).count();
        assert_eq!((gallery.columns(), read(&gallery)), (2, ROWS * 2));
        // A window between the game's shape and 16:9 keeps two columns.
        gallery.set_spread(40);
        assert_eq!(gallery.columns(), 2);
        assert_eq!(gallery.preview(), PREVIEW.moved(40));
        // 16:9 reads the pictures a third column shows.
        gallery.set_spread(ui::WIDE_SPREAD);
        assert_eq!((gallery.columns(), read(&gallery)), (3, ROWS * 3));
        let preview = gallery.preview();
        assert_eq!(preview.right, PREVIEW.right + ui::WIDE_SPREAD);
        assert!(preview.left > gallery.cell(2).unwrap().right);
        assert!(preview.width() > PREVIEW.width() * 9 / 10);
        // A date fits under each picture.
        let font = pop1mac::lettering::ours();
        assert!(i32::from(font.width("28/11 23:58")) <= gallery.cell_width() - 6);
        // Keys move by the columns shown.
        gallery.key(Keycode::Down, false);
        assert_eq!(gallery.selected, 3);
    }

    #[test]
    fn the_strip_says_how_to_take_a_screenshot_as_in_the_pop2_port() {
        let dir = tempfile::tempdir().unwrap();
        png(dir.path(), "Shot.png");
        let mut gallery = Gallery::new(dir.path().to_path_buf(), 2, false, true);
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
        let mut gallery = Gallery::new(dir.path().to_path_buf(), 2, false, true);
        assert_eq!(gallery.shots.len(), 9);
        assert_eq!(gallery.shots[0].name, "Shot 8.png");
        assert_eq!(short_date("17 Dec 2026  02:57"), "17 Dec 02:57");
        let read = |g: &Gallery| g.shots.iter().filter(|s| s.photo.is_some()).count();
        assert_eq!(read(&gallery), ROWS * COLUMNS);
        let photo = gallery.shots[0].photo.as_ref().unwrap();
        assert_eq!((photo.width, photo.height), (WIDTH, HEIGHT));
        gallery.key(Keycode::End, false);
        assert_eq!(gallery.selected, 8);
        assert_eq!(gallery.scroll, 2);
        assert!(gallery.shots[0].photo.is_none());
        // Rows 2 to 4: pictures 4 to 8.
        assert_eq!(read(&gallery), 5);
    }

    #[test]
    fn delete_asks_first_and_size_changes_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        png(dir.path(), "One.png");
        let mut gallery = Gallery::new(dir.path().to_path_buf(), 1, false, false);
        assert!(matches!(gallery.key(Keycode::Delete, false), Reply::None));
        assert!(gallery.confirm);
        gallery.key(Keycode::Escape, false);
        assert!(!gallery.confirm && dir.path().join("One.png").exists());
        gallery.key(Keycode::Delete, false);
        gallery.key(Keycode::Return, false);
        assert!(!dir.path().join("One.png").exists());
        assert!(gallery.shots.is_empty());
        let reply = gallery.pointer(SIZES[2].left + 2, SIZES[2].top + 2, true);
        assert!(matches!(
            reply,
            Reply::Command(Command::ShotSettings(3, false))
        ));
        let reply = gallery.pointer(MENUS.left + 2, MENUS.top + 2, true);
        assert!(matches!(
            reply,
            Reply::Command(Command::ShotSettings(3, true))
        ));
        assert!(matches!(gallery.key(Keycode::Escape, false), Reply::Back));
    }

    #[test]
    fn captures_are_whole_multiples_of_the_picture() {
        let dir = tempfile::tempdir().unwrap();
        let mut rgb = vec![0u8; WIDTH * HEIGHT * 3];
        rgb[..3].copy_from_slice(&[200, 100, 50]);
        let name = host::save_screenshot(dir.path(), &rgb, WIDTH, 3).unwrap();
        let (w, h, read) = host::load_png(&dir.path().join(name)).unwrap();
        assert_eq!((w, h), (WIDTH * 3, HEIGHT * 3));
        assert_eq!(&read[..9], &[200, 100, 50, 200, 100, 50, 200, 100, 50]);
        assert_eq!(&read[w * 3 * 2..w * 3 * 2 + 3], &[200, 100, 50]);
        assert_eq!(&read[9..12], &[0, 0, 0]);
    }
}
