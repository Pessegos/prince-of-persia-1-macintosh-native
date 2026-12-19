//! The Cutscene Viewer, as in the PoP2 port: a card for each of the game's
//! scenes, closed until a game shows it, and a replay of any open one over
//! the frozen game, which it leaves exactly as it was. F3's own viewer has
//! every chapter open, whatever the player has seen, and notes nothing.
use crate::{
    menu::Command,
    ui::{self, Align, Answers, Canvas, Photo, Rect, Rgb, Target},
};
use pop1mac::{
    chapters::{self, ALL, Chapter, Chapters},
    cinema::Cinema,
    data::GameData,
    mixer::Mixer,
    preferences::Preferences,
    screen::{Screen, WIDTH},
    timing::Speed,
};
use sdl3::{event::Event, gamepad::Button, keyboard::Keycode, mouse::MouseButton};
use std::{
    cell::Cell,
    path::Path,
    time::{Duration, Instant},
};

/// The chapters seen in any game, and those the viewer has already shown
/// open. The saves are the Mac's, too small to hold them.
const SEEN: &str = "cutscenes";
const SHOWN: &str = "cutscenes shown";

/// The page fills the room above the strip where the game shows its time.
const PANEL: Rect = Rect::new(16, 8, 623, 375);
const BACK: Rect = Rect::new(535, 14, 603, 34);
const COLUMNS: usize = 4;
const LEFT: i32 = 36;
const TOP: i32 = 42;
const CARD_WIDTH: i32 = 132;
const CARD_HEIGHT: i32 = 100;
const COLUMN_PITCH: i32 = 145;
const ROW_PITCH: i32 = 110;
/// The classic page's rows; a wide page's cards may need fewer.
const ROWS: i32 = 3;
/// Inside a card: the cover, 16 by 9 as in the PoP2 port, and below it a
/// band for two lines of its title.
const COVER_WIDTH: usize = 128;
const COVER_HEIGHT: usize = 72;
const LINE: i32 = 11;
const FACE: Rgb = [0x25; 3];
const BAND_CHOSEN: Rgb = [0x49, 0x3c, 0x25];
const VEIL: Rgb = [0x10; 3];

/// A closed chapter shows its cover as this many columns of dark blocks;
/// opening it refines them through these, one a frame, as a console's
/// mosaic fade does (the PoP2 port's numbers).
const VEIL_COLUMNS: usize = 16;
const REVEAL_COLUMNS: [usize; 16] = [
    18, 20, 23, 26, 30, 34, 39, 44, 51, 58, 66, 76, 87, 100, 115, 130,
];
/// The veil's stages and the whole cover after them.
const STAGES: usize = REVEAL_COLUMNS.len() + 1;
const VEIL_DEPTH: f32 = 0.6;
/// Whole frames a second, nothing blended between them.
const RATE: f32 = 15.0;
const DELAY: f32 = 0.6;
/// Each further chapter opened together starts this much later.
const NEXT: f32 = 0.35;
/// Once whole, the border glows (seconds): up to bright, held, cooled to
/// gold, then back to the card's own; a band of light crosses the cover.
const GLOW: f32 = 1.6;
const GLOW_IN: f32 = 0.3;
const GLOW_HOLD: f32 = 0.2;
const GLOW_COOL: f32 = 0.75;
const SWEEP: f32 = 0.9;

pub enum Reply {
    None,
    Back,
    Command(Command),
}

struct Card {
    chapter: Chapter,
    open: bool,
    cover: Photo,
    /// The cover as dark blocks, as a closed chapter shows it.
    veil: Photo,
}

/// Chapters opened since the viewer was last shown, coming into view.
struct Reveal {
    started: Instant,
    /// Card, its veil's later stages and its cover under the band of light,
    /// a picture for each frame, made before the first is shown.
    cards: Vec<(usize, Vec<Photo>, Vec<Photo>)>,
}

pub struct Viewer {
    cards: Vec<Card>,
    selected: usize,
    on_back: bool,
    hover: Option<usize>,
    reveal: Option<Reveal>,
    /// The time the page was last drawn for, and the frame each reveal
    /// had reached then.
    now: Instant,
    frames: Vec<i32>,
    /// The reveal was heard.
    heard: bool,
    back: &'static str,
    /// F3's viewer.
    developer: bool,
    /// How much wider than the classic page it was last drawn.
    spread: Cell<i32>,
}

