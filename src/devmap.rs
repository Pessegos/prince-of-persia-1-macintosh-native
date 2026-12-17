//! F3: a map of the level for testing the port. Every room is drawn at the
//! window's own resolution, and clicking one starts the level there. A
//! development tool, not part of the Macintosh game.
use pop1mac::{
    data::GameData,
    font::Font,
    map::{self, LEVELS, Pictures, ROOM_HEIGHT, ROOM_PITCH, ROOM_WIDTH},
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

/// Height of the two bars in picture units, as in the menu bar.
const BAR: f32 = 23.0;
const MARGIN: f32 = 8.0;
const BACKGROUND: Color = Color::RGB(14, 14, 18);
const CURRENT: [u8; 3] = [64, 224, 255];
const START: [u8; 3] = [120, 232, 176];
const END: [u8; 3] = [255, 128, 110];
const HOVER: [u8; 3] = [255, 204, 64];
const SELECTED: [u8; 3] = [255, 255, 255];
const WHITE: [u8; 3] = [255, 255, 255];
const BLACK: [u8; 3] = [0, 0, 0];
/// Room numbers in cream with a dark outline, as on the PoP2 map.
const NUMBER: [u8; 3] = [243, 230, 196];
const NUMBER_OUTLINE: [u8; 4] = [10, 9, 8, 205];
const NUMBERS_LABEL: &str = "Room numbers";
const TOOLS_LABEL: &str = "< Tools";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Tools,
    Previous,
    Next,
    Numbers,
    Resume,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Close,
    /// Back to the Developer Tools page.
    Tools,
    Teleport(u8, u8),
    /// Show another level.
    Level(u8),
    /// The room numbers were switched on or off.
    Numbers,
}

/// Where everything goes in a window of a given size, in output pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Geometry {
    width: f32,
    height: f32,
    /// One pixel of the 640 by 400 picture.
    unit: f32,
    map: FRect,
    /// Output pixels per pixel of a room picture.
    zoom: f32,
}

impl Geometry {
    fn bar(&self) -> f32 {
        (BAR * self.unit).round()
    }

    /// Lettering takes whole screen pixels per font pixel, so every
    /// stroke is as thick as the next.
    fn text(&self) -> f32 {
        self.unit.floor().max(1.0)
    }
}

