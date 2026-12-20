//! F3: the level map of the Developer Tools, laid out as in the PoP2
//! port's 0.8 release. A toolbar with a way back, the level and its
//! arrows and the room numbers; the map; and Return, Go and Resume.
//! Clicking a room starts the level there. The page is drawn at the
//! window's own resolution: the lettering and the controls on a grid of
//! page units 400 to the window's height, the rooms as sharp as the window
//! allows. A development tool, not part of the Macintosh game.
use crate::ui::{self, Cut, Target};
use pop1mac::{
    data::GameData,
    font::Font,
    map::{self, PAGES, Pictures, ROOM_HEIGHT, ROOM_PITCH, ROOM_WIDTH, Spot},
    screen::{Screen, WIDTH},
    session::{Mode, Session},
};
use sdl3::{
    keyboard::Keycode,
    pixels::{Color, PixelFormat},
    render::{BlendMode, FRect, ScaleMode, Texture, TextureCreator, WindowCanvas},
    video::WindowContext,
};
use std::collections::HashMap;

/// The page is as tall as the game's picture and at least as wide; a
/// window wider than that makes the page wider, the map growing with it.
const PAGE_HEIGHT: i32 = 400;
const PAGE_WIDTH: i32 = 640;

// The PoP2 port's neutral menu colours.
const RULE: [u8; 3] = [0x38, 0x38, 0x38];
const FIELD: [u8; 3] = [0x22, 0x22, 0x22];
const FIELD_LIT: [u8; 3] = [0x30, 0x30, 0x30];
const EDGE: [u8; 3] = [0x62, 0x62, 0x62];
const GOLD: [u8; 3] = [0xf4, 0xd8, 0x73];
const TEXT: [u8; 3] = [0xee, 0xee, 0xee];
const DIM: [u8; 3] = [0x77, 0x77, 0x77];
const WELL: [u8; 3] = [0x12, 0x12, 0x12];
const BOX_EDGE: [u8; 3] = [0xb9, 0xb9, 0xb9];
const TIP: [u8; 3] = [0x18, 0x18, 0x18];
const LIST_LIT: [u8; 3] = [0x45, 0x45, 0x45];
// The map's marks.
const CURRENT: [u8; 3] = [0x63, 0xc8, 0xe5];
const START: [u8; 3] = [127, 223, 170];
const END: [u8; 3] = [255, 157, 122];
/// Room numbers in cream with a dark outline.
const NUMBER: [u8; 3] = [243, 230, 196];
const NUMBER_OUTLINE: [u8; 4] = [10, 9, 8, 205];
const NUMBERS_LABEL: &str = "Room numbers";
/// Rows of the level list.
const OPTION_HEIGHT: i32 = 19;

/// Where the map's targets begin: after every menu page's, then its
/// controls, the level list's rows and the rooms.
const MAP_LAYER: usize = 1000;
const OPTIONS: usize = 100;
const ROOMS: usize = 1000;

fn room_item(room: Spot) -> usize {
    usize::from(room.level) * 100 + usize::from(room.room)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control {
    Back,
    Previous,
    Level,
    Next,
    Numbers,
    Map,
    Return,
    Go,
    Resume,
}

/// The order Tab takes, as on the page.
const ORDER: [Control; 9] = [
    Control::Back,
    Control::Previous,
    Control::Level,
    Control::Next,
    Control::Numbers,
    Control::Map,
    Control::Return,
    Control::Go,
    Control::Resume,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Close,
    /// Back to the Developer Tools page.
    Tools,
    /// Start the level in the room.
    Teleport(u8, u8),
    /// Show another page.
    Level(u8),
    /// The room numbers were switched on or off.
    Numbers,
}

impl Action {
    fn teleport(spot: Spot) -> Self {
        Self::Teleport(spot.level, spot.room)
    }
}

/// A rectangle in page units. It is drawn over `left..=right` and
/// `top..=bottom`, as the PoP2 port draws its controls, and answers for
/// the points `left..right` and `top..bottom`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Area {
    const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    fn contains(self, x: f32, y: f32) -> bool {
        x >= self.left as f32
            && x < self.right as f32
            && y >= self.top as f32
            && y < self.bottom as f32
    }

    fn middle(self) -> i32 {
        (self.left + self.right) / 2
    }
}

/// Where everything goes in a window of a given size, in output pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Geometry {
    /// Output pixels to a page unit.
    unit: f32,
    /// The page's corner in the window.
    ox: f32,
    oy: f32,
    /// Page units across.
    page: i32,
    map: FRect,
    /// Output pixels per pixel of a room picture.
    zoom: f32,
}

impl Geometry {
    fn x(&self, units: i32) -> f32 {
        (self.ox + units as f32 * self.unit).round()
    }

    fn y(&self, units: i32) -> f32 {
        (self.oy + units as f32 * self.unit).round()
    }

    /// The output pixels of an area, its right and bottom edges included.
    /// Every unit lands on the same grid, so strokes stay even.
    fn rect(&self, a: Area) -> FRect {
        let (left, top) = (self.x(a.left), self.y(a.top));
        FRect::new(
            left,
            top,
            self.x(a.right + 1) - left,
            self.y(a.bottom + 1) - top,
        )
    }

    /// Page units under an output point.
    fn units(&self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.ox) / self.unit, (y - self.oy) / self.unit)
    }

    /// Output pixels for a fine line on the map.
    fn line(&self) -> f32 {
        (self.unit * 0.75).round().max(1.0)
    }
}

pub struct DevMap {
    /// The page shown: the level, or level 12 for levels 12 and 13.
    pub level: u8,
    ground: [u8; 3],
    pictures: Pictures,
    selectable: Vec<Spot>,
    /// The room under the pointer.
    hover: Option<Spot>,
    /// The room Go starts in, chosen with the arrows or the pointer.
    selected: Option<Spot>,
    /// The arrows chose `selected`: it is outlined in white.
    keyboard: bool,
    /// The level and room of the game in progress.
    live: Option<Spot>,
    /// For each level, the room to return to.
    returns: Vec<Option<u8>>,
    /// Every room shows its number and its edges.
    pub numbers: bool,
    focus: Control,
    /// The control under the pointer.
    hovered: Option<Control>,
    /// The level list is open, with this level lit.
    dropdown: Option<u8>,
}

impl DevMap {
    /// Open on the level being played, or on the one shown last.
    pub fn open(
        data: &GameData,
        session: &Session,
        last: u8,
        numbers: bool,
    ) -> Result<Self, String> {
        let live = (session.mode == Mode::Playing && !session.in_trial())
            .then_some(Spot::new(session.game.number, session.game.player.room))
            .filter(|spot| map::page_of(spot.level).is_some());
        let level = map::page_of(live.map_or(last, |spot| spot.level)).unwrap_or(PAGES[0]);
        let ground = crate::frames::backdrop(level, data.level_colours);
        let pictures = Pictures::render_on(data, level, ground)?;
        let returns = (0..=PAGES[PAGES.len() - 1])
            .map(|level| session.game.return_room(level))
            .collect();
        Ok(Self::new(
            ground,
            level,
            selectable(data, &pictures),
            pictures,
            live,
            returns,
            numbers,
        ))
    }