/// How a window `units` wide (by 400) lays the page out, as the PoP2 port's
/// viewer: (spread, shift). The page fills any window wider than the game's,
/// never centred.
pub fn wide_layout(units: i32) -> (i32, i32) {
    let extra = units - WIDTH as i32;
    (if extra >= 2 { extra } else { 0 }, 0)
}

fn kept(prefs: &Preferences, key: &str) -> Chapters {
    Chapters::parse(prefs.get(key).unwrap_or_default())
}

/// Note in Preferences.txt the chapters a game has just shown.
pub fn keep(prefs: &mut Preferences, dir: &Path, chapters: Chapters) -> Result<(), String> {
    let seen = kept(prefs, SEEN);
    if chapters.without(seen).is_empty() {
        return Ok(());
    }
    prefs.set(SEEN, &seen.with(chapters).to_string());
    prefs.write(dir)
}

/// The page, its covers made the first time it opens. The chapters opened
/// since it last showed come into view.
pub fn open(
    data: &GameData,
    made: &mut Option<Vec<Photo>>,
    prefs: &mut Preferences,
    dir: &Path,
    back_to_menu: bool,
) -> Result<Viewer, String> {
    let covers = ready(data, made)?;
    let (seen, shown) = (kept(prefs, SEEN), kept(prefs, SHOWN));
    let page = Viewer::new(covers, seen, seen.without(shown), back_to_menu);
    if seen != shown {
        prefs.set(SHOWN, &seen.to_string());
        prefs.write(dir)?;
    }
    Ok(page)
}

/// F3's page: every chapter is open, and Preferences.txt stays as it is.
pub fn open_for_tools(data: &GameData, made: &mut Option<Vec<Photo>>) -> Result<Viewer, String> {
    Ok(Viewer::for_tools(ready(data, made)?))
}

/// The covers, made if they are not yet.
fn ready<'a>(data: &GameData, made: &'a mut Option<Vec<Photo>>) -> Result<&'a [Photo], String> {
    Ok(match made {
        Some(covers) => covers,
        None => made.insert(covers(data)?),
    })
}

/// The covers of every chapter, made once from the player's own files.
pub fn covers(data: &GameData) -> Result<Vec<Photo>, String> {
    ALL.iter()
        .map(|&chapter| {
            let (width, height, rgb) = chapters::cover(data, chapter)?;
            Ok(Photo::new(width, height, rgb))
        })
        .collect()
}

/// `cover` as `columns` columns of blocks of its own colours, darkened
/// this much toward black.
fn blocks(cover: &Photo, columns: usize, depth: f32) -> Photo {
    let rows = (columns * cover.height).div_ceil(cover.width).max(1);
    let mut rgb = cover.reduced(columns, rows);
    for pixel in rgb.as_chunks_mut::<3>().0 {
        *pixel = ui::mix(*pixel, VEIL, depth);
    }
    Photo::new(columns, rows, rgb)
}

/// The cover with the band of light `glow` seconds into its glow.
fn shine(cover: &Photo, glow: f32) -> Photo {
    let (wide, tall) = (cover.width as f32, cover.height as f32);
    let lean = tall * 0.6;
    let head = -wide * 0.25 + (wide * 1.5 + lean) * glow / SWEEP;
    let mut rgb = cover.rgb.to_vec();
    for y in 0..cover.height {
        let slant = lean * y as f32 / tall;
        for (offset, breadth) in [(0.0, wide * 0.16), (wide * 0.23, wide * 0.04)] {
            let right = head - offset - slant;
            let first = (right - breadth).ceil().max(0.0);
            let last = right.floor().min(wide - 1.0);
            if last < first {
                continue;
            }
            for x in first as usize..=last as usize {
                let at = (y * cover.width + x) * 3;
                let was = [rgb[at], rgb[at + 1], rgb[at + 2]];
                rgb[at..at + 3].copy_from_slice(&ui::mix(was, ui::TEXT, 90.0 / 255.0));
            }
        }
    }
    Photo::new(cover.width, cover.height, rgb)
}

fn cover_rect(card: Rect) -> Rect {
    Rect::new(
        card.left + 2,
        card.top + 2,
        card.left + 1 + COVER_WIDTH as i32,
        card.top + 1 + COVER_HEIGHT as i32,
    )
}