pub struct DevMap {
    pub level: u8,
    pictures: Pictures,
    selectable: Vec<u8>,
    hover: Option<u8>,
    hover_button: Option<Button>,
    selected: Option<u8>,
    /// The level and room of the game in progress.
    live: Option<(u8, u8)>,
    /// Every room shows its number and its edges.
    pub numbers: bool,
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
            .then_some((session.game.number, session.game.player.room))
            .filter(|(level, _)| LEVELS.contains(level));
        let level = live.map_or(last, |(level, _)| level);
        let pictures = Pictures::render(data, level)?;
        Ok(Self {
            level,
            selectable: selectable(data, &pictures),
            pictures,
            hover: None,
            hover_button: None,
            selected: None,
            live,
            numbers,
        })
    }

    pub fn set_level(&mut self, data: &GameData, level: u8) -> Result<(), String> {
        if level == self.level || !LEVELS.contains(&level) {
            return Ok(());
        }
        self.pictures = Pictures::render(data, level)?;
        self.selectable = selectable(data, &self.pictures);
        self.level = level;
        self.hover = None;
        self.selected = None;
        Ok(())
    }

    fn live_room(&self) -> Option<u8> {
        self.live
            .filter(|&(level, _)| level == self.level)
            .map(|(_, room)| room)
    }

    fn geometry(&self, output: (u32, u32)) -> Geometry {
        let (width, height) = (output.0 as f32, output.1 as f32);
        let unit = (width / WIDTH as f32).min(height / 400.0);
        let bar = (BAR * unit).round();
        let margin = MARGIN * unit;
        let area = FRect::new(
            margin,
            bar + margin,
            (width - 2.0 * margin).max(1.0),
            (height - 2.0 * (bar + margin)).max(1.0),
        );
        let p = &self.pictures;
        let zoom = (area.w / p.width as f32).min(area.h / p.height as f32);
        let (w, h) = (p.width as f32 * zoom, p.height as f32 * zoom);
        let map = FRect::new(
            (area.x + (area.w - w) / 2.0).round(),
            (area.y + (area.h - h) / 2.0).round(),
            w.round(),
            h.round(),
        );
        Geometry {
            width,
            height,
            unit,
            map,
            zoom,
        }
    }

    /// The part of the map a room answers for. Rooms in a column share
    /// the six lines of floor between them, so each takes half.
    fn room_rect(&self, g: &Geometry, room: u8) -> Option<FRect> {
        let cell = self.pictures.layout.cell(room)?;
        let overlap = (ROOM_HEIGHT - ROOM_PITCH) as f32 / 2.0;
        Some(FRect::new(
            g.map.x + (f32::from(cell.column) * ROOM_WIDTH as f32 * g.zoom).round(),
            g.map.y + ((f32::from(cell.row) * ROOM_PITCH as f32 + overlap) * g.zoom).round(),
            (ROOM_WIDTH as f32 * g.zoom).round(),
            (ROOM_PITCH as f32 * g.zoom).round(),
        ))
    }

    fn room_at(&self, g: &Geometry, x: f32, y: f32) -> Option<u8> {
        self.pictures
            .layout
            .cells
            .iter()
            .map(|c| c.room)
            .filter(|room| self.selectable.contains(room))
            .find(|&room| self.room_rect(g, room).is_some_and(|r| inside(r, x, y)))
    }

    fn buttons(&self, g: &Geometry, font: &Font) -> [(Button, FRect); 5] {
        let u = g.unit;
        let t = g.text();
        let bar = g.bar();
        let height = (19.0 * u).round();
        let top = ((bar - height) / 2.0).round();
        let title = f32::from(font.width(&self.title())) * t;
        let arrow = f32::from(font.width("<").max(6)) * t + 18.0 * u;
        let centre = g.width / 2.0;
        let resume = f32::from(font.width("Resume")) * t + 24.0 * u;
        let next = centre + title / 2.0 + 10.0 * u;
        let numbers = f32::from(font.width(NUMBERS_LABEL)) * t + 30.0 * u;
        let tools = f32::from(font.width(TOOLS_LABEL)) * t + 18.0 * u;
        [
            (Button::Tools, FRect::new(MARGIN * u, top, tools, height)),
            (
                Button::Previous,
                FRect::new(centre - title / 2.0 - 10.0 * u - arrow, top, arrow, height),
            ),
            (Button::Next, FRect::new(next, top, arrow, height)),
            (
                Button::Numbers,
                FRect::new(next + arrow + 18.0 * u, top, numbers, height),
            ),
            (
                Button::Resume,
                FRect::new(
                    g.width - MARGIN * u - resume,
                    g.height - bar + top,
                    resume,
                    height,
                ),
            ),
        ]
    }

    fn title(&self) -> String {
        format!("Level {}", self.level)
    }

    fn enabled(&self, button: Button) -> bool {
        match button {
            Button::Previous => self.level > *LEVELS.start(),
            Button::Next => self.level < *LEVELS.end(),
            Button::Tools | Button::Numbers | Button::Resume => true,
        }
    }

    /// The pointer moved or clicked, in output pixels.
    pub fn pointer(
        &mut self,
        font: &Font,
        output: (u32, u32),
        x: f32,
        y: f32,
        click: bool,
    ) -> Option<Action> {
        let g = self.geometry(output);
        self.selected = None;
        self.hover_button = self
            .buttons(&g, font)
            .into_iter()
            .find(|&(button, rect)| self.enabled(button) && inside(rect, x, y))
            .map(|(button, _)| button);
        self.hover = self
            .hover_button
            .is_none()
            .then(|| self.room_at(&g, x, y))
            .flatten();
        if !click {
            return None;
        }
        if let Some(room) = self.hover {
            return Some(Action::Teleport(self.level, room));
        }
        match self.hover_button? {
            Button::Previous => Some(Action::Level(self.level - 1)),
            Button::Next => Some(Action::Level(self.level + 1)),
            Button::Numbers => {
                self.numbers = !self.numbers;
                Some(Action::Numbers)
            }
            Button::Resume => Some(Action::Close),
            Button::Tools => Some(Action::Tools),
        }
    }

    pub fn leave(&mut self) {
        self.hover = None;
        self.hover_button = None;
    }

    pub fn key(&mut self, key: Keycode) -> Option<Action> {
        let step = match key {
            Keycode::F3 => return Some(Action::Close),
            Keycode::Escape | Keycode::Backspace => return Some(Action::Tools),
            Keycode::N => {
                self.numbers = !self.numbers;
                return Some(Action::Numbers);
            }
            Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                return self
                    .selected
                    .or(self.hover)
                    .map(|room| Action::Teleport(self.level, room));
            }
            Keycode::PageUp | Keycode::Comma => {
                return self
                    .enabled(Button::Previous)
                    .then(|| Action::Level(self.level - 1));
            }
            Keycode::PageDown | Keycode::Period => {
                return self
                    .enabled(Button::Next)
                    .then(|| Action::Level(self.level + 1));
            }
            Keycode::Left => (-1, 0),
            Keycode::Right => (1, 0),
            Keycode::Up => (0, -1),
            Keycode::Down => (0, 1),
            _ => return None,
        };
        let layout = &self.pictures.layout;
        let from = self
            .selected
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
        self.hover = None;
        None
    }

    fn status(&self) -> String {
        let Some(room) = self.selected.or(self.hover) else {
            return "Choose a room to play from there".into();
        };
        let mut text = format!("Room {room}");
        let layout = &self.pictures.layout;
        if room == layout.start {
            text += ", start";
        }
        if layout.exits.contains(&room) {
            text += ", end";
        }
        if self.live_room() == Some(room) {
            text += ", the Prince is here";
        }
        text
    }
}