    fn new(
        ground: [u8; 3],
        level: u8,
        selectable: Vec<Spot>,
        pictures: Pictures,
        live: Option<Spot>,
        returns: Vec<Option<u8>>,
        numbers: bool,
    ) -> Self {
        Self {
            ground,
            level,
            pictures,
            selectable,
            hover: None,
            selected: None,
            keyboard: false,
            live,
            returns,
            numbers,
            focus: Control::Map,
            hovered: None,
            dropdown: None,
        }
    }

    pub fn set_level(&mut self, data: &GameData, level: u8) -> Result<(), String> {
        if level == self.level || !PAGES.contains(&level) {
            return Ok(());
        }
        let ground = crate::frames::backdrop(level, data.level_colours);
        self.pictures = Pictures::render_on(data, level, ground)?;
        self.ground = ground;
        self.selectable = selectable(data, &self.pictures);
        self.level = level;
        self.hover = None;
        self.selected = None;
        self.keyboard = false;
        Ok(())
    }

    fn live_room(&self) -> Option<Spot> {
        self.live
            .filter(|spot| map::page_of(spot.level) == Some(self.level))
    }

    /// The room the Prince last began again from: on level 12's page, in
    /// the level being played, else in the later level.
    fn return_room(&self) -> Option<Spot> {
        let live = self.live_room().map(|spot| spot.level);
        let mut levels: Vec<u8> = (self.level..=self.level + 1)
            .filter(|&level| map::page_of(level) == Some(self.level))
            .collect();
        levels.sort_by_key(|&level| (Some(level) != live, std::cmp::Reverse(level)));
        levels
            .into_iter()
            .filter_map(|level| {
                let room = self.returns.get(usize::from(level)).copied().flatten()?;
                Some(Spot::new(level, room))
            })
            .find(|spot| self.selectable.contains(spot))
    }

    /// Where Go starts: the room chosen, else the Prince's, else the start.
    fn destination(&self) -> Option<Spot> {
        self.selected
            .or(self.live_room())
            .or(Some(self.pictures.layout.start))
            .filter(|room| self.selectable.contains(room))
    }

    fn area(page: i32, control: Control) -> Area {
        let middle = page / 2;
        match control {
            Control::Back => Area::new(12, 14, 38, 40),
            Control::Previous => Area::new(middle - 126, 14, middle - 100, 40),
            Control::Level => Area::new(middle - 92, 14, middle + 92, 40),
            Control::Next => Area::new(middle + 100, 14, middle + 126, 40),
            Control::Numbers => Area::new(page - 177, 14, page - 12, 40),
            Control::Map => Area::new(12, 52, page - 12, 346),
            Control::Return => Area::new(12, 364, 308, 388),
            Control::Go => Area::new(page - 196, 364, page - 120, 388),
            Control::Resume => Area::new(page - 112, 364, page - 12, 388),
        }
    }

    /// The level list's row for a level, below the level's box.
    fn option_area(page: i32, index: i32) -> Area {
        let field = Self::area(page, Control::Level);
        let top = field.bottom + index * OPTION_HEIGHT;
        Area::new(field.left, top, field.right, top + OPTION_HEIGHT)
    }

    fn levels() -> i32 {
        PAGES.len() as i32
    }

    fn geometry(&self, output: (u32, u32)) -> Geometry {
        let (width, height) = (output.0.max(1) as f32, output.1.max(1) as f32);
        let unit = (width / PAGE_WIDTH as f32).min(height / PAGE_HEIGHT as f32);
        let page = ((width / unit + 0.01).floor() as i32).max(PAGE_WIDTH);
        let ox = ((width - page as f32 * unit) / 2.0).round().max(0.0);
        let oy = ((height - PAGE_HEIGHT as f32 * unit) / 2.0)
            .round()
            .max(0.0);
        let mut g = Geometry {
            unit,
            ox,
            oy,
            page,
            map: FRect::new(0.0, 0.0, 1.0, 1.0),
            zoom: 1.0,
        };
        let area = g.rect(Self::area(page, Control::Map));
        let p = &self.pictures;
        let zoom = (area.w / p.width as f32).min(area.h / p.height as f32);
        let (w, h) = (p.width as f32 * zoom, p.height as f32 * zoom);
        g.map = FRect::new(
            (area.x + (area.w - w) / 2.0).round(),
            (area.y + (area.h - h) / 2.0).round(),
            w.round().max(1.0),
            h.round().max(1.0),
        );
        g.zoom = zoom;
        g
    }

    /// How many units the page is across in an output of this size.
    pub fn across(&self, output: (u32, u32)) -> usize {
        self.geometry(output).page as usize
    }

    /// How many of the output's pixels the page is down.
    pub fn down(&self, output: (u32, u32)) -> usize {
        (PAGE_HEIGHT as f32 * self.geometry(output).unit).round() as usize
    }

    /// The part of the map a room answers for. Rooms in a column share
    /// the six lines of floor between them, so each takes half.
    fn room_rect(&self, g: &Geometry, room: Spot) -> Option<FRect> {
        let cell = self.pictures.layout.cell(room)?;
        let overlap = (ROOM_HEIGHT - ROOM_PITCH) as f32 / 2.0;
        Some(FRect::new(
            g.map.x + (f32::from(cell.column) * ROOM_WIDTH as f32 * g.zoom).round(),
            g.map.y + ((f32::from(cell.row) * ROOM_PITCH as f32 + overlap) * g.zoom).round(),
            (ROOM_WIDTH as f32 * g.zoom).round(),
            (ROOM_PITCH as f32 * g.zoom).round(),
        ))
    }

    fn room_at(&self, g: &Geometry, x: f32, y: f32) -> Option<Spot> {
        self.pictures
            .layout
            .cells
            .iter()
            .map(|c| c.spot)
            .filter(|room| self.selectable.contains(room))
            .find(|&room| self.room_rect(g, room).is_some_and(|r| inside(r, x, y)))
    }

    fn enabled(&self, control: Control) -> bool {
        match control {
            Control::Previous => map::page_step(self.level, -1).is_some(),
            Control::Next => map::page_step(self.level, 1).is_some(),
            Control::Return => self.return_room().is_some(),
            Control::Go => self.destination().is_some(),
            _ => true,
        }
    }

    fn level_action(&self, delta: isize) -> Option<Action> {
        map::page_step(self.level, delta).map(Action::Level)
    }

    fn activate(&mut self, control: Control) -> Option<Action> {
        if !self.enabled(control) {
            return None;
        }
        match control {
            Control::Back => Some(Action::Tools),
            Control::Previous => self.level_action(-1),
            Control::Next => self.level_action(1),
            Control::Level => {
                self.dropdown = Some(self.level);
                None
            }
            Control::Numbers => {
                self.numbers = !self.numbers;
                Some(Action::Numbers)
            }
            Control::Map | Control::Go => self.destination().map(Action::teleport),
            Control::Return => self.return_room().map(Action::teleport),
            Control::Resume => Some(Action::Close),
        }
    }

    /// The level list's row under a point, in page units.
    fn option_at(&self, page: i32, x: f32, y: f32) -> Option<u8> {
        (0..Self::levels())
            .find(|&i| Self::option_area(page, i).contains(x, y))
            .map(|i| PAGES[i as usize])
    }

    fn control_at(&self, page: i32, x: f32, y: f32) -> Option<Control> {
        ORDER
            .into_iter()
            .find(|&c| self.enabled(c) && Self::area(page, c).contains(x, y))
    }

    /// For the menus' sounds: the level shown sets its rooms apart.
    fn target(&self, item: usize) -> Option<Target> {
        Some(Target::new(MAP_LAYER + usize::from(self.level), item))
    }