impl Viewer {
    /// The page with the chapters `seen` open; those in `new` open before
    /// the player's eyes. `covers` holds every chapter's, in order.
    pub fn new(covers: &[Photo], seen: Chapters, new: Chapters, back_to_menu: bool) -> Self {
        let cards: Vec<Card> = ALL
            .iter()
            .zip(covers)
            .map(|(&chapter, cover)| Card {
                chapter,
                open: seen.contains(chapter),
                cover: cover.clone(),
                veil: blocks(cover, VEIL_COLUMNS, VEIL_DEPTH),
            })
            .collect();
        let opening: Vec<usize> = (0..cards.len())
            .filter(|&i| new.contains(cards[i].chapter))
            .collect();
        let mut page = Self {
            frames: vec![i32::MIN; cards.len()],
            heard: false,
            cards,
            selected: Self::furthest(seen),
            on_back: false,
            hover: None,
            reveal: None,
            now: Instant::now(),
            back: if back_to_menu { "Back" } else { "Close" },
            developer: false,
            spread: Cell::new(0),
        };
        page.reveal(&opening);
        page
    }

    /// F3's page: every chapter open, the first one chosen, and Back to
    /// the tools.
    pub fn for_tools(covers: &[Photo]) -> Self {
        Self {
            selected: 0,
            developer: true,
            ..Self::new(covers, Chapters::EVERY, Chapters::default(), true)
        }
    }

    pub fn developer(&self) -> bool {
        self.developer
    }

    /// The card the page opens on, as in the PoP2 port: the furthest the
    /// story went. Running out of time is no part of it.
    fn furthest(seen: Chapters) -> usize {
        ALL.iter()
            .rposition(|&c| c != Chapter::TimeRunsOut && seen.contains(c))
            .unwrap_or(0)
    }

    /// Open these cards before the player's eyes, the first one chosen.
    fn reveal(&mut self, opening: &[usize]) {
        let Some(&first) = opening.first() else {
            return;
        };
        self.selected = first;
        self.now = Instant::now();
        self.heard = false;
        self.frames.fill(i32::MIN);
        let cards = opening
            .iter()
            .map(|&i| {
                let cover = &self.cards[i].cover;
                let stages = REVEAL_COLUMNS
                    .iter()
                    .enumerate()
                    .map(|(stage, &columns)| {
                        let depth = VEIL_DEPTH * (1.0 - (stage + 1) as f32 / STAGES as f32);
                        blocks(cover, columns, depth)
                    })
                    .collect();
                let glints = (0..(SWEEP * RATE).ceil() as usize)
                    .map(|frame| shine(cover, frame as f32 / RATE))
                    .collect();
                (i, stages, glints)
            })
            .collect();
        self.reveal = Some(Reveal {
            started: self.now,
            cards,
        });
    }

    /// Cards across: as many as the page has room for, as the PoP2 port's
    /// viewer lays out a wider window, and never fewer than the classic four.
    fn columns(&self) -> usize {
        let available = WIDTH as i32 + self.spread.get() - 2 * LEFT;
        let fit = ((available + COLUMN_PITCH - CARD_WIDTH) / COLUMN_PITCH).max(1) as usize;
        fit.clamp(COLUMNS, self.cards.len().max(COLUMNS))
    }

    fn card_rect(&self, index: usize) -> Rect {
        let columns = self.columns();
        let spread = self.spread.get();
        // A wide page spreads its columns over all of its width.
        let pitch = if spread == 0 || columns < 2 {
            COLUMN_PITCH as f32
        } else {
            let available = WIDTH as i32 + spread - 2 * LEFT;
            (available - CARD_WIDTH) as f32 / (columns - 1) as f32
        };
        // Fewer rows than the classic three stand in the middle of their room.
        let rows = self.cards.len().div_ceil(columns) as i32;
        let first = TOP + (ROWS - rows).max(0) * ROW_PITCH / 2;
        let (column, row) = (index % columns, (index / columns) as i32);
        let left = LEFT + (column as f32 * pitch).round() as i32;
        let top = first + row * ROW_PITCH;
        Rect::new(left, top, left + CARD_WIDTH - 1, top + CARD_HEIGHT - 1)
    }

    fn back_rect(&self) -> Rect {
        BACK.moved(self.spread.get())
    }

    /// Move a reveal on to `now`. True when the page shows something new.
    pub fn animate(&mut self, now: Instant) -> bool {
        let Some(reveal) = &self.reveal else {
            return false;
        };
        self.now = now;
        let mut changed = false;
        let mut done = true;
        for (order, (card, _, _)) in reveal.cards.iter().enumerate() {
            let frame = Self::frame_of(reveal, order, now);
            if frame != self.frames[*card] {
                self.frames[*card] = frame;
                changed = true;
            }
            if (frame as f32) < STAGES as f32 + GLOW * RATE {
                done = false;
            }
        }
        if done {
            self.reveal = None;
            changed = true;
        }
        changed
    }