fn selectable(data: &GameData, pictures: &Pictures) -> Vec<u8> {
    pictures
        .layout
        .cells
        .iter()
        .map(|c| c.room)
        .filter(|&room| map::reachable(data, pictures.number, room))
        .collect()
}

fn inside(r: FRect, x: f32, y: f32) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

/// Textures for the map picture and for lettering in the game font.
pub struct Painter<'a> {
    creator: &'a TextureCreator<WindowContext>,
    picture: Option<((u8, u32, u32), Texture<'a>)>,
    labels: HashMap<(String, [u8; 3], bool), (Texture<'a>, u32)>,
    /// Rows of the lettering, measured once from the font.
    ink: (u32, u32),
}

/// Lettering is drawn on a row like the menu bar's, baseline 18.
const ROW: usize = 23;
const BASELINE: i16 = 18;

impl<'a> Painter<'a> {
    pub fn new(creator: &'a TextureCreator<WindowContext>, font: &Font) -> Self {
        let mut screen = Screen::new([[0; 3]; 256]);
        screen.pixels.fill(0);
        font.draw(&mut screen, 0, BASELINE, "ARgyl1|", 1);
        let rows: Vec<usize> = (0..ROW)
            .filter(|&y| screen.pixels[y * WIDTH..(y + 1) * WIDTH].contains(&1))
            .collect();
        let ink = match (rows.first(), rows.last()) {
            (Some(&a), Some(&b)) => (a as u32, b as u32 + 1),
            _ => (4, 20),
        };
        Self {
            creator,
            picture: None,
            labels: HashMap::new(),
            ink,
        }
    }

    /// Forget the map picture when the map closes.
    pub fn release(&mut self) {
        self.picture = None;
    }

    /// Lettering in one colour on a clear row. An outlined label is one
    /// font pixel larger all round, with a dark ring around every stroke.
    fn label(
        &mut self,
        font: &Font,
        text: &str,
        colour: [u8; 3],
        outline: bool,
    ) -> Result<(), String> {
        let key = (text.to_owned(), colour, outline);
        if self.labels.contains_key(&key) {
            return Ok(());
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
        Ok(())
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
        self.label(font, &text, NUMBER, true)?;
        let (texture, width) = &self.labels[&(text, NUMBER, true)];
        let (w, h) = (*width as f32 * whole, (ROW + 2) as f32 * whole);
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

    /// Draw text with its row's top left at (x, y), `scale` output pixels
    /// to a font pixel. Returns the width.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        canvas: &mut WindowCanvas,
        font: &Font,
        text: &str,
        colour: [u8; 3],
        x: f32,
        y: f32,
        scale: f32,
    ) -> Result<f32, String> {
        self.label(font, text, colour, false)?;
        let (texture, width) = &self.labels[&(text.to_owned(), colour, false)];
        let w = *width as f32 * scale;
        canvas
            .copy(
                texture,
                None,
                FRect::new(x.round(), y.round(), w, ROW as f32 * scale),
            )
            .map_err(|e| e.to_string())?;
        Ok(w)
    }

    /// A small tag in the corner of a room: lettering on a dark plate.
    #[allow(clippy::too_many_arguments)]
    fn badge(
        &mut self,
        canvas: &mut WindowCanvas,
        font: &Font,
        text: &str,
        colour: [u8; 3],
        x: f32,
        y: f32,
        scale: f32,
    ) -> Result<f32, String> {
        let (top, bottom) = (self.ink.0 as f32 * scale, self.ink.1 as f32 * scale);
        let pad = 2.0 * scale;
        let width = f32::from(font.width(text)) * scale + 2.0 * pad;
        let height = bottom - top + 2.0 * pad;
        fill(canvas, FRect::new(x, y, width, height), [0, 0, 0], 150)?;
        self.text(canvas, font, text, colour, x + pad, y + pad - top, scale)?;
        Ok(height)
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
        canvas.set_draw_color(BACKGROUND);
        canvas.clear();
        self.picture(canvas, view, &g)?;
        let u = g.unit;
        let line = (u * 0.75).round().max(1.0);
        let scale = (u * 0.67).round().max(1.0);
        let layout = &view.pictures.layout;
        for cell in &layout.cells {
            if !view.selectable.contains(&cell.room)
                && let Some(rect) = view.room_rect(&g, cell.room)
            {
                fill(canvas, rect, [0, 0, 0], 120)?;
            }
        }
        let inset = 2.0 * line + 2.0 * scale;
        let mut tags: Vec<(u8, &str, [u8; 3])> = vec![(layout.start, "Start", START)];
        tags.extend(layout.exits.iter().map(|&room| (room, "End", END)));
        // The numbers belong to the plain map: highlights go over them.
        if view.numbers {
            let edge = (u / 4.0).round().max(1.0);
            let whole = (0.6 * u).round().max(1.0);
            for room in layout.cells.iter().map(|c| c.room) {
                let Some(rect) = view.room_rect(&g, room) else {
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
                // Below when Start or End in the top left reaches across.
                let tag = tags
                    .iter()
                    .filter(|t| t.0 == room)
                    .map(|t| font.width(t.1))
                    .max()
                    .unwrap_or(-100);
                let tag_right = rect.x + inset + (f32::from(tag) + 4.0) * scale;
                let number_left = rect.x + rect.w
                    - inset
                    - (f32::from(font.width(&room.to_string())) + 2.0) * whole;
                let below = tag_right + whole > number_left;
                self.number(canvas, font, room, rect, inset, whole, below)?;
            }
        }
        // Landmarks first, then the Prince, the pointer and the keyboard.
        for &(room, _, colour) in &tags {
            if let Some(rect) = view.room_rect(&g, room) {
                frame(canvas, rect, line, colour, 170)?;
            }
        }
        if let Some(rect) = view.live_room().and_then(|r| view.room_rect(&g, r)) {
            frame(canvas, rect, 2.0 * line, CURRENT, 255)?;
        }
        for (room, colour) in [(view.hover, HOVER), (view.selected, SELECTED)] {
            if let Some(rect) = room.and_then(|r| view.room_rect(&g, r)) {
                fill(canvas, rect, [255, 255, 255], 28)?;
                frame(canvas, rect, 2.0 * line, colour, 255)?;
            }
        }
        for room in layout.cells.iter().map(|c| c.room) {
            let Some(rect) = view.room_rect(&g, room) else {
                continue;
            };
            let mut y = rect.y + inset;
            if view.hover == Some(room) || view.selected == Some(room) {
                let text = format!("Room {room}");
                y += self.badge(canvas, font, &text, WHITE, rect.x + inset, y, scale)? + scale;
            }
            for &(_, text, colour) in tags.iter().filter(|t| t.0 == room) {
                y += self.badge(canvas, font, text, colour, rect.x + inset, y, scale)? + scale;
            }
        }
        self.bars(canvas, view, &g, font)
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
        let key = (view.level, size.0, size.1);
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

    fn bars(
        &mut self,
        canvas: &mut WindowCanvas,
        view: &DevMap,
        g: &Geometry,
        font: &Font,
    ) -> Result<(), String> {
        let u = g.unit;
        let t = g.text();
        let bar = g.bar();
        let rule = u.round().max(1.0);
        let footer = g.height - bar;
        fill(canvas, FRect::new(0.0, 0.0, g.width, bar), WHITE, 255)?;
        fill(
            canvas,
            FRect::new(0.0, bar - rule, g.width, rule),
            BLACK,
            255,
        )?;
        fill(canvas, FRect::new(0.0, footer, g.width, bar), WHITE, 255)?;
        fill(canvas, FRect::new(0.0, footer, g.width, rule), BLACK, 255)?;
        // The lettering sits on its row as in the menu bar.
        let row = |top: f32| top + ((bar - ROW as f32 * t) / 2.0).round();
        self.text(canvas, font, "Game Map", BLACK, 11.0 * u, row(0.0), t)?;
        let title = view.title();
        let title_w = f32::from(font.width(&title)) * t;
        self.text(
            canvas,
            font,
            &title,
            BLACK,
            g.width / 2.0 - title_w / 2.0,
            row(0.0),
            t,
        )?;
        self.text(
            canvas,
            font,
            &view.status(),
            BLACK,
            11.0 * u,
            row(footer),
            t,
        )?;
        for (button, rect) in view.buttons(g, font) {
            let label = match button {
                Button::Tools => TOOLS_LABEL,
                Button::Previous => "<",
                Button::Next => ">",
                Button::Numbers => NUMBERS_LABEL,
                Button::Resume => "Resume",
            };
            let enabled = view.enabled(button);
            let hot = view.hover_button == Some(button);
            fill(canvas, rect, BLACK, 255)?;
            if !hot {
                let inner = FRect::new(
                    rect.x + rule,
                    rect.y + rule,
                    rect.w - 2.0 * rule,
                    rect.h - 2.0 * rule,
                );
                fill(canvas, inner, WHITE, 255)?;
            }
            let colour = match (enabled, hot) {
                (false, _) => [160, 160, 160],
                (true, true) => WHITE,
                (true, false) => BLACK,
            };
            let w = f32::from(font.width(label)) * t;
            let top = if button == Button::Resume {
                footer
            } else {
                0.0
            };
            let mut x = rect.x + (rect.w - w) / 2.0;
            if button == Button::Numbers {
                // A check box like the menus' marks, then the label.
                let ink = if hot { WHITE } else { BLACK };
                let side = (10.0 * u).round();
                let bx = rect.x + (6.0 * u).round();
                let by = rect.y + ((rect.h - side) / 2.0).round();
                frame(canvas, FRect::new(bx, by, side, side), rule, ink, 255)?;
                if view.numbers {
                    let mark = (side / 2.0).round();
                    let at = ((side - mark) / 2.0).round();
                    fill(canvas, FRect::new(bx + at, by + at, mark, mark), ink, 255)?;
                }
                x = bx + side + (6.0 * u).round();
            }
            self.text(canvas, font, label, colour, x, row(top), t)?;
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
    use sdl3::{event::Event, keyboard::Mod};

    // Rooms 1 2 3 in a row, room 4 below room 2 with nowhere to stand.
    fn sample(level: u8) -> DevMap {
        let cell = |room, column, row| Cell { room, column, row };
        let layout = Layout {
            columns: 3,
            rows: 2,
            cells: vec![cell(1, 0, 0), cell(2, 1, 0), cell(3, 2, 0), cell(4, 1, 1)],
            start: 1,
            exits: vec![3],
        };
        let (width, height) = (3 * ROOM_WIDTH, 2 * ROOM_PITCH + 6);
        DevMap {
            level,
            pictures: Pictures {
                number: level,
                layout,
                pixels: vec![0; width * height * 3],
                width,
                height,
            },
            selectable: vec![1, 2, 3],
            hover: None,
            hover_button: None,
            selected: None,
            live: Some((level, 2)),
            numbers: false,
        }
    }

    fn centre(r: FRect) -> (f32, f32) {
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    #[test]
    fn the_map_fills_the_space_between_the_bars_and_keeps_its_shape() {
        let view = sample(3);
        for output in [(640, 400), (1920, 1200), (1920, 1080), (2560, 1080)] {
            let g = view.geometry(output);
            let (w, h) = (output.0 as f32, output.1 as f32);
            assert!(g.map.x >= 0.0 && g.map.x + g.map.w <= w + 0.5);
            assert!(g.map.y >= g.bar() && g.map.y + g.map.h <= h - g.bar() + 0.5);
            let shape = g.map.w / g.map.h;
            let picture = view.pictures.width as f32 / view.pictures.height as f32;
            assert!((shape - picture).abs() < 0.02, "{output:?}");
            // It reaches the margins across or between the bars.
            let margin = MARGIN * g.unit;
            let across = (g.map.w - (w - 2.0 * margin)).abs() < 1.0;
            let down = (g.map.h - (h - 2.0 * (g.bar() + margin))).abs() < 1.0;
            assert!(across || down, "{output:?}");
        }
    }

    #[test]
    fn clicking_a_room_starts_there_and_walls_do_nothing() {
        let font = Font::default();
        let mut view = sample(3);
        let output = (1920, 1200);
        let g = view.geometry(output);
        let (x, y) = centre(view.room_rect(&g, 3).unwrap());
        assert_eq!(view.pointer(&font, output, x, y, false), None);
        assert_eq!(view.hover, Some(3));
        assert_eq!(view.status(), "Room 3, end");
        assert_eq!(
            view.pointer(&font, output, x, y, true),
            Some(Action::Teleport(3, 3))
        );
        let (x, y) = centre(view.room_rect(&g, 4).unwrap());
        assert_eq!(view.pointer(&font, output, x, y, true), None);
        assert_eq!(view.hover, None);
        assert_eq!(view.pointer(&font, output, 1.0, 1.0, true), None);
        view.leave();
        assert_eq!(view.status(), "Choose a room to play from there");
    }

    #[test]
    fn the_bar_buttons_go_back_change_level_and_resume() {
        let font = Font::default();
        let output = (1280, 800);
        for (level, previous, next) in [(1, false, true), (7, true, true), (14, true, false)] {
            let mut view = sample(level);
            let g = view.geometry(output);
            let buttons = view.buttons(&g, &font);
            let click = |view: &mut DevMap, i: usize| {
                let (x, y) = centre(buttons[i].1);
                view.pointer(&font, output, x, y, true)
            };
            assert_eq!(click(&mut view, 0), Some(Action::Tools));
            assert_eq!(
                click(&mut view, 1),
                previous.then_some(Action::Level(level - 1))
            );
            assert_eq!(
                click(&mut view, 2),
                next.then_some(Action::Level(level + 1))
            );
            assert_eq!(click(&mut view, 3), Some(Action::Numbers));
            assert!(view.numbers);
            assert_eq!(click(&mut view, 3), Some(Action::Numbers));
            assert!(!view.numbers);
            assert_eq!(click(&mut view, 4), Some(Action::Close));
            // The controls do not overlap one another.
            for (i, (_, a)) in buttons.iter().enumerate() {
                for (_, b) in &buttons[i + 1..] {
                    assert!(
                        a.x + a.w <= b.x
                            || b.x + b.w <= a.x
                            || a.y + a.h <= b.y
                            || b.y + b.h <= a.y
                    );
                }
            }
        }
    }

    #[test]
    fn keys_walk_the_rooms_and_enter_starts_there() {
        let mut view = sample(5);
        assert_eq!(view.key(Keycode::Return), None);
        // The first arrow leaves the Prince's room.
        assert_eq!(view.key(Keycode::Right), None);
        assert_eq!(view.selected, Some(3));
        assert_eq!(view.key(Keycode::Right), None);
        assert_eq!(view.selected, Some(3));
        // Room 4 below has nowhere to stand.
        assert_eq!(view.key(Keycode::Down), None);
        assert_eq!(view.selected, Some(3));
        view.key(Keycode::Left);
        view.key(Keycode::Left);
        assert_eq!(view.status(), "Room 1, start");
        assert_eq!(view.key(Keycode::KpEnter), Some(Action::Teleport(5, 1)));
        assert_eq!(view.key(Keycode::PageUp), Some(Action::Level(4)));
        assert_eq!(view.key(Keycode::Period), Some(Action::Level(6)));
        assert_eq!(view.key(Keycode::N), Some(Action::Numbers));
        assert!(view.numbers);
        assert_eq!(view.key(Keycode::F3), Some(Action::Close));
        assert_eq!(view.key(Keycode::Escape), Some(Action::Tools));
        assert_eq!(sample(1).key(Keycode::Comma), None);
        assert_eq!(sample(14).key(Keycode::PageDown), None);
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