    /// What the pointer would press at a point, if anything.
    pub fn pointed(&self, output: (u32, u32), x: f32, y: f32) -> Option<Target> {
        let g = self.geometry(output);
        let (ux, uy) = g.units(x, y);
        if self.dropdown.is_some() {
            return self.target(OPTIONS + usize::from(self.option_at(g.page, ux, uy)?));
        }
        match self.control_at(g.page, ux, uy)? {
            Control::Map => self.target(ROOMS + room_item(self.room_at(&g, x, y)?)),
            control => self.target(control as usize),
        }
    }

    /// What Enter would press now, if anything.
    pub fn focused(&self) -> Option<Target> {
        match (self.dropdown, self.focus) {
            (Some(level), _) => self.target(OPTIONS + usize::from(level)),
            (None, Control::Map) => self.target(ROOMS + room_item(self.destination()?)),
            (None, control) => self.target(control as usize),
        }
    }

    /// The pointer moved or clicked, in output pixels.
    pub fn pointer(&mut self, output: (u32, u32), x: f32, y: f32, click: bool) -> Option<Action> {
        let g = self.geometry(output);
        let (ux, uy) = g.units(x, y);
        if let Some(lit) = self.dropdown {
            let option = self.option_at(g.page, ux, uy);
            if click {
                self.dropdown = None;
                return option
                    .filter(|&level| level != self.level)
                    .map(Action::Level);
            }
            self.dropdown = Some(option.unwrap_or(lit));
            return None;
        }
        self.hovered = self.control_at(g.page, ux, uy);
        self.hover = (self.hovered == Some(Control::Map))
            .then(|| self.room_at(&g, x, y))
            .flatten();
        if let Some(control) = self.hovered {
            self.focus = control;
            self.keyboard = false;
        }
        if !click {
            return None;
        }
        if let Some(room) = self.hover {
            self.selected = Some(room);
            return Some(Action::teleport(room));
        }
        match self.hovered? {
            Control::Map => None,
            control => self.activate(control),
        }
    }

    pub fn leave(&mut self) {
        self.hover = None;
        self.hovered = None;
    }

    fn cycle(&mut self, step: isize) {
        let at = ORDER.iter().position(|&c| c == self.focus).unwrap_or(0) as isize;
        for i in 1..=ORDER.len() as isize {
            let next = ORDER[(at + step * i).rem_euclid(ORDER.len() as isize) as usize];
            if self.enabled(next) {
                self.focus = next;
                return;
            }
        }
    }

    pub fn key(&mut self, key: Keycode, shift: bool) -> Option<Action> {
        self.hovered = None;
        if let Some(lit) = self.dropdown {
            let (first, last) = (PAGES[0], PAGES[PAGES.len() - 1]);
            match key {
                Keycode::Escape | Keycode::Tab | Keycode::Backspace => self.dropdown = None,
                Keycode::Up | Keycode::Left => {
                    self.dropdown = Some(map::page_step(lit, -1).unwrap_or(last));
                }
                Keycode::Down | Keycode::Right => {
                    self.dropdown = Some(map::page_step(lit, 1).unwrap_or(first));
                }
                Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                    self.dropdown = None;
                    return (lit != self.level).then_some(Action::Level(lit));
                }
                Keycode::F3 => return Some(Action::Close),
                _ => (),
            }
            return None;
        }
        let step = match key {
            Keycode::F3 => return Some(Action::Close),
            Keycode::Escape | Keycode::Backspace => return Some(Action::Tools),
            Keycode::N => return self.activate(Control::Numbers),
            Keycode::PageUp | Keycode::Comma => return self.level_action(-1),
            Keycode::PageDown | Keycode::Period => return self.level_action(1),
            Keycode::Tab => {
                self.cycle(if shift { -1 } else { 1 });
                return None;
            }
            Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                return self.activate(self.focus);
            }
            Keycode::Left | Keycode::Right if self.focus == Control::Level => {
                return self.level_action(if key == Keycode::Left { -1 } else { 1 });
            }
            Keycode::Up | Keycode::Down if self.focus != Control::Map => {
                self.cycle(if key == Keycode::Up { -1 } else { 1 });
                return None;
            }
            Keycode::Left | Keycode::Right if self.focus != Control::Map => {
                self.cycle(if key == Keycode::Left { -1 } else { 1 });
                return None;
            }
            Keycode::Left => (-1, 0),
            Keycode::Right => (1, 0),
            Keycode::Up => (0, -1),
            Keycode::Down => (0, 1),
            _ => return None,
        };
        // On the map the arrows go from room to room, as they lie.
        let layout = &self.pictures.layout;
        let from = if self.keyboard { self.selected } else { None }
            .or(self.hover)
            .or(self.live_room())
            .filter(|room| self.selectable.contains(room));
        self.selected = match from {
            Some(room) => layout
                .neighbour(room, step.0, step.1, |r| self.selectable.contains(&r))
                .or(Some(room)),
            None => self
                .selectable
                .contains(&layout.start)
                .then_some(layout.start)
                .or(self.selectable.first().copied()),
        };
        self.keyboard = true;
        self.hover = None;
        None
    }

    /// The caption of a room: its number and what it is.
    fn caption(&self, room: Spot) -> String {
        let layout = &self.pictures.layout;
        let mut text = format!("Room {}", room.room);
        if room == layout.start {
            text += " - Start";
        }
        if layout.exits.contains(&room) {
            text += " - End";
        }
        text
    }

    /// The toolbar's tip for the control under the pointer.
    fn tooltip(&self) -> Option<&'static str> {
        match self.hovered? {
            Control::Back => Some("Developer Tools"),
            Control::Previous => Some("Previous level"),
            Control::Next => Some("Next level"),
            Control::Numbers if self.numbers => Some("Hide room numbers"),
            Control::Numbers => Some("Show room numbers"),
            _ => None,
        }
    }
}

fn selectable(data: &GameData, pictures: &Pictures) -> Vec<Spot> {
    pictures
        .layout
        .cells
        .iter()
        .map(|c| c.spot)
        .filter(|spot| map::reachable(data, spot.level, spot.room))
        .collect()
}

fn inside(r: FRect, x: f32, y: f32) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

/// The points of a line two units thick, as the PoP2 port draws its
/// arrows.
fn stroke(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = ((x1 - x0).signum(), (y1 - y0).signum());
        let steep = -dy > dx;
        let (mut x, mut y, mut error) = (x0, y0, dx + dy);
        loop {
            out.push((x, y));
            out.push(if steep { (x + 1, y) } else { (x, y + 1) });
            if x == x1 && y == y1 {
                break;
            }
            let twice = 2 * error;
            if twice >= dy {
                error += dy;
                x += sx;
            }
            if twice <= dx {
                error += dx;
                y += sy;
            }
        }
    }
    out
}

type PictureKey = (u8, [u8; 3], u32, u32);