    /// Whether a chapter is opening.
    pub fn moving(&self) -> bool {
        self.reveal.is_some()
    }

    /// The frame a card's reveal has reached: negative while it waits.
    fn frame_of(reveal: &Reveal, order: usize, now: Instant) -> i32 {
        let elapsed =
            now.duration_since(reveal.started).as_secs_f32() - DELAY - NEXT * order as f32;
        if elapsed < 0.0 {
            -1
        } else {
            (elapsed * RATE + 1e-4) as i32
        }
    }

    fn play(&mut self) -> Reply {
        match self.cards.get(self.selected) {
            Some(card) if card.open => Reply::Command(Command::Play(card.chapter)),
            _ => Reply::None,
        }
    }

    pub fn key(&mut self, key: Keycode) -> Reply {
        let count = self.cards.len();
        let columns = self.columns();
        let column = self.selected % columns;
        match key {
            Keycode::Escape | Keycode::Backspace => return Reply::Back,
            Keycode::Return | Keycode::KpEnter | Keycode::Space => {
                return if self.on_back {
                    Reply::Back
                } else {
                    self.play()
                };
            }
            Keycode::Tab => self.on_back = !self.on_back,
            // The chosen chapter opens once more, sound and all.
            Keycode::R if self.developer => {
                self.on_back = false;
                self.reveal(&[self.selected]);
            }
            _ if self.on_back => {
                if matches!(key, Keycode::Down | Keycode::Left) {
                    self.on_back = false;
                }
            }
            Keycode::Left if column > 0 => self.selected -= 1,
            Keycode::Right if column + 1 < columns && self.selected + 1 < count => {
                self.selected += 1;
            }
            Keycode::Right if column + 1 == columns => self.on_back = self.selected < columns,
            Keycode::Up if self.selected >= columns => self.selected -= columns,
            Keycode::Up => self.on_back = true,
            Keycode::Down if self.selected + columns < count => self.selected += columns,
            Keycode::Down if self.selected / columns < (count - 1) / columns => {
                self.selected = count - 1;
            }
            Keycode::Home | Keycode::PageUp => self.selected = 0,
            Keycode::End | Keycode::PageDown => self.selected = count - 1,
            _ => (),
        }
        Reply::None
    }

    /// For the menus' sounds: Back, or a card, which Enter plays once open.
    fn target(&self, card: Option<usize>) -> Target {
        let Some(index) = card else {
            return Target::new(0, 0);
        };
        Target {
            answers: if self.cards[index].open {
                Answers::Press
            } else {
                Answers::Click
            },
            ..Target::new(0, 1 + index)
        }
    }

    pub fn pointed(&self, x: i32, y: i32) -> Option<Target> {
        if self.back_rect().contains(x, y) {
            return Some(self.target(None));
        }
        let card = (0..self.cards.len()).find(|&i| self.card_rect(i).contains(x, y))?;
        Some(self.target(Some(card)))
    }

    pub fn focused(&self) -> Option<Target> {
        Some(self.target((!self.on_back).then_some(self.selected)))
    }

    /// Whether the first chapter just started to open, which is heard.
    pub fn opens(&mut self) -> bool {
        let started = self.reveal.is_some() && self.frames.iter().any(|&frame| frame >= 0);
        let first = started && !self.heard;
        self.heard |= started;
        first
    }

    pub fn pointer(&mut self, x: i32, y: i32, click: bool) -> Reply {
        if self.back_rect().contains(x, y) {
            self.hover = None;
            if click {
                return Reply::Back;
            }
            return Reply::None;
        }
        self.hover = (0..self.cards.len()).find(|&i| self.card_rect(i).contains(x, y));
        if let (true, Some(index)) = (click, self.hover) {
            self.selected = index;
            self.on_back = false;
            return self.play();
        }
        Reply::None
    }

    pub fn render(&self, canvas: &mut Canvas<'_>) {
        // The page lays itself out for its width, as the PoP2 port's does,
        // and answers the pointer as it was last drawn.
        self.spread.set(canvas.spread());
        canvas.panel(Rect::new(
            PANEL.left,
            PANEL.top,
            PANEL.right + self.spread.get(),
            PANEL.bottom,
        ));
        let title = if self.developer {
            "Cutscene Viewer - Dev Tools"
        } else {
            "Cutscene Viewer"
        };
        canvas.heading(title, 36, 20, ui::ACCENT, Align::Left);
        canvas.small_button(self.back_rect(), self.back, self.on_back, true);
        for (index, card) in self.cards.iter().enumerate() {
            self.render_card(canvas, index, card);
        }
    }

    fn render_card(&self, canvas: &mut Canvas<'_>, index: usize, card: &Card) {
        let rect = self.card_rect(index);
        let chosen = index == self.selected && !self.on_back;
        let opening = self.reveal.as_ref().and_then(|reveal| {
            reveal
                .cards
                .iter()
                .find(|(i, _, _)| *i == index)
                .map(|(_, stages, glints)| (self.frames[index], stages, glints))
        });
        canvas.fill(rect, FACE);
        let band = Rect::new(
            rect.left + 1,
            rect.top + 3 + COVER_HEIGHT as i32,
            rect.right - 1,
            rect.bottom - 1,
        );
        canvas.fill(band, if chosen { BAND_CHOSEN } else { FACE });
        let inside = cover_rect(rect);
        // How far the cover has come into view, 0 (veiled) to STAGES.
        let stage = match opening {
            Some((frame, _, _)) => frame.clamp(0, STAGES as i32) as usize,
            None if card.open => STAGES,
            None => 0,
        };
        let picture = match opening {
            Some((_, stages, _)) if (1..STAGES).contains(&stage) => &stages[stage - 1],
            Some((frame, _, glints)) if stage == STAGES => {
                let glint = (frame - STAGES as i32) as usize;
                glints.get(glint).unwrap_or(&card.cover)
            }
            _ if stage == STAGES => &card.cover,
            _ => &card.veil,
        };
        canvas.photo(inside, picture);
        // The title comes in halfway through, in place of "Chapter N".
        let (x, y) = band.middle();
        let room = band.width() - 8;
        if stage * 2 >= STAGES {
            let colour = if chosen { ui::ACCENT } else { ui::TEXT };
            let title = card.chapter.title();
            match lines(title, room, |text| canvas.small_width(text)) {
                Some((first, second)) => {
                    // Two lines as high as the band's middle allows.
                    let y = y - LINE / 2;
                    canvas.small_middle(first, (x, y), colour, room);
                    canvas.small_middle(second, (x, y + LINE), colour, room);
                }
                None => canvas.small_middle(title, (x, y), colour, room),
            }
        } else {
            let label = format!("Chapter {}", card.chapter.number());
            canvas.small_middle(&label, (x, y), ui::MUTED, room);
        }
        let mut edge = if chosen {
            ui::ACCENT
        } else if self.hover == Some(index) {
            ui::ROW_EDGE_LIT
        } else {
            ui::ROW_EDGE
        };
        if let Some((frame, _, _)) = opening
            && stage == STAGES
        {
            edge = glow(edge, (frame - STAGES as i32) as f32 / RATE);
        }
        if chosen {
            let inner = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
            outline(canvas, inner, edge);
        }
        outline(canvas, rect, edge);
    }
}

/// A title too wide for its card in two lines, each as wide as can be.
fn lines(title: &str, room: i32, width: impl Fn(&str) -> i32) -> Option<(&str, &str)> {
    if width(title) <= room {
        return None;
    }
    title
        .match_indices(' ')
        .map(|(at, _)| (&title[..at], &title[at + 1..]))
        .min_by_key(|(first, second)| width(first).max(width(second)))
}

/// The border `glow` seconds after the cover came whole.
fn glow(rest: Rgb, glow: f32) -> Rgb {
    let lit = GLOW_IN + GLOW_HOLD;
    if glow < GLOW_IN {
        // It brightens a whole frame at a time.
        let rise = (glow * RATE + 1.0) / (GLOW_IN * RATE + 1.0);
        ui::mix(rest, ui::TEXT, rise.min(1.0))
    } else {
        let cool = ((glow - lit) / GLOW_COOL).clamp(0.0, 1.0);
        let fade = ((glow - lit - GLOW_COOL) / (GLOW - lit - GLOW_COOL)).clamp(0.0, 1.0);
        ui::mix(ui::mix(ui::TEXT, ui::ACCENT, cool), rest, fade)
    }
}

fn outline(canvas: &mut Canvas<'_>, rect: Rect, colour: Rgb) {
    let (l, t, r, b) = (rect.left, rect.top, rect.right, rect.bottom);
    canvas.line((l, t), (r, t), colour);
    canvas.line((l, b), (r, b), colour);
    canvas.line((l, t), (l, b), colour);
    canvas.line((r, t), (r, b), colour);
}