/// Textures for the map picture and for lettering in the menu font.
pub struct Painter<'a> {
    creator: &'a TextureCreator<WindowContext>,
    picture: Option<(PictureKey, Texture<'a>)>,
    labels: HashMap<(String, [u8; 3], bool), (Texture<'a>, u32)>,
    /// Rows of the lettering, measured once from the font.
    ink: (u32, u32),
    /// Rows from the top of a label to the top of the capitals.
    cap: i32,
}

/// Lettering is drawn on a strip this tall, on this baseline.
const ROW: usize = 23;
const BASELINE: i16 = 18;

impl<'a> Painter<'a> {
    pub fn new(creator: &'a TextureCreator<WindowContext>, font: &Font) -> Self {
        let rows = |text: &str| {
            let mut screen = Screen::new([[0; 3]; 256]);
            screen.pixels.fill(0);
            font.draw(&mut screen, 0, BASELINE, text, 1);
            (0..ROW)
                .filter(|&y| screen.pixels[y * WIDTH..(y + 1) * WIDTH].contains(&1))
                .collect::<Vec<_>>()
        };
        let all = rows("ARgyl1|");
        let ink = match (all.first(), all.last()) {
            (Some(&a), Some(&b)) => (a as u32, b as u32 + 1),
            _ => (4, 20),
        };
        let cap = rows("H").first().map_or(8, |&y| y as i32);
        Self {
            creator,
            picture: None,
            labels: HashMap::new(),
            ink,
            cap,
        }
    }

    /// Forget the map picture when the map closes.
    pub fn release(&mut self) {
        self.picture = None;
    }

    /// Lettering in one colour on a clear strip. An outlined label is one
    /// font pixel larger all round, with a dark ring around every stroke.
    fn label(
        &mut self,
        font: &Font,
        text: &str,
        colour: [u8; 3],
        outline: bool,
    ) -> Result<u32, String> {
        let key = (text.to_owned(), colour, outline);
        if let Some((_, width)) = self.labels.get(&key) {
            return Ok(*width);
        }
        let border = usize::from(outline);
        let width = font.width(text).clamp(1, WIDTH as i16 - 2) as usize + 2 * border;
        let height = ROW + 2 * border;
        let mut screen = Screen::new([[0; 3]; 256]);
        screen.pixels.fill(0);
        font.draw(
            &mut screen,
            border as i16,
            BASELINE + border as i16,
            text,
            1,
        );
        let ink = |x: usize, y: usize| screen.pixels[y * WIDTH + x] == 1;
        let mut rgba = vec![0; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let at = (y * width + x) * 4;
                if ink(x, y) {
                    rgba[at..at + 3].copy_from_slice(&colour);
                    rgba[at + 3] = 255;
                } else if outline
                    && (y.saturating_sub(1)..=(y + 1).min(height - 1)).any(|yy| {
                        (x.saturating_sub(1)..=(x + 1).min(width - 1)).any(|xx| ink(xx, yy))
                    })
                {
                    rgba[at..at + 4].copy_from_slice(&NUMBER_OUTLINE);
                }
            }
        }
        let mut texture = self
            .creator
            .create_texture_static(PixelFormat::ABGR8888, width as u32, height as u32)
            .map_err(|e| e.to_string())?;
        texture
            .update(None, &rgba, width * 4)
            .map_err(|e| e.to_string())?;
        texture.set_blend_mode(BlendMode::Blend);
        texture.set_scale_mode(ScaleMode::Nearest);
        self.labels.insert(key, (texture, width as u32));
        Ok(width as u32)
    }

    /// Lettering on the page grid, the top of its capitals at `cap_y`.
    /// Squeezed to `most` units across when it is wider.
    #[allow(clippy::too_many_arguments)]
    fn write(
        &mut self,
        canvas: &mut WindowCanvas,
        g: &Geometry,
        font: &Font,
        text: &str,
        colour: [u8; 3],
        x: i32,
        cap_y: i32,
        most: Option<i32>,
    ) -> Result<(), String> {
        // Cut with "...", never squeezed, when it is wider than its room.
        let text = match most {
            Some(most) => ui::fit(font, text, most, Cut::End),
            None => text.to_owned(),
        };
        let width = self.label(font, &text, colour, false)? as i32;
        let top = cap_y - self.cap;
        let (left, upper) = (g.x(x), g.y(top));
        let rect = FRect::new(
            left,
            upper,
            g.x(x + width) - left,
            g.y(top + ROW as i32) - upper,
        );
        let (texture, _) = &self.labels[&(text, colour, false)];
        canvas.copy(texture, None, rect).map_err(|e| e.to_string())
    }

    /// Lettering centred on `middle`, as the PoP2 port centres it.
    #[allow(clippy::too_many_arguments)]
    fn centre(
        &mut self,
        canvas: &mut WindowCanvas,
        g: &Geometry,
        font: &Font,
        text: &str,
        colour: [u8; 3],
        middle: i32,
        cap_y: i32,
        most: Option<i32>,
    ) -> Result<(), String> {
        let text = match most {
            Some(most) => ui::fit(font, text, most, Cut::End),
            None => text.to_owned(),
        };
        let width = i32::from(font.width(&text));
        // Centred on its strokes, as the menus centre their lettering,
        // not on the blank columns some letters carry.
        let (mut first, mut last) = (width, 0);
        font.ink(&text, |gx, _| {
            first = first.min(gx);
            last = last.max(gx);
        });
        if first > last {
            (first, last) = (0, width - 1);
        }
        let left = middle - (first + last) / 2;
        self.write(canvas, g, font, &text, colour, left, cap_y, None)
    }

    /// A room's number in a corner of its picture: no plate, just the
    /// font's own pixels with their dark outline.
    #[allow(clippy::too_many_arguments)]
    fn number(
        &mut self,
        canvas: &mut WindowCanvas,
        font: &Font,
        room: u8,
        rect: FRect,
        pad: f32,
        scale: f32,
        below: bool,
    ) -> Result<(), String> {
        let text = room.to_string();
        let ink_w = f32::from(font.width(&text));
        // Smaller where a narrow room would not fit it.
        let mut whole = scale;
        while whole > 1.0 && (ink_w + 2.0) * whole + 2.0 * pad > rect.w {
            whole -= 1.0;
        }
        let width = self.label(font, &text, NUMBER, true)?;
        let (texture, _) = &self.labels[&(text, NUMBER, true)];
        let (w, h) = (width as f32 * whole, (ROW + 2) as f32 * whole);
        let ink = (self.ink.0 as f32 * whole, (self.ink.1 + 2) as f32 * whole);
        let x = rect.x + rect.w - pad - w;
        let y = if below {
            rect.y + rect.h - pad - ink.1
        } else {
            rect.y + pad - ink.0
        };
        canvas
            .copy(texture, None, FRect::new(x.round(), y.round(), w, h))
            .map_err(|e| e.to_string())
    }

    /// Start or End in a corner of its room, on a dark chip, its letters
    /// a little faded as in the PoP2 port.
    #[allow(clippy::too_many_arguments)]
    fn badge(
        &mut self,
        canvas: &mut WindowCanvas,
        font: &Font,
        text: &str,
        colour: [u8; 3],
        rect: FRect,
        pad: f32,
        scale: f32,
        bottom: bool,
    ) -> Result<(), String> {
        let (top, low) = (self.ink.0 as f32 * scale, self.ink.1 as f32 * scale);
        let width = self.label(font, text, colour, false)? as f32 * scale;
        let (w, h) = (width + 2.0 * pad, low - top + 2.0 * pad);
        let x = rect.x + pad;
        let y = if bottom {
            rect.y + rect.h - pad - h
        } else {
            rect.y + pad
        };
        fill(canvas, FRect::new(x, y, w, h), [12, 15, 13], 130)?;
        let (texture, _) = self
            .labels
            .get_mut(&(text.to_owned(), colour, false))
            .ok_or("Missing label")?;
        texture.set_alpha_mod(158);
        let at = FRect::new(
            (x + pad).round(),
            (y + pad - top).round(),
            width,
            ROW as f32 * scale,
        );
        let copied = canvas.copy(texture, None, at).map_err(|e| e.to_string());
        texture.set_alpha_mod(255);
        copied
    }

    /// A shape of page units, each filled whole.
    fn units(
        canvas: &mut WindowCanvas,
        g: &Geometry,
        points: &[(i32, i32)],
        colour: [u8; 3],
    ) -> Result<(), String> {
        for &(x, y) in points {
            fill(canvas, g.rect(Area::new(x, y, x, y)), colour, 255)?;
        }
        Ok(())
    }

    /// A control's box: lit and edged in gold when it has the focus.
    fn field(canvas: &mut WindowCanvas, g: &Geometry, area: Area, lit: bool) -> Result<(), String> {
        let (inside, edge) = if lit {
            (FIELD_LIT, GOLD)
        } else {
            (FIELD, EDGE)
        };
        let rect = g.rect(area);
        fill(canvas, rect, edge, 255)?;
        let inner = g.rect(Area::new(
            area.left + 1,
            area.top + 1,
            area.right - 1,
            area.bottom - 1,
        ));
        fill(canvas, inner, inside, 255)
    }

    pub fn draw(
        &mut self,
        canvas: &mut WindowCanvas,
        view: &DevMap,
        font: &Font,
    ) -> Result<(), String> {
        let output = canvas.output_size().map_err(|e| e.to_string())?;
        let g = view.geometry(output);
        canvas.set_blend_mode(BlendMode::Blend);
        canvas.set_draw_color(Color::RGB(0, 0, 0));
        canvas.clear();
        fill(
            canvas,
            g.rect(Area::new(0, 0, g.page - 1, PAGE_HEIGHT - 1)),
            view.ground,
            255,
        )?;
        self.picture(canvas, view, &g)?;
        self.marks(canvas, view, &g, font)?;
        self.toolbar(canvas, view, &g, font)?;
        self.footer(canvas, view, &g, font)?;
        self.room_tip(canvas, view, &g, font)?;
        self.tooltip(canvas, view, &g, font)?;
        self.list(canvas, view, &g, font)
    }

    fn picture(
        &mut self,
        canvas: &mut WindowCanvas,
        view: &DevMap,
        g: &Geometry,
    ) -> Result<(), String> {
        let p = &view.pictures;
        // The picture is made at exactly its size on screen, so the
        // renderer never stretches it: averaged when the map is smaller
        // than its rooms, enlarged by whole pixels when it is larger.
        let size = ((g.map.w as u32).max(1), (g.map.h as u32).max(1));
        let key = (view.level, view.ground, size.0, size.1);
        if self.picture.as_ref().is_none_or(|(k, _)| *k != key) {
            self.picture = None;
            let pixels = map::scale(
                &p.pixels,
                p.width,
                p.height,
                size.0 as usize,
                size.1 as usize,
            );
            let mut texture = self
                .creator
                .create_texture_static(PixelFormat::RGB24, size.0, size.1)
                .map_err(|e| e.to_string())?;
            texture
                .update(None, &pixels, size.0 as usize * 3)
                .map_err(|e| e.to_string())?;
            texture.set_scale_mode(ScaleMode::Nearest);
            self.picture = Some((key, texture));
        }
        if let Some((_, texture)) = &self.picture {
            let at = FRect::new(g.map.x, g.map.y, size.0 as f32, size.1 as f32);
            canvas.copy(texture, None, at).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// The rooms' marks: numbers, Start and End, the Prince, the
    /// keyboard's choice and the pointer.
    fn marks(
        &mut self,
        canvas: &mut WindowCanvas,
        view: &DevMap,
        g: &Geometry,
        font: &Font,
    ) -> Result<(), String> {
        let u = g.unit;
        let line = g.line();
        let scale = (u * 0.67).round().max(1.0);
        let pad = (1.5 * scale).round().max(1.0);
        let layout = &view.pictures.layout;
        let mut tags: Vec<(Spot, &str, [u8; 3])> = vec![(layout.start, "Start", START)];
        tags.extend(layout.exits.iter().map(|&room| (room, "End", END)));
        // The numbers belong to the plain map: highlights go over them.
        if view.numbers {
            let edge = (u / 4.0).round().max(1.0);
            let whole = (0.6 * u).round().max(1.0);
            for room in layout.cells.iter().map(|c| c.spot) {
                let Some(rect) = view.room_rect(g, room) else {
                    continue;
                };
                // A fine dark line just inside each edge, so neighbours
                // meet in a double line, and a faint cream one inside it.
                frame(canvas, rect, edge, [8, 8, 8], 150)?;
                let inner = FRect::new(
                    rect.x + edge,
                    rect.y + edge,
                    rect.w - 2.0 * edge,
                    rect.h - 2.0 * edge,
                );
                frame(canvas, inner, edge, NUMBER, 38)?;
                // Below when Start in the top left reaches across.
                let start = tags
                    .iter()
                    .filter(|t| t.0 == room && t.1 == "Start")
                    .map(|t| font.width(t.1))
                    .max()
                    .unwrap_or(-100);
                let tag_right = rect.x + 2.0 * pad + f32::from(start) * scale + pad;
                let number_left = rect.x + rect.w
                    - 2.0 * pad
                    - (f32::from(font.width(&room.room.to_string())) + 2.0) * whole;
                let below = tag_right + whole > number_left;
                self.number(canvas, font, room.room, rect, 2.0 * pad, whole, below)?;
            }
        }
        let live = view.live_room();
        let chosen = view.selected.filter(|_| view.keyboard);
        let marked =
            |room: Spot| view.hover == Some(room) || live == Some(room) || chosen == Some(room);
        // Landmarks are faint and give way to the brighter marks.
        for &(room, _, colour) in &tags {
            if !marked(room)
                && let Some(rect) = view.room_rect(g, room)
            {
                frame(canvas, rect, line, colour, 85)?;
            }
        }
        for &(room, text, colour) in &tags {
            if let Some(rect) = view.room_rect(g, room) {
                self.badge(canvas, font, text, colour, rect, pad, scale, text == "End")?;
            }
        }
        if let Some(rect) = chosen.and_then(|r| view.room_rect(g, r)) {
            frame(canvas, rect, line, TEXT, 255)?;
        }
        if let Some(rect) = live.and_then(|r| view.room_rect(g, r)) {
            frame(canvas, rect, line, CURRENT, 255)?;
        }
        if let Some(rect) = view.hover.and_then(|r| view.room_rect(g, r)) {
            fill(canvas, rect, [255, 255, 255], 40)?;
            frame(canvas, rect, 2.0 * line, GOLD, 255)?;
        }
        Ok(())
    }

    fn toolbar(
        &mut self,
        canvas: &mut WindowCanvas,
        view: &DevMap,
        g: &Geometry,
        font: &Font,
    ) -> Result<(), String> {
        let page = g.page;
        fill(canvas, g.rect(Area::new(12, 47, page - 10, 47)), RULE, 255)?;
        for control in [
            Control::Back,
            Control::Previous,
            Control::Level,
            Control::Next,
            Control::Numbers,
        ] {
            let area = DevMap::area(page, control);
            Self::field(canvas, g, area, view.focus == control)?;
            let (cx, cy) = (area.middle(), (area.top + area.bottom) / 2);
            let ink = if view.enabled(control) { TEXT } else { DIM };
            match control {
                Control::Back => {
                    let mut arrow = stroke(&[(cx + 7, cy), (cx - 6, cy)]);
                    arrow.extend(stroke(&[(cx, cy - 6), (cx - 6, cy), (cx, cy + 6)]));
                    Self::units(canvas, g, &arrow, ink)?;
                }
                Control::Previous | Control::Next => {
                    let d = if control == Control::Next { 1 } else { -1 };
                    let chevron =
                        stroke(&[(cx - d * 3, cy - 5), (cx + d * 3, cy), (cx - d * 3, cy + 5)]);
                    Self::units(canvas, g, &chevron, ink)?;
                }
                Control::Level => {
                    let text = format!("Level {}", map::page_name(view.level));
                    let most = area.right - area.left - 34;
                    self.centre(
                        canvas,
                        g,
                        font,
                        &text,
                        TEXT,
                        cx - 6,
                        area.top + 8,
                        Some(most),
                    )?;
                    // The list's little triangle.
                    let (r, t) = (area.right, area.top + 10);
                    let triangle: Vec<(i32, i32)> = (0..5)
                        .flat_map(|row| ((r - 15 + row)..=(r - 7 - row)).map(move |x| (x, t + row)))
                        .collect();
                    Self::units(canvas, g, &triangle, TEXT)?;
                }
                Control::Numbers => {
                    let (x1, y1) = (area.left, area.top);
                    let check = Area::new(x1 + 8, y1 + 7, x1 + 19, y1 + 18);
                    fill(canvas, g.rect(check), BOX_EDGE, 255)?;
                    fill(
                        canvas,
                        g.rect(Area::new(
                            check.left + 1,
                            check.top + 1,
                            check.right - 1,
                            check.bottom - 1,
                        )),
                        WELL,
                        255,
                    )?;
                    if view.numbers {
                        let tick =
                            stroke(&[(x1 + 10, y1 + 12), (x1 + 13, y1 + 15), (x1 + 17, y1 + 9)]);
                        Self::units(canvas, g, &tick, GOLD)?;
                    }
                    let most = area.right - x1 - 36;
                    self.write(
                        canvas,
                        g,
                        font,
                        NUMBERS_LABEL,
                        TEXT,
                        x1 + 28,
                        y1 + 8,
                        Some(most),
                    )?;
                }
                _ => (),
            }
        }
        Ok(())
    }

    fn footer(
        &mut self,
        canvas: &mut WindowCanvas,
        view: &DevMap,
        g: &Geometry,
        font: &Font,
    ) -> Result<(), String> {
        let page = g.page;
        fill(
            canvas,
            g.rect(Area::new(12, 356, page - 10, 356)),
            RULE,
            255,
        )?;
        let back = view
            .return_room()
            .map_or("Return to last room".to_string(), |spot| {
                format!("Return to Room {}", spot.room)
            });
        for (control, label) in [
            (Control::Return, back.as_str()),
            (Control::Go, "Go"),
            (Control::Resume, "Resume"),
        ] {
            let area = DevMap::area(page, control);
            Self::field(
                canvas,
                g,
                area,
                view.focus == control && view.enabled(control),
            )?;
            let ink = if view.enabled(control) { TEXT } else { DIM };
            let most = area.right - area.left - 12;
            self.centre(
                canvas,
                g,
                font,
                label,
                ink,
                area.middle(),
                area.top + 7,
                Some(most),
            )?;
        }
        Ok(())
    }

    /// The pointer's room: its caption in gold above it, or below when
    /// it is at the top of the map.
    fn room_tip(
        &mut self,
        canvas: &mut WindowCanvas,
        view: &DevMap,
        g: &Geometry,
        font: &Font,
    ) -> Result<(), String> {
        let Some(room) = view.hover else {
            return Ok(());
        };
        let Some(rect) = view.room_rect(g, room) else {
            return Ok(());
        };
        let text = view.caption(room);
        let u = g.unit;
        let width = (i32::from(font.width(&text)) + 12) as f32 * u;
        let height = 18.0 * u;
        let x = (rect.x + (rect.w - width) / 2.0)
            .clamp(g.map.x, (g.map.x + g.map.w - width).max(g.map.x))
            .round();
        let y = if rect.y - 20.0 * u >= g.map.y {
            rect.y - 20.0 * u
        } else {
            rect.y + rect.h + 3.0 * u
        }
        .round();
        self.tip(canvas, g, font, &text, x, y, width, height)
    }

    /// A gold tip on a dark plate, its lettering on the page grid.
    #[allow(clippy::too_many_arguments)]
    fn tip(
        &mut self,
        canvas: &mut WindowCanvas,
        g: &Geometry,
        font: &Font,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> Result<(), String> {
        let rule = g.unit.round().max(1.0);
        fill(canvas, FRect::new(x, y, width, height), GOLD, 255)?;
        fill(
            canvas,
            FRect::new(x + rule, y + rule, width - 2.0 * rule, height - 2.0 * rule),
            TIP,
            255,
        )?;
        let label = self.label(font, text, GOLD, false)? as f32 * g.unit;
        let (texture, _) = &self.labels[&(text.to_owned(), GOLD, false)];
        let top = y + (4 - self.cap) as f32 * g.unit;
        let at = FRect::new(
            (x + 6.0 * g.unit).round(),
            top.round(),
            label.round(),
            (ROW as f32 * g.unit).round(),
        );
        canvas.copy(texture, None, at).map_err(|e| e.to_string())
    }

    fn tooltip(
        &mut self,
        canvas: &mut WindowCanvas,
        view: &DevMap,
        g: &Geometry,
        font: &Font,
    ) -> Result<(), String> {
        let (Some(text), Some(control)) = (view.tooltip(), view.hovered) else {
            return Ok(());
        };
        if view.dropdown.is_some() {
            return Ok(());
        }
        let area = DevMap::area(g.page, control);
        let width = i32::from(font.width(text)) + 12;
        let left = area.left.min(g.page - 10 - width);
        let top = area.bottom + 3;
        let x = g.x(left);
        let y = g.y(top);
        let (w, h) = (g.x(left + width) - x, g.y(top + 18) - y);
        self.tip(canvas, g, font, text, x, y, w, h)
    }

    /// The open level list, over everything.
    fn list(
        &mut self,
        canvas: &mut WindowCanvas,
        view: &DevMap,
        g: &Geometry,
        font: &Font,
    ) -> Result<(), String> {
        let Some(lit) = view.dropdown else {
            return Ok(());
        };
        let count = DevMap::levels();
        let first = DevMap::option_area(g.page, 0);
        let whole = Area::new(
            first.left,
            first.top,
            first.right,
            first.top + count * OPTION_HEIGHT,
        );
        fill(canvas, g.rect(whole), GOLD, 255)?;
        fill(
            canvas,
            g.rect(Area::new(
                whole.left + 1,
                whole.top + 1,
                whole.right - 1,
                whole.bottom - 1,
            )),
            FIELD,
            255,
        )?;
        for i in 0..count {
            let level = PAGES[i as usize];
            let row = DevMap::option_area(g.page, i);
            if level == lit {
                fill(
                    canvas,
                    g.rect(Area::new(
                        row.left + 1,
                        row.top + 1,
                        row.right - 1,
                        row.bottom - 1,
                    )),
                    LIST_LIT,
                    255,
                )?;
            }
            let colour = if level == view.level { GOLD } else { TEXT };
            let most = row.right - row.left - 20;
            let text = format!("Level {}", map::page_name(level));
            self.write(
                canvas,
                g,
                font,
                &text,
                colour,
                row.left + 10,
                row.top + 5,
                Some(most),
            )?;
        }
        Ok(())
    }
}

fn fill(canvas: &mut WindowCanvas, rect: FRect, colour: [u8; 3], alpha: u8) -> Result<(), String> {
    canvas.set_draw_color(Color::RGBA(colour[0], colour[1], colour[2], alpha));
    canvas.fill_rect(rect).map_err(|e| e.to_string())
}

fn frame(
    canvas: &mut WindowCanvas,
    r: FRect,
    width: f32,
    colour: [u8; 3],
    alpha: u8,
) -> Result<(), String> {
    for side in [
        FRect::new(r.x, r.y, r.w, width),
        FRect::new(r.x, r.y + r.h - width, r.w, width),
        FRect::new(r.x, r.y + width, width, r.h - 2.0 * width),
        FRect::new(r.x + r.w - width, r.y + width, width, r.h - 2.0 * width),
    ] {
        fill(canvas, side, colour, alpha)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pop1mac::map::{Cell, Layout};

    fn at(level: u8, room: u8) -> Spot {
        Spot::new(level, room)
    }
    use sdl3::{event::Event, keyboard::Mod};

    #[test]
    fn rooms_controls_and_the_level_list_are_heard_apart() {
        let mut map = sample(2);
        let output = (1280, 800);
        let g = map.geometry(output);
        let room = |map: &DevMap, n| {
            let r = map.room_rect(&g, at(2, n)).unwrap();
            map.pointed(output, r.x + r.w / 2.0, r.y + r.h / 2.0)
        };
        let rooms = [1, 2, 3].map(|n| room(&map, n).unwrap());
        assert!(rooms[0] != rooms[1] && rooms[1] != rooms[2]);
        assert_eq!(room(&map, 4), None, "nowhere to stand");
        map.focus = Control::Map;
        assert_eq!(map.focused(), Some(rooms[1]), "the room being played");
        map.key(Keycode::Right, false);
        assert_eq!(map.focused(), Some(rooms[2]));
        map.focus = Control::Level;
        let level = map.focused();
        assert_ne!(level, map.target(Control::Next as usize));
        map.key(Keycode::Return, false);
        let shown = map.focused();
        assert_ne!(shown, level);
        map.key(Keycode::Down, false);
        assert_ne!(map.focused(), shown);
        assert_eq!(room(&map, 3), None, "the list is open over it");
    }

    // Rooms 1 2 3 in a row, room 4 below room 2 with nowhere to stand.
    fn sample(level: u8) -> DevMap {
        let cell = |room, column, row| Cell {
            spot: at(level, room),
            column,
            row,
        };
        let layout = Layout {
            columns: 3,
            rows: 2,
            cells: vec![cell(1, 0, 0), cell(2, 1, 0), cell(3, 2, 0), cell(4, 1, 1)],
            start: at(level, 1),
            exits: vec![at(level, 3)],
        };
        let (width, height) = (3 * ROOM_WIDTH, 2 * ROOM_PITCH + 6);
        let pictures = Pictures {
            page: level,
            layout,
            pixels: vec![0; width * height * 3],
            width,
            height,
        };
        let mut returns = vec![None; 15];
        returns[usize::from(level)] = Some(3);
        DevMap::new(
            [0; 3],
            level,
            vec![at(level, 1), at(level, 2), at(level, 3)],
            pictures,
            Some(at(level, 2)),
            returns,
            false,
        )
    }

    // Level 12's page: its room 1 with level 13's room 23 to the left.
    fn joined(live: Spot) -> DevMap {
        let layout = Layout {
            columns: 2,
            rows: 1,
            cells: vec![
                Cell {
                    spot: at(12, 1),
                    column: 1,
                    row: 0,
                },
                Cell {
                    spot: at(13, 23),
                    column: 0,
                    row: 0,
                },
            ],
            start: at(12, 1),
            exits: vec![],
        };
        let (width, height) = (2 * ROOM_WIDTH, ROOM_HEIGHT);
        let pictures = Pictures {
            page: 12,
            layout,
            pixels: vec![0; width * height * 3],
            width,
            height,
        };
        let mut returns = vec![None; 15];
        returns[12] = Some(1);
        returns[13] = Some(23);
        DevMap::new(
            [0; 3],
            12,
            vec![at(12, 1), at(13, 23)],
            pictures,
            Some(live),
            returns,
            false,
        )
    }

    fn centre(r: FRect) -> (f32, f32) {
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    fn click(view: &mut DevMap, output: (u32, u32), control: Control) -> Option<Action> {
        let g = view.geometry(output);
        let (x, y) = centre(g.rect(DevMap::area(g.page, control)));
        view.pointer(output, x, y, true)
    }

    #[test]
    fn the_page_fills_the_window_and_the_map_keeps_its_shape() {
        let view = sample(3);
        for output in [
            (640, 400),
            (1920, 1200),
            (1920, 1080),
            (2560, 1080),
            (1024, 768),
        ] {
            let g = view.geometry(output);
            let (w, h) = (output.0 as f32, output.1 as f32);
            // The page reaches across a wide window and keeps square units.
            assert!(g.page >= PAGE_WIDTH);
            assert!(
                g.x(g.page) <= w + 0.5 && g.y(PAGE_HEIGHT) <= h + 0.5,
                "{output:?}"
            );
            assert!(w - g.x(g.page) < 2.0 * g.unit || h - g.y(PAGE_HEIGHT) < 2.0 * g.unit);
            let area = g.rect(DevMap::area(g.page, Control::Map));
            assert!(g.map.x >= area.x - 0.5 && g.map.x + g.map.w <= area.x + area.w + 0.5);
            assert!(g.map.y >= area.y - 0.5 && g.map.y + g.map.h <= area.y + area.h + 0.5);
            let shape = g.map.w / g.map.h;
            let picture = view.pictures.width as f32 / view.pictures.height as f32;
            assert!((shape - picture).abs() < 0.02, "{output:?}");
        }
        // A 16:9 window gives a wider page rather than a stretched one.
        assert!(view.geometry((1920, 1080)).page > 640);
    }

    #[test]
    fn the_controls_stay_apart_on_every_page() {
        let view = sample(3);
        for output in [(640, 400), (2560, 1080)] {
            let page = view.geometry(output).page;
            let areas: Vec<Area> = ORDER.iter().map(|&c| DevMap::area(page, c)).collect();
            for (i, a) in areas.iter().enumerate() {
                assert!(a.left >= 0 && a.right < page && a.bottom < PAGE_HEIGHT);
                for b in &areas[i + 1..] {
                    assert!(
                        a.right < b.left
                            || b.right < a.left
                            || a.bottom < b.top
                            || b.bottom < a.top,
                        "{a:?} {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn clicking_a_room_starts_there_and_walls_do_nothing() {
        let mut view = sample(3);
        let output = (1920, 1200);
        let g = view.geometry(output);
        let (x, y) = centre(view.room_rect(&g, at(3, 3)).unwrap());
        assert_eq!(view.pointer(output, x, y, false), None);
        assert_eq!(view.hover, Some(at(3, 3)));
        assert_eq!(view.caption(at(3, 3)), "Room 3 - End");
        assert_eq!(
            view.pointer(output, x, y, true),
            Some(Action::Teleport(3, 3))
        );
        let (x, y) = centre(view.room_rect(&g, at(3, 4)).unwrap());
        assert_eq!(view.pointer(output, x, y, true), None);
        assert_eq!(view.hover, None);
        assert_eq!(view.pointer(output, 1.0, 1.0, true), None);
        view.leave();
        assert_eq!(view.hover, None);
    }

    #[test]
    fn the_toolbar_and_the_footer_do_what_they_say() {
        let output = (1280, 800);
        for (level, previous, next) in [
            (1, None, Some(2)),
            (7, Some(6), Some(8)),
            (12, Some(11), Some(14)),
            (14, Some(12), None),
        ] {
            let mut view = sample(level);
            assert_eq!(click(&mut view, output, Control::Back), Some(Action::Tools));
            assert_eq!(
                click(&mut view, output, Control::Previous),
                previous.map(Action::Level)
            );
            assert_eq!(
                click(&mut view, output, Control::Next),
                next.map(Action::Level)
            );
            assert_eq!(
                click(&mut view, output, Control::Numbers),
                Some(Action::Numbers)
            );
            assert!(view.numbers);
            assert_eq!(
                click(&mut view, output, Control::Resume),
                Some(Action::Close)
            );
            // Return goes back to the room the level began again from,
            // Go to the Prince's room until another is chosen.
            assert_eq!(
                click(&mut view, output, Control::Return),
                Some(Action::Teleport(level, 3))
            );
            assert_eq!(
                click(&mut view, output, Control::Go),
                Some(Action::Teleport(level, 2))
            );
        }
        let mut view = sample(5);
        view.returns = vec![None; 15];
        assert_eq!(click(&mut view, output, Control::Return), None);
    }

    #[test]
    fn the_level_list_opens_below_its_box() {
        let output = (1280, 800);
        let mut view = sample(5);
        assert_eq!(click(&mut view, output, Control::Level), None);
        assert_eq!(view.dropdown, Some(5));
        let g = view.geometry(output);
        let (x, y) = centre(g.rect(DevMap::option_area(g.page, 8)));
        assert_eq!(view.pointer(output, x, y, false), None);
        assert_eq!(view.dropdown, Some(9));
        assert_eq!(view.pointer(output, x, y, true), Some(Action::Level(9)));
        assert_eq!(view.dropdown, None);
        // By keyboard: Escape closes the list before it leaves the map.
        view.focus = Control::Level;
        assert_eq!(view.key(Keycode::Return, false), None);
        assert_eq!(view.key(Keycode::Down, false), None);
        assert_eq!(view.key(Keycode::Escape, false), None);
        assert_eq!(view.dropdown, None);
        assert_eq!(view.key(Keycode::Return, false), None);
        assert_eq!(view.key(Keycode::Up, false), None);
        assert_eq!(view.key(Keycode::Return, false), Some(Action::Level(4)));
        assert_eq!(view.key(Keycode::Escape, false), Some(Action::Tools));
    }

    #[test]
    fn keys_walk_the_rooms_and_enter_starts_there() {
        let mut view = sample(5);
        // Enter starts in the Prince's room until another is chosen.
        assert_eq!(
            view.key(Keycode::Return, false),
            Some(Action::Teleport(5, 2))
        );
        assert_eq!(view.key(Keycode::Right, false), None);
        assert_eq!(view.selected, Some(at(5, 3)));
        assert_eq!(view.key(Keycode::Right, false), None);
        assert_eq!(view.selected, Some(at(5, 3)));
        // Room 4 below has nowhere to stand.
        assert_eq!(view.key(Keycode::Down, false), None);
        assert_eq!(view.selected, Some(at(5, 3)));
        view.key(Keycode::Left, false);
        view.key(Keycode::Left, false);
        assert_eq!(view.caption(at(5, 1)), "Room 1 - Start");
        assert_eq!(
            view.key(Keycode::KpEnter, false),
            Some(Action::Teleport(5, 1))
        );
        assert_eq!(view.key(Keycode::PageUp, false), Some(Action::Level(4)));
        assert_eq!(view.key(Keycode::Period, false), Some(Action::Level(6)));
        assert_eq!(view.key(Keycode::N, false), Some(Action::Numbers));
        assert!(view.numbers);
        // Tab leaves the map for the footer, then the arrows move along.
        view.key(Keycode::Tab, false);
        assert_eq!(view.focus, Control::Return);
        view.key(Keycode::Right, false);
        assert_eq!(view.focus, Control::Go);
        view.key(Keycode::Tab, true);
        view.key(Keycode::Tab, true);
        assert_eq!(view.focus, Control::Map);
        assert_eq!(view.key(Keycode::F3, false), Some(Action::Close));
        assert_eq!(view.key(Keycode::Escape, false), Some(Action::Tools));
        assert_eq!(sample(1).key(Keycode::Comma, false), None);
        assert_eq!(sample(14).key(Keycode::PageDown, false), None);
    }

    #[test]
    fn level_thirteen_shares_level_twelves_page() {
        let output = (1280, 800);
        let mut view = joined(at(13, 23));
        assert_eq!(view.caption(at(13, 23)), "Room 23");
        assert_eq!(view.caption(at(12, 1)), "Room 1 - Start");
        // The Prince is in level 13: Go and Return stay in it.
        assert_eq!(
            click(&mut view, output, Control::Go),
            Some(Action::Teleport(13, 23))
        );
        assert_eq!(
            click(&mut view, output, Control::Return),
            Some(Action::Teleport(13, 23))
        );
        view.focus = Control::Map;
        assert_eq!(view.key(Keycode::Right, false), None);
        assert_eq!(
            view.key(Keycode::Return, false),
            Some(Action::Teleport(12, 1))
        );
        let mut view = joined(at(12, 1));
        assert_eq!(
            click(&mut view, output, Control::Return),
            Some(Action::Teleport(12, 1))
        );
        // A game in level 13 opens the map on level 12's page.
        assert_eq!(map::page_of(13), Some(12));
    }

    #[test]
    fn arrows_are_two_units_thick() {
        let points = stroke(&[(0, 0), (6, 0)]);
        assert!(points.contains(&(0, 1)) && points.contains(&(6, 1)));
        let points = stroke(&[(0, 0), (3, 5)]);
        assert!(points.contains(&(1, 0)) && points.contains(&(3, 5)));
    }

    #[test]
    fn the_map_leaves_the_window_and_its_shortcuts_alone() {
        let key = |keycode, keymod| Event::KeyDown {
            timestamp: 0,
            window_id: 0,
            keycode: Some(keycode),
            scancode: None,
            keymod,
            repeat: false,
            which: 0,
            raw: 0,
        };
        assert!(crate::desktop::passes_map(&key(
            Keycode::Return,
            Mod::LALTMOD
        )));
        assert!(crate::desktop::passes_map(&key(Keycode::F8, Mod::NOMOD)));
        assert!(!crate::desktop::passes_map(&key(
            Keycode::Return,
            Mod::NOMOD
        )));
        assert!(!crate::desktop::passes_map(&key(Keycode::F3, Mod::NOMOD)));
        assert!(!crate::desktop::passes_map(&key(Keycode::N, Mod::LCTRLMOD)));
        assert!(crate::desktop::passes_map(&key(Keycode::Q, Mod::LALTMOD)));
    }
}