/// A paused replay: its picture dimmed and a word over it, as in the PoP2 port.
pub fn paused(canvas: &mut Canvas<'_>) {
    canvas.dim(ui::DIM);
    let (x, y) = (320, 192);
    canvas.text_middle("Cutscene Paused", x + 1, y + 1, ui::BLACK, 600);
    canvas.text_middle("Cutscene Paused", x, y, ui::TEXT, 600);
}

/// What a replay does with an event.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Pause,
    Stop,
}

/// A chapter playing on its own over the frozen game, with its own scene
/// and sound, so the game's clock, random numbers and music stay as they
/// were.
pub struct Replay {
    film: Cinema,
    pub mixer: Mixer,
    pub paused: bool,
    started: Instant,
}

/// A click soon after the film starts is the second half of the double
/// click that started it, not a pause.
const SETTLE: Duration = Duration::from_millis(500);

impl Replay {
    pub fn new(chapter: Chapter, speed: Speed, sounds: bool, music: bool) -> Self {
        let mut film = Cinema::chapter(chapter);
        film.set_speed(speed);
        let mut mixer = Mixer::default();
        // As the scene sounds in the game.
        mixer.overlap = true;
        mixer.set_enabled(sounds, music);
        Self {
            film,
            mixer,
            paused: false,
            started: Instant::now(),
        }
    }

    pub fn playing(&self) -> bool {
        !self.paused
    }

    /// One 60 Hz tick. True when the chapter is over.
    pub fn tick(&mut self, data: &GameData) -> Result<bool, String> {
        let done = self.film.tick(data, self.mixer.busy())?;
        for sound in self.film.sounds.drain(..) {
            self.mixer.play(data, sound);
        }
        Ok(done)
    }

    pub fn render(&self, data: &GameData, screen: &mut Screen) {
        self.film.render(data, screen);
    }

    /// The replay's answer to an event, as the PoP2 port's: Escape, a click
    /// or A pauses and resumes; Space, Backspace, F1 or B goes back to the
    /// chapters.
    pub fn act(&self, event: &Event, controller: bool) -> Option<Act> {
        match event {
            Event::KeyDown {
                keycode: Some(key),
                repeat: false,
                keymod,
                ..
            } if !keymod.intersects(
                sdl3::keyboard::Mod::LALTMOD
                    | sdl3::keyboard::Mod::RALTMOD
                    | sdl3::keyboard::Mod::LGUIMOD
                    | sdl3::keyboard::Mod::RGUIMOD,
            ) =>
            {
                match key {
                    Keycode::Escape => Some(Act::Pause),
                    Keycode::Space | Keycode::Backspace | Keycode::F1 => Some(Act::Stop),
                    _ => None,
                }
            }
            Event::MouseButtonDown {
                mouse_btn: MouseButton::Left,
                ..
            } if self.started.elapsed() >= SETTLE => Some(Act::Pause),
            Event::GamepadButtonDown { button, .. } if controller => match button {
                Button::South | Button::Start => Some(Act::Pause),
                Button::East | Button::Back => Some(Act::Stop),
                _ => None,
            },
            _ => None,
        }
    }
}

/// Events the window still handles during a replay, as it does under the
/// map: closing, focus, controllers coming and going, full screen, mute
/// and screenshots. The controller's buttons are the replay's own.
pub fn passes(event: &Event) -> bool {
    !matches!(event, Event::GamepadButtonDown { .. }) && crate::desktop::passes_map(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(seen: &str, new: &str) -> Viewer {
        let covers = vec![Photo::new(32, 18, vec![200; 32 * 18 * 3]); ALL.len()];
        Viewer::new(&covers, Chapters::parse(seen), Chapters::parse(new), true)
    }

    #[test]
    fn open_chapters_play_and_closed_ones_only_take_the_selection() {
        let mut viewer = page("title, ultimatum", "");
        viewer.key(Keycode::Home);
        assert!(matches!(
            viewer.key(Keycode::Return),
            Reply::Command(Command::Play(Chapter::Title))
        ));
        viewer.key(Keycode::Down);
        assert_eq!(viewer.selected, 4);
        assert!(matches!(viewer.key(Keycode::Return), Reply::None));
        let (x, y) = viewer.card_rect(1).middle();
        assert!(matches!(
            viewer.pointer(x, y, true),
            Reply::Command(Command::Play(Chapter::Ultimatum))
        ));
        viewer.key(Keycode::Down);
        viewer.key(Keycode::Down);
        assert_eq!(viewer.selected, 9);
        viewer.key(Keycode::Down);
        viewer.key(Keycode::Right);
        viewer.key(Keycode::Right);
        assert_eq!(viewer.selected, 10);
        viewer.key(Keycode::Home);
        viewer.key(Keycode::Up);
        assert!(viewer.on_back);
        assert!(matches!(viewer.key(Keycode::Return), Reply::Back));
        viewer.key(Keycode::Down);
        assert!(matches!(viewer.key(Keycode::Escape), Reply::Back));
        let (x, y) = BACK.middle();
        assert!(matches!(viewer.pointer(x, y, true), Reply::Back));
    }

    #[test]
    fn every_card_is_heard_under_the_pointer_and_only_open_ones_by_enter() {
        let mut viewer = page("title", "");
        let press = viewer.focused().unwrap();
        assert_eq!(press.answers, Answers::Press);
        let (x, y) = viewer.card_rect(0).middle();
        assert_eq!(viewer.pointed(x, y), Some(press));
        viewer.key(Keycode::Right);
        let closed = viewer.focused().unwrap();
        assert_eq!(closed.answers, Answers::Click);
        assert_ne!(closed.item, press.item);
        let (x, y) = viewer.card_rect(0).middle();
        assert_eq!(viewer.pointed(x, y + CARD_HEIGHT / 2 + 3), None);
        viewer.key(Keycode::Tab);
        let (x, y) = BACK.middle();
        assert_eq!(viewer.pointed(x, y), viewer.focused());
    }

    #[test]
    fn a_wide_window_fills_with_more_columns_as_in_the_pop2_port() {
        let mut viewer = page("title", "");
        assert_eq!(wide_layout(WIDTH as i32), (0, 0));
        assert_eq!(viewer.columns(), 4);
        // 16:9 keeps four columns spread over the page.
        viewer.spread.set(wide_layout(711).0);
        assert_eq!(viewer.columns(), 4);
        assert_eq!(viewer.card_rect(3).right, 711 - LEFT - 1);
        // 21:9 has room for six: eleven cards in two rows, in the middle.
        viewer.spread.set(wide_layout(955).0);
        assert_eq!(viewer.columns(), 6);
        assert_eq!(viewer.card_rect(6).left, LEFT);
        assert!(viewer.card_rect(0).top > TOP);
        assert_eq!(viewer.back_rect().right, 955 - 37);
        viewer.key(Keycode::Down);
        assert_eq!(viewer.selected, 6);
        viewer.key(Keycode::Right);
        viewer.key(Keycode::Up);
        assert_eq!(viewer.selected, 1);
    }

    #[test]
    fn a_new_chapter_is_chosen_and_resolves_in_whole_frames_then_glows() {
        let mut viewer = page("title, ultimatum, level 2", "level 2");
        assert_eq!(viewer.selected, 2);
        let start = viewer.reveal.as_ref().unwrap().started;
        let at = |s: f32| start + Duration::from_secs_f32(s);
        assert!(viewer.animate(at(0.1)));
        assert_eq!(viewer.frames[2], -1);
        assert!(!viewer.animate(at(0.2)));
        assert!(!viewer.opens());
        viewer.animate(at(DELAY + 3.5 / RATE));
        assert_eq!(viewer.frames[2], 3);
        // It is heard once, as it starts to open.
        assert!(viewer.opens() && !viewer.opens());
        assert!(viewer.reveal.is_some());
        viewer.animate(at(DELAY + (STAGES as f32 + GLOW * RATE + 1.0) / RATE));
        assert!(viewer.reveal.is_none());
        // It plays as soon as it opens, its reveal under way or not.
        assert!(matches!(
            viewer.key(Keycode::Return),
            Reply::Command(Command::Play(Chapter::Hourglass))
        ));
    }

    #[test]
    fn it_opens_on_the_furthest_chapter_of_the_story() {
        assert_eq!(page("", "").selected, 0);
        assert_eq!(page("title, ultimatum, level 2", "").selected, 2);
        assert_eq!(page("title, ultimatum, time up", "").selected, 1);
        assert_eq!(page("title, ultimatum, victory", "").selected, 9);
        // A chapter that just opened is chosen before any other.
        assert_eq!(page("title, ultimatum, level 2", "ultimatum").selected, 1);
    }

    #[test]
    fn the_tools_viewer_has_every_chapter_open_and_r_opens_one_again() {
        let covers = vec![Photo::new(32, 18, vec![200; 32 * 18 * 3]); ALL.len()];
        let mut viewer = Viewer::for_tools(&covers);
        assert!(viewer.developer() && !viewer.moving());
        assert_eq!((viewer.selected, viewer.back), (0, "Back"));
        for chapter in ALL {
            viewer.selected = chapter as usize;
            assert!(matches!(
                viewer.key(Keycode::Return),
                Reply::Command(Command::Play(played)) if played == chapter
            ));
        }
        viewer.selected = 4;
        for _ in 0..2 {
            viewer.key(Keycode::R);
            assert!(viewer.moving() && viewer.selected == 4);
            let start = viewer.reveal.as_ref().unwrap().started;
            viewer.animate(start + Duration::from_secs_f32(DELAY + 1.5 / RATE));
            assert_eq!(viewer.frames[4], 1);
            assert!(viewer.opens());
            let whole = DELAY + (STAGES as f32 + GLOW * RATE + 1.0) / RATE;
            viewer.animate(start + Duration::from_secs_f32(whole));
            assert!(!viewer.moving());
        }
        // The player's own viewer has no such key.
        let mut viewer = page("title", "");
        viewer.key(Keycode::R);
        assert!(!viewer.developer() && !viewer.moving());
    }

    #[test]
    fn a_replay_pauses_on_escape_a_click_or_a_and_stops_on_space_f1_or_b() {
        use sdl3::keyboard::Mod;
        let key = |keycode| Event::KeyDown {
            timestamp: 0,
            window_id: 0,
            keycode: Some(keycode),
            scancode: None,
            keymod: Mod::NOMOD,
            repeat: false,
            which: 0,
            raw: 0,
        };
        let button = |button| Event::GamepadButtonDown {
            timestamp: 0,
            which: 0.into(),
            button,
        };
        let click = Event::MouseButtonDown {
            timestamp: 0,
            window_id: 0,
            which: 0,
            mouse_btn: MouseButton::Left,
            clicks: 1,
            x: 10.0,
            y: 10.0,
        };
        let mut film = Replay::new(Chapter::Tears, Speed::Macintosh, true, true);
        assert_eq!(film.act(&key(Keycode::Escape), false), Some(Act::Pause));
        for stop in [Keycode::Space, Keycode::Backspace, Keycode::F1] {
            assert_eq!(film.act(&key(stop), false), Some(Act::Stop));
        }
        assert_eq!(film.act(&key(Keycode::Return), false), None);
        // The click that started it is not a pause; a later one is.
        assert_eq!(film.act(&click, false), None);
        film.started -= SETTLE;
        assert_eq!(film.act(&click, false), Some(Act::Pause));
        assert_eq!(film.act(&button(Button::South), true), Some(Act::Pause));
        assert_eq!(film.act(&button(Button::East), true), Some(Act::Stop));
        assert_eq!(film.act(&button(Button::East), false), None);
        assert!(!passes(&button(Button::East)));
        assert!(passes(&key(Keycode::F8)) && !passes(&key(Keycode::Escape)));
    }

    #[test]
    fn a_long_title_takes_two_lines_as_even_as_its_words_allow() {
        let width = |text: &str| text.len() as i32 * 10;
        assert_eq!(lines("Tears", 120, width), None);
        assert_eq!(
            lines("Jaffar's Ultimatum", 120, width),
            Some(("Jaffar's", "Ultimatum"))
        );
        assert_eq!(
            lines("The Last Minutes", 120, width),
            Some(("The Last", "Minutes"))
        );
    }

    #[test]
    fn the_glow_brightens_holds_cools_to_gold_and_settles() {
        assert_eq!(glow(ui::ROW_EDGE, GLOW_IN), ui::TEXT);
        assert_eq!(glow(ui::ROW_EDGE, GLOW_IN + GLOW_HOLD), ui::TEXT);
        assert_eq!(
            glow(ui::ROW_EDGE, GLOW_IN + GLOW_HOLD + GLOW_COOL),
            ui::ACCENT
        );
        assert_eq!(glow(ui::ROW_EDGE, GLOW), ui::ROW_EDGE);
        let veil = blocks(&Photo::new(32, 18, vec![200; 32 * 18 * 3]), 16, 0.6);
        assert_eq!((veil.width, veil.height), (16, 9));
        let shone = shine(&Photo::new(32, 18, vec![0; 32 * 18 * 3]), 0.45);
        assert!(shone.rgb.iter().any(|&v| v > 0) && shone.rgb.contains(&0));
    }
}
