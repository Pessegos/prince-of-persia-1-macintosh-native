//! The keyboard and the controllers of the Controls page, as the PoP2 port
//! draws them: its own pixels, on a sheet cut from its drawings, and its way
//! of lighting whatever the player holds.
use crate::{
    bindings::{Pad, Style},
    ui::{Canvas, Rect, Rgb},
};
use sdl3::{gamepad::Button, keyboard::Scancode};
use std::rc::Rc;

/// The ink of lines over the light shell and of letters on light keys.
const INK: Rgb = [74, 33, 16];
/// The letters on dark keys, and those printed on the keyboard's case.
const DARK_INK: Rgb = [40, 20, 26];
const CASE_PRINT: Rgb = [119, 90, 107];
/// A callout's line over the panel.
pub const LINE: Rgb = [132, 130, 128];

/// What fades in does it in this many steps.
pub const SHARES: i32 = 64;

/// A colour darkened by `factor` and lifted by `lift`.
pub fn tone(colour: Rgb, factor: f64, lift: f64) -> Rgb {
    colour.map(|c| (f64::from(c) * factor + lift).round_ties_even() as u8)
}

/// A colour `share` of the way from one to another.
pub fn faded(from: Rgb, to: Rgb, share: i32) -> Rgb {
    std::array::from_fn(|i| {
        let (from, to) = (i32::from(from[i]), i32::from(to[i]));
        ((from * (SHARES - share) + to * share) / SHARES) as u8
    })
}

// ---------------------------------------------------------------------------
// The sheet
// ---------------------------------------------------------------------------

/// The PoP2 port's drawings. A pixel's opacity says how it lights: 255 never,
/// and 1 to 16 less as one of the shades in `lit`.
static SHEET_PNG: &[u8] = include_bytes!("../icons/controls.png");

struct Sheet {
    width: usize,
    pixels: Vec<[u8; 4]>,
}

fn sheet() -> Option<Rc<Sheet>> {
    thread_local! {
        static SHEET: Option<Rc<Sheet>> = load_sheet().map(Rc::new);
    }
    SHEET.with(Clone::clone)
}

fn load_sheet() -> Option<Sheet> {
    use sdl3::{iostream::IOStream, pixels::PixelFormat, surface::Surface};
    let mut stream = IOStream::from_bytes(SHEET_PNG).ok()?;
    let surface = Surface::load_png_io(&mut stream)
        .ok()?
        .convert_format(PixelFormat::RGBA32)
        .ok()?;
    let (width, height) = (surface.width() as usize, surface.height() as usize);
    let pitch = surface.pitch() as usize;
    let pixels = surface.with_lock(|bytes| {
        let rows = bytes.chunks(pitch).take(height);
        rows.flat_map(|row| row[..width * 4].as_chunks::<4>().0.iter().copied())
            .collect()
    });
    Some(Sheet { width, pixels })
}

/// The shade a pixel of the sheet takes while its control is lit.
fn lit(pixel: [u8; 4], colour: Rgb) -> Rgb {
    match 255 - pixel[3] {
        1 => tone(colour, 0.45, 0.0),
        2 => tone(colour, 0.62, 0.0),
        3 => tone(colour, 0.8, 0.0),
        4 | 12 | 15 | 16 => colour,
        5 | 13 => tone(colour, 1.0, 40.0),
        6 => tone(colour, 1.0, 85.0),
        // The guide button has shades of its own.
        7 => tone(colour, 0.5, 0.0),
        8 => tone(colour, 0.62, 0.0),
        9 => tone(colour, 0.72, 0.0),
        10 => tone(colour, 0.82, 0.0),
        11 => tone(colour, 0.91, 0.0),
        // Letters and symbols.
        14 => tone(colour, 0.25, 0.0),
        _ => [pixel[0], pixel[1], pixel[2]],
    }
}

/// A piece of the sheet, and where it goes on its controller.
#[derive(Clone, Copy)]
struct Cut {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    left: i32,
    top: i32,
}

const fn cut(x: i32, y: i32, width: i32, height: i32, left: i32, top: i32) -> Option<Cut> {
    Some(Cut {
        x,
        y,
        width,
        height,
        left,
        top,
    })
}

impl Cut {
    fn pixel(self, sheet: &Sheet, x: i32, y: i32) -> Option<[u8; 4]> {
        let at = (self.y + y) as usize * sheet.width + (self.x + x) as usize;
        sheet.pixels.get(at).copied().filter(|p| p[3] != 0)
    }

    /// Every pixel drawn of the piece, with its place in it.
    fn each(self, sheet: &Sheet, mut draw: impl FnMut(i32, i32, [u8; 4])) {
        for y in 0..self.height {
            for x in 0..self.width {
                if let Some(pixel) = self.pixel(sheet, x, y) {
                    draw(x, y, pixel);
                }
            }
        }
    }

    fn rest(self, canvas: &mut Canvas<'_>, sheet: &Sheet, (x, y): (i32, i32)) {
        self.each(sheet, |dx, dy, [r, g, b, _]| {
            canvas.point(x + dx, y + dy, [r, g, b]);
        });
    }

    fn lit(self, canvas: &mut Canvas<'_>, sheet: &Sheet, (x, y): (i32, i32), colour: Rgb) {
        self.each(sheet, |dx, dy, pixel| {
            canvas.point(x + dx, y + dy, lit(pixel, colour));
        });
    }
}

// ---------------------------------------------------------------------------
// The controllers
// ---------------------------------------------------------------------------

pub const PAD_WIDTH: i32 = 241;
pub const PAD_HEIGHT: i32 = 170;
/// How far a stick's cap leans at its edge.
pub const STICK_TRAVEL: i32 = 4;

/// What a controller is drawn of, in the order it is laid on the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    LeftWell,
    LeftCap,
    RightWell,
    RightCap,
    North,
    West,
    East,
    South,
    Cross,
    Touchpad,
    Up,
    Right,
    Down,
    Left,
    Guide,
    Back,
    Start,
    Misc,
    LeftTrigger,
    RightTrigger,
    LeftShoulder,
    RightShoulder,
}

use Part::*;

/// The parts over the shell, in their order.
const ON_SHELL: [Part; 18] = [
    LeftWell, LeftCap, RightWell, RightCap, North, West, East, South, Cross, Touchpad, Up, Right,
    Down, Left, Guide, Back, Start, Misc,
];
pub const ARMS: [Part; 4] = [Up, Right, Down, Left];

impl Part {
    /// The part that lights while a button is held.
    pub fn of(button: Button) -> Option<Self> {
        Some(match button {
            Button::South => South,
            Button::East => East,
            Button::West => West,
            Button::North => North,
            Button::Back => Back,
            Button::Start => Start,
            Button::Guide => Guide,
            Button::LeftStick => LeftCap,
            Button::RightStick => RightCap,
            Button::LeftShoulder => LeftShoulder,
            Button::RightShoulder => RightShoulder,
            Button::DPadUp => Up,
            Button::DPadRight => Right,
            Button::DPadDown => Down,
            Button::DPadLeft => Left,
            Button::Misc1 => Misc,
            Button::Touchpad => Touchpad,
            _ => return None,
        })
    }
}

const XBOX_SHELL: Option<Cut> = cut(242, 0, 241, 170, 0, 0);
const PLAYSTATION_SHELL: Option<Cut> = cut(0, 0, 241, 170, 0, 0);

/// Each part in `Part`'s order, for an Xbox, a PlayStation and a Nintendo
/// controller, which is drawn on the Xbox's body.
const CUTS: [[Option<Cut>; 22]; 3] = [
    [
        cut(388, 299, 35, 35, 43, 39),
        cut(424, 299, 29, 29, 46, 42),
        cut(388, 299, 35, 35, 134, 75),
        cut(424, 299, 29, 29, 137, 78),
        cut(328, 355, 17, 17, 172, 30),
        cut(310, 355, 17, 17, 154, 48),
        cut(292, 355, 17, 17, 190, 48),
        cut(274, 355, 17, 17, 172, 66),
        cut(350, 299, 37, 37, 71, 74),
        None,
        cut(170, 380, 13, 9, 83, 77),
        cut(0, 380, 9, 13, 96, 86),
        cut(156, 380, 13, 9, 83, 99),
        cut(497, 355, 9, 13, 74, 86),
        cut(56, 355, 21, 21, 110, 24),
        cut(483, 355, 13, 13, 98, 51),
        cut(92, 380, 13, 13, 130, 51),
        cut(130, 380, 15, 11, 113, 66),
        cut(10, 380, 40, 13, 47, 2),
        cut(51, 380, 40, 13, 153, 2),
        cut(454, 299, 55, 24, 35, 9),
        cut(0, 355, 55, 24, 151, 9),
    ],
    [
        cut(388, 299, 35, 35, 63, 72),
        cut(424, 299, 29, 29, 66, 75),
        cut(388, 299, 35, 35, 143, 72),
        cut(424, 299, 29, 29, 146, 75),
        cut(256, 355, 17, 17, 191, 30),
        cut(238, 355, 17, 17, 173, 48),
        cut(220, 355, 17, 17, 209, 48),
        cut(202, 355, 17, 17, 191, 66),
        None,
        cut(0, 299, 93, 55, 74, 12),
        cut(92, 355, 13, 18, 35, 35),
        cut(464, 355, 18, 13, 45, 50),
        cut(78, 355, 13, 18, 35, 60),
        cut(445, 355, 18, 13, 20, 50),
        cut(366, 355, 18, 14, 112, 81),
        cut(346, 355, 9, 15, 60, 21),
        cut(356, 355, 9, 15, 172, 21),
        cut(184, 380, 12, 4, 115, 100),
        cut(385, 355, 29, 14, 31, 2),
        cut(415, 355, 29, 14, 181, 2),
        cut(106, 355, 38, 18, 24, 11),
        cut(145, 355, 38, 18, 179, 11),
    ],
    [
        cut(388, 299, 35, 35, 43, 39),
        cut(424, 299, 29, 29, 46, 42),
        cut(388, 299, 35, 35, 134, 75),
        cut(424, 299, 29, 29, 137, 78),
        cut(310, 355, 17, 17, 172, 30),
        cut(328, 355, 17, 17, 154, 48),
        cut(274, 355, 17, 17, 190, 48),
        cut(292, 355, 17, 17, 172, 66),
        cut(350, 299, 37, 37, 71, 74),
        None,
        cut(170, 380, 13, 9, 83, 77),
        cut(0, 380, 9, 13, 96, 86),
        cut(156, 380, 13, 9, 83, 99),
        cut(497, 355, 9, 13, 74, 86),
        cut(184, 355, 17, 17, 112, 26),
        cut(106, 380, 11, 11, 99, 52),
        cut(118, 380, 11, 11, 131, 52),
        cut(146, 380, 9, 9, 116, 67),
        cut(10, 380, 40, 13, 47, 2),
        cut(51, 380, 40, 13, 153, 2),
        cut(454, 299, 55, 24, 35, 9),
        cut(0, 355, 55, 24, 151, 9),
    ],
];

fn shell(style: Style) -> Option<Cut> {
    if style == Style::PlayStation {
        PLAYSTATION_SHELL
    } else {
        XBOX_SHELL
    }
}

fn piece(style: Style, part: Part) -> Option<Cut> {
    CUTS[style as usize][part as usize]
}

/// An arm of the Xbox's cross is drawn by itself only while it is held.
fn only_lit(style: Style, part: Part) -> bool {
    style != Style::PlayStation && ARMS.contains(&part)
}

/// A controller as it is held.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct PadView {
    /// What is pressed, in the colour it lights in.
    pub lit: Vec<(Part, Rgb)>,
    /// How far the left and right caps lean.
    pub leans: [(i32, i32); 2],
    /// How many rows of the left and right triggers are lit, and their colour.
    pub triggers: [(i32, Rgb); 2],
}

/// For each pixel of a trigger, the step of a pull that lights it: each
/// column from the bumper up, all of them reaching their tops together.
/// Returns them with how many steps there are.
fn trigger_steps(sheet: &Sheet, trigger: Cut) -> (Vec<i32>, i32) {
    let rows = |x| (0..trigger.height).filter(move |&y| trigger.pixel(sheet, x, y).is_some());
    let spans: Vec<_> = (0..trigger.width)
        .map(|x| (rows(x).min().unwrap_or(0), rows(x).max().unwrap_or(-1)))
        .collect();
    let count = spans.iter().map(|(a, b)| b - a + 1).max().unwrap_or(0);
    let mut steps = Vec::new();
    for y in 0..trigger.height {
        for &(top, bottom) in &spans {
            let share = f64::from(bottom - y + 1) / f64::from((bottom - top + 1).max(1));
            steps.push((share * f64::from(count) - 1e-9).ceil() as i32);
        }
    }
    (steps, count)
}

/// How many steps the left and right triggers light in.
pub fn trigger_rows(style: Style) -> [i32; 2] {
    let Some(sheet) = sheet() else {
        return [1; 2];
    };
    [LeftTrigger, RightTrigger]
        .map(|part| piece(style, part).map_or(1, |cut| trigger_steps(&sheet, cut).1))
}

/// Draw a controller as `view` holds it, its top left at x, y.
pub fn draw_pad(canvas: &mut Canvas<'_>, style: Style, (x, y): (i32, i32), view: &PadView) {
    let Some(sheet) = sheet() else {
        return;
    };
    let sheet = &sheet;
    if let Some(shell) = shell(style) {
        shell.rest(canvas, sheet, (x, y));
    }
    for (part, (rows, colour)) in [LeftTrigger, RightTrigger].into_iter().zip(view.triggers) {
        if let (Some(cut), true) = (piece(style, part), rows > 0) {
            let (steps, _) = trigger_steps(sheet, cut);
            cut.each(sheet, |dx, dy, pixel| {
                if steps[(dy * cut.width + dx) as usize] <= rows {
                    let at = (x + cut.left + dx, y + cut.top + dy);
                    canvas.point(at.0, at.1, lit(pixel, colour));
                }
            });
        }
    }
    let colour = |part| view.lit.iter().find(|(p, _)| *p == part).map(|&(_, c)| c);
    for part in [LeftShoulder, RightShoulder] {
        if let (Some(cut), Some(colour)) = (piece(style, part), colour(part)) {
            cut.lit(canvas, sheet, (x + cut.left, y + cut.top), colour);
        }
    }
    for part in ON_SHELL {
        let Some(cut) = piece(style, part) else {
            continue;
        };
        let (dx, dy) = match part {
            LeftCap => view.leans[0],
            RightCap => view.leans[1],
            _ => (0, 0),
        };
        let at = (x + cut.left + dx, y + cut.top + dy);
        match colour(part) {
            Some(colour) => cut.lit(canvas, sheet, at, colour),
            None if only_lit(style, part) => (),
            None => cut.rest(canvas, sheet, at),
        }
    }
}

// ---------------------------------------------------------------------------
// Callouts: the lines from a controller to what its buttons do
// ---------------------------------------------------------------------------

/// What a row beside the controller names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// The left stick's movement.
    Move,
    /// The D-pad.
    Cross,
    Pad(Pad),
}

const fn spot(button: Button) -> Spot {
    Spot::Pad(Pad::Button(button))
}

/// The controls one line leads to: an icon and an action to a row from its
/// first row down, beside a bracket, and the line from the bracket.
pub struct Group {
    pub right: bool,
    /// The four face buttons, whose line meets the frame round them.
    pub face: bool,
    pub first: i32,
    pub line: i32,
    pub spots: &'static [Spot],
    path: &'static [(i32, i32)],
}

const fn group(
    right: bool,
    (first, line): (i32, i32),
    spots: &'static [Spot],
    path: &'static [(i32, i32)],
) -> Group {
    Group {
        right,
        face: spots.len() == 4,
        first,
        line,
        spots,
        path,
    }
}

const LEFT_SHOULDERS: &[Spot] = &[Spot::Pad(Pad::LeftTrigger), spot(Button::LeftShoulder)];
const RIGHT_SHOULDERS: &[Spot] = &[Spot::Pad(Pad::RightTrigger), spot(Button::RightShoulder)];
const FACE: &[Spot] = &[
    spot(Button::North),
    spot(Button::West),
    spot(Button::East),
    spot(Button::South),
];
const LEFT_STICK: &[Spot] = &[Spot::Move, spot(Button::LeftStick)];
const RIGHT_STICK: &[Spot] = &[spot(Button::RightStick)];
const CROSS: &[Spot] = &[Spot::Cross];
const BACK: &[Spot] = &[spot(Button::Back)];
const START: &[Spot] = &[spot(Button::Start)];
const MISC: &[Spot] = &[spot(Button::Misc1)];
const TOUCHPAD: &[Spot] = &[spot(Button::Touchpad)];

const XBOX_GROUPS: [Group; 9] = [
    group(false, (2, 2), LEFT_SHOULDERS, &[(52, 2), (52, 10)]),
    group(true, (2, 2), RIGHT_SHOULDERS, &[(188, 2), (188, 10)]),
    group(true, (38, 56), FACE, &[(212, 56)]),
    group(true, (110, 110), RIGHT_STICK, &[(163, 110), (163, 104)]),
    group(false, (-16, -16), BACK, &[(104, -16), (104, 51)]),
    group(true, (-16, -16), START, &[(136, -16), (136, 51)]),
    group(false, (56, 56), LEFT_STICK, &[(43, 56)]),
    group(false, (92, 92), CROSS, &[(71, 92)]),
    group(false, (146, 146), MISC, &[(120, 146), (120, 76)]),
];

const PLAYSTATION_GROUPS: [Group; 10] = [
    group(false, (2, 2), LEFT_SHOULDERS, &[(37, 2), (37, 10)]),
    group(true, (2, 2), RIGHT_SHOULDERS, &[(203, 2), (203, 10)]),
    group(true, (38, 56), FACE, &[(231, 56)]),
    group(true, (110, 110), RIGHT_STICK, &[(172, 110), (172, 101)]),
    group(false, (-16, -16), BACK, &[(64, -16), (64, 28)]),
    group(true, (-16, -16), START, &[(176, -16), (176, 28)]),
    group(false, (56, 56), CROSS, &[(30, 56)]),
    group(false, (92, 92), LEFT_STICK, &[(70, 92)]),
    group(false, (146, 146), MISC, &[(120, 146), (120, 102)]),
    group(true, (128, 128), TOUCHPAD, &[(140, 128), (140, 57)]),
];

pub fn groups(style: Style) -> &'static [Group] {
    if style == Style::PlayStation {
        &PLAYSTATION_GROUPS
    } else {
        &XBOX_GROUPS
    }
}

/// Where a bracket stands, from the controller's left edge.
pub fn bracket(right: bool) -> i32 {
    if right { PAD_WIDTH + 5 } else { -6 }
}

/// How far a bracket reaches past its first and last rows.
pub const TICK: i32 = 6;
/// Clear pixels between a line's end and its control.
const GAP: i32 = 2;

/// What the lines need to know of a controller at rest.
pub struct Plan {
    /// Where the controller is light enough for its lines to be in ink.
    light: Vec<bool>,
    /// Where a control is, not the shell, and where a bumper is.
    controls: Vec<bool>,
    bumpers: Vec<bool>,
    /// The diamond round the face buttons: its corners right, bottom, left,
    /// top and right again.
    frame: [(i32, i32); 5],
}

fn offset((x, y): (i32, i32)) -> Option<usize> {
    ((0..PAD_WIDTH).contains(&x) && (0..PAD_HEIGHT).contains(&y))
        .then(|| (y * PAD_WIDTH + x) as usize)
}

/// The pixels of a line through `points`, in order, one for each step.
fn along(points: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut line = Vec::new();
    for pair in points.windows(2) {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for step in 0..=steps {
            let at = (x0 + (x1 - x0) * step / steps, y0 + (y1 - y0) * step / steps);
            if line.last() != Some(&at) {
                line.push(at);
            }
        }
    }
    line
}

impl Plan {
    /// Worked out once for each make.
    pub fn of(style: Style) -> Option<Rc<Self>> {
        use std::cell::RefCell;
        thread_local! {
            static PLANS: RefCell<[Option<Rc<Plan>>; 3]> = const { RefCell::new([None, None, None]) };
        }
        PLANS.with_borrow_mut(|plans| {
            let kept = &mut plans[style as usize];
            if kept.is_none() {
                *kept = Self::new(style).map(Rc::new);
            }
            kept.clone()
        })
    }

    fn new(style: Style) -> Option<Self> {
        let sheet = sheet()?;
        let nothing = vec![false; (PAD_WIDTH * PAD_HEIGHT) as usize];
        let (x, y, reach) = match style {
            Style::PlayStation => (199, 56, 32),
            _ => (180, 56, 32),
        };
        let mut plan = Self {
            light: nothing.clone(),
            controls: nothing.clone(),
            bumpers: nothing,
            frame: [
                (x + reach, y),
                (x, y + reach),
                (x - reach, y),
                (x, y - reach),
                (x + reach, y),
            ],
        };
        let bright = |[r, g, b, _]: [u8; 4]| u32::from(r) + u32::from(g) + u32::from(b) > 330;
        shell(style)?.each(&sheet, |x, y, pixel| {
            if let Some(at) = offset((x, y)) {
                plan.light[at] = bright(pixel);
            }
        });
        // The shoulders are part of the shell's picture.
        for part in [LeftTrigger, RightTrigger, LeftShoulder, RightShoulder] {
            let cut = piece(style, part)?;
            cut.each(&sheet, |x, y, _| {
                if let Some(at) = offset((cut.left + x, cut.top + y)) {
                    plan.controls[at] = true;
                    plan.bumpers[at] |= matches!(part, LeftShoulder | RightShoulder);
                }
            });
        }
        for part in ON_SHELL {
            if let Some(cut) = piece(style, part).filter(|_| !only_lit(style, part)) {
                cut.each(&sheet, |x, y, pixel| {
                    if let Some(at) = offset((cut.left + x, cut.top + y)) {
                        plan.light[at] = bright(pixel);
                        plan.controls[at] = true;
                    }
                });
            }
        }
        Some(plan)
    }

    /// Where a level or upright line towards `end` stops: clear of the first
    /// control on its way, so that it points at it without running into it.
    fn stop_short(&self, from: (i32, i32), end: (i32, i32)) -> (i32, i32) {
        let (dx, dy) = ((end.0 - from.0).signum(), (end.1 - from.1).signum());
        let (mut x, mut y) = from;
        let length = (end.0 - from.0).abs() + (end.1 - from.1).abs();
        for _ in 0..=length + 8 {
            if offset((x, y)).is_some_and(|at| self.controls[at]) {
                return (x - dx * (GAP + 1), y - dy * (GAP + 1));
            }
            (x, y) = (x + dx, y + dy);
        }
        end
    }

    /// The line from a group's bracket to its control.
    pub fn line(&self, group: &Group) -> Vec<(i32, i32)> {
        let mut points = vec![(bracket(group.right), group.line)];
        points.extend(group.path);
        if !group.face {
            let last = points.len() - 1;
            let from = if last > 1 {
                points[last - 1]
            } else if group.right {
                (PAD_WIDTH - 1, points[last].1)
            } else {
                (0, points[last].1)
            };
            points[last] = self.stop_short(from, points[last]);
        }
        points
    }

    /// The line that leads to a row's button: its group's, or for a bumper
    /// under its trigger a level one of its own from the bracket.
    pub fn lead(&self, group: &Group, spot: Spot, row: i32) -> Vec<(i32, i32)> {
        let bumper = matches!(
            spot,
            Spot::Pad(Pad::Button(Button::LeftShoulder | Button::RightShoulder))
        );
        if bumper && row != group.line {
            let start = (bracket(group.right), row);
            let middle = (PAD_WIDTH / 2, row);
            let end = self.stop_short(start, middle);
            let inward = if group.right { -1 } else { 1 };
            let met = (end.0 + (GAP + 1) * inward, row);
            if end != middle && offset(met).is_some_and(|at| self.bumpers[at]) {
                return vec![start, end];
            }
        }
        self.line(group)
    }

    /// The way from a row's button to its place on the bracket: round the
    /// frame of the face buttons, along its line, along the bracket and then
    /// the bracket's tick round the row, nearest first.
    pub fn way(&self, group: &Group, spot: Spot, row: i32) -> Vec<(i32, i32)> {
        let lead = self.lead(group, spot, row);
        let mut way = Vec::new();
        if group.face {
            let corners: &[usize] = match spot {
                Spot::Pad(Pad::Button(Button::South)) => &[0, 1],
                Spot::Pad(Pad::Button(Button::North)) => &[4, 3],
                Spot::Pad(Pad::Button(Button::West)) => &[4, 3, 2],
                _ => &[],
            };
            let corners: Vec<_> = corners.iter().map(|&i| self.frame[i]).collect();
            way.extend(along(&corners).into_iter().rev());
        }
        way.extend(along(&lead).into_iter().rev());
        let (x, start) = lead[0];
        let step = if row >= start { 1 } else { -1 };
        let mut y = start;
        while y != row {
            y += step;
            way.push((x, y));
        }
        let reached = start.min(row)..=start.max(row);
        for away in 1..=TICK {
            for y in [row + away, row - away] {
                if !reached.contains(&y) {
                    way.push((x, y));
                }
            }
        }
        way
    }

    /// Whether a line is in ink here, over the light shell.
    pub fn over_light(&self, at: (i32, i32)) -> bool {
        offset(at).is_some_and(|at| self.light[at])
    }

    /// Draw a line through `points` beside a controller at x, y, dark where
    /// it crosses the light shell.
    pub fn draw(&self, canvas: &mut Canvas<'_>, (x, y): (i32, i32), points: &[(i32, i32)]) {
        for at in along(points) {
            let colour = if self.over_light(at) { INK } else { LINE };
            canvas.point(x + at.0, y + at.1, colour);
        }
    }

    /// Draw the diamond round the face buttons.
    pub fn draw_frame(&self, canvas: &mut Canvas<'_>, at: (i32, i32)) {
        self.draw(canvas, at, &self.frame);
    }
}

// ---------------------------------------------------------------------------
// Small pictures of single buttons
// ---------------------------------------------------------------------------

pub const ICON_WIDTH: i32 = 17;
pub const ICON_HEIGHT: i32 = 13;
/// Where the icons are on the sheet, a row for each make.
const ICONS: (i32, i32) = (94, 299);

/// A button's place in a row of icons.
fn icon(spot: Spot) -> Option<i32> {
    Some(match spot {
        Spot::Move => 11,
        Spot::Cross => 12,
        Spot::Pad(Pad::LeftTrigger) => 8,
        Spot::Pad(Pad::RightTrigger) => 9,
        Spot::Pad(Pad::Button(button)) => match button {
            Button::South => 0,
            Button::East => 1,
            Button::West => 2,
            Button::North => 3,
            Button::Back => 4,
            Button::Start => 5,
            Button::LeftShoulder => 6,
            Button::RightShoulder => 7,
            Button::LeftStick | Button::RightStick => 10,
            Button::Misc1 => 13,
            Button::Touchpad => 14,
            _ => return None,
        },
    })
}

/// Whether there is a picture of a button, as that make has it.
pub fn has_icon(style: Style, spot: Spot) -> bool {
    icon(spot).is_some_and(|column| column != 14 || style == Style::PlayStation)
}

/// How an icon lights: in a colour, a share of the way, and of the D-pad
/// only the arms held, of the stick's movement only the arrow on the side it
/// leans to.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Glow {
    pub colour: Rgb,
    pub share: i32,
    /// Up, right, down, left.
    pub arms: [bool; 4],
    pub side: i32,
}

/// Draw a button's small picture with its top left at x, y.
pub fn draw_icon(
    canvas: &mut Canvas<'_>,
    (x, y): (i32, i32),
    style: Style,
    spot: Spot,
    glow: Glow,
) {
    let (Some(sheet), Some(column)) = (sheet(), icon(spot)) else {
        return;
    };
    if !has_icon(style, spot) {
        return;
    }
    let cut = Cut {
        x: ICONS.0 + column * ICON_WIDTH,
        y: ICONS.1 + style as i32 * ICON_HEIGHT,
        width: ICON_WIDTH,
        height: ICON_HEIGHT,
        left: 0,
        top: 0,
    };
    cut.each(&sheet, |dx, dy, pixel| {
        let rest = [pixel[0], pixel[1], pixel[2]];
        let kind = 255 - pixel[3];
        let lights = match spot {
            Spot::Cross => {
                // Each arm, out of the square in the middle of a cross.
                let (ax, ay) = (dx - ICON_WIDTH / 2, dy - ICON_HEIGHT / 2);
                let square = if style == Style::PlayStation { 0 } else { 2 };
                let arm = match (ax.abs(), ay.abs()) {
                    (a, b) if a.max(b) <= square || a == b => None,
                    (a, b) if b > a => Some(if ay < 0 { 0 } else { 2 }),
                    _ => Some(if ax > 0 { 1 } else { 3 }),
                };
                arm.is_some_and(|arm: usize| glow.arms[arm])
            }
            Spot::Move if kind == 15 => glow.side < 0,
            Spot::Move if kind == 16 => glow.side > 0,
            _ => true,
        };
        let shown = if glow.share <= 0 || !lights {
            rest
        } else if glow.share >= SHARES {
            lit(pixel, glow.colour)
        } else {
            faded(rest, lit(pixel, glow.colour), glow.share)
        };
        canvas.point(x + dx, y + dy, shown);
    });
}

// ---------------------------------------------------------------------------
// The keyboard
// ---------------------------------------------------------------------------

const CASE: Option<Cut> = cut(0, 171, 422, 127, 0, 0);
/// The case's border above and to the left of the keys.
const MARGIN: i32 = 9;
/// A key's width with the gap beside it, its height, the next row's, and the
/// gap under the function keys.
const UNIT: f64 = 18.0;
const KEY_HEIGHT: i32 = 16;
const PITCH: i32 = 17;
const FUNCTION_GAP: i32 = 5;
/// Where the two blocks on the right start, in keys.
const NAVIGATION: f64 = 15.25;
const KEYPAD: f64 = 18.5;
/// How far a held key goes down.
const TRAVEL: i32 = 1;

pub struct Key {
    pub code: Scancode,
    label: &'static str,
    /// From the keyboard's top left corner.
    pub rect: Rect,
}

/// A key or a gap, what is printed on it and its width in keys.
type Cap = (Option<Scancode>, &'static str, f64);

const fn cap(code: Scancode, label: &'static str) -> Cap {
    (Some(code), label, 1.0)
}

const fn wide(code: Scancode, label: &'static str, width: f64) -> Cap {
    (Some(code), label, width)
}

const fn gap(width: f64) -> Cap {
    (None, "", width)
}

const ROWS: [&[Cap]; 6] = [
    &[
        cap(Scancode::Escape, "ESC"),
        gap(1.0),
        cap(Scancode::F1, "F1"),
        cap(Scancode::F2, "F2"),
        cap(Scancode::F3, "F3"),
        cap(Scancode::F4, "F4"),
        gap(0.5),
        cap(Scancode::F5, "F5"),
        cap(Scancode::F6, "F6"),
        cap(Scancode::F7, "F7"),
        cap(Scancode::F8, "F8"),
        gap(0.5),
        cap(Scancode::F9, "F9"),
        cap(Scancode::F10, "F10"),
        cap(Scancode::F11, "F11"),
        cap(Scancode::F12, "F12"),
    ],
    &[
        cap(Scancode::Grave, "`"),
        cap(Scancode::_1, "1"),
        cap(Scancode::_2, "2"),
        cap(Scancode::_3, "3"),
        cap(Scancode::_4, "4"),
        cap(Scancode::_5, "5"),
        cap(Scancode::_6, "6"),
        cap(Scancode::_7, "7"),
        cap(Scancode::_8, "8"),
        cap(Scancode::_9, "9"),
        cap(Scancode::_0, "0"),
        cap(Scancode::Minus, "-"),
        cap(Scancode::Equals, "="),
        wide(Scancode::Backspace, "BACK", 2.0),
    ],
    &[
        wide(Scancode::Tab, "TAB", 1.5),
        cap(Scancode::Q, "Q"),
        cap(Scancode::W, "W"),
        cap(Scancode::E, "E"),
        cap(Scancode::R, "R"),
        cap(Scancode::T, "T"),
        cap(Scancode::Y, "Y"),
        cap(Scancode::U, "U"),
        cap(Scancode::I, "I"),
        cap(Scancode::O, "O"),
        cap(Scancode::P, "P"),
        cap(Scancode::LeftBracket, "["),
        cap(Scancode::RightBracket, "]"),
        wide(Scancode::Backslash, "\\", 1.5),
    ],
    &[
        wide(Scancode::CapsLock, "CAPS", 1.75),
        cap(Scancode::A, "A"),
        cap(Scancode::S, "S"),
        cap(Scancode::D, "D"),
        cap(Scancode::F, "F"),
        cap(Scancode::G, "G"),
        cap(Scancode::H, "H"),
        cap(Scancode::J, "J"),
        cap(Scancode::K, "K"),
        cap(Scancode::L, "L"),
        cap(Scancode::Semicolon, ";"),
        cap(Scancode::Apostrophe, "'"),
        wide(Scancode::Return, "ENTER", 2.25),
    ],
    &[
        wide(Scancode::LShift, "SHIFT", 2.25),
        cap(Scancode::Z, "Z"),
        cap(Scancode::X, "X"),
        cap(Scancode::C, "C"),
        cap(Scancode::V, "V"),
        cap(Scancode::B, "B"),
        cap(Scancode::N, "N"),
        cap(Scancode::M, "M"),
        cap(Scancode::Comma, ","),
        cap(Scancode::Period, "."),
        cap(Scancode::Slash, "/"),
        wide(Scancode::RShift, "SHIFT", 2.75),
    ],
    &[
        wide(Scancode::LCtrl, "CTRL", 1.25),
        wide(Scancode::LGui, "WIN", 1.25),
        wide(Scancode::LAlt, "ALT", 1.25),
        wide(Scancode::Space, "", 6.25),
        wide(Scancode::RAlt, "ALT", 1.25),
        wide(Scancode::RGui, "WIN", 1.25),
        wide(Scancode::Application, "MENU", 1.25),
        wide(Scancode::RCtrl, "CTRL", 1.25),
    ],
];

/// The keys between, by column and row. '|' starts a second line.
const NAVIGATION_KEYS: [(Scancode, &str, i32, i32); 13] = [
    (Scancode::PrintScreen, "PRT|SCR", 0, 0),
    (Scancode::ScrollLock, "SCR|LCK", 1, 0),
    (Scancode::Pause, "PAU|BRK", 2, 0),
    (Scancode::Insert, "INS", 0, 1),
    (Scancode::Home, "HOME", 1, 1),
    (Scancode::PageUp, "PG|UP", 2, 1),
    (Scancode::Delete, "DEL", 0, 2),
    (Scancode::End, "END", 1, 2),
    (Scancode::PageDown, "PG|DN", 2, 2),
    (Scancode::Up, "^", 1, 4),
    (Scancode::Left, "<", 0, 5),
    (Scancode::Down, "v", 1, 5),
    (Scancode::Right, ">", 2, 5),
];

/// The numeric keypad, with each key's width and height in keys.
const KEYPAD_KEYS: [(Scancode, &str, i32, i32, i32, i32); 17] = [
    (Scancode::NumLockClear, "NUM", 0, 1, 1, 1),
    (Scancode::KpDivide, "/", 1, 1, 1, 1),
    (Scancode::KpMultiply, "*", 2, 1, 1, 1),
    (Scancode::KpMinus, "-", 3, 1, 1, 1),
    (Scancode::Kp7, "7", 0, 2, 1, 1),
    (Scancode::Kp8, "8", 1, 2, 1, 1),
    (Scancode::Kp9, "9", 2, 2, 1, 1),
    (Scancode::KpPlus, "+", 3, 2, 1, 2),
    (Scancode::Kp4, "4", 0, 3, 1, 1),
    (Scancode::Kp5, "5", 1, 3, 1, 1),
    (Scancode::Kp6, "6", 2, 3, 1, 1),
    (Scancode::Kp1, "1", 0, 4, 1, 1),
    (Scancode::Kp2, "2", 1, 4, 1, 1),
    (Scancode::Kp3, "3", 2, 4, 1, 1),
    (Scancode::KpEnter, "ENT", 3, 4, 1, 2),
    (Scancode::Kp0, "0", 0, 5, 2, 1),
    (Scancode::KpPeriod, ".", 2, 5, 1, 1),
];

fn key_rect(x: f64, row: i32, width: f64, height: i32) -> Rect {
    let across = |keys: f64| MARGIN + (keys * UNIT).round_ties_even() as i32;
    let top = MARGIN + row * PITCH + if row > 0 { FUNCTION_GAP } else { 0 };
    Rect::new(
        across(x),
        top,
        across(x + width) - 2,
        top + (height - 1) * PITCH + KEY_HEIGHT - 1,
    )
}

/// Every key drawn.
pub fn keyboard() -> Vec<Key> {
    let mut keys = Vec::new();
    let mut add = |code, label, rect| keys.push(Key { code, label, rect });
    for (row, caps) in ROWS.iter().enumerate() {
        let mut x = 0.0;
        for &(code, label, width) in *caps {
            if let Some(code) = code {
                add(code, label, key_rect(x, row as i32, width, 1));
            }
            x += width;
        }
    }
    for (code, label, column, row) in NAVIGATION_KEYS {
        let x = NAVIGATION + f64::from(column);
        add(code, label, key_rect(x, row, 1.0, 1));
    }
    for (code, label, column, row, width, height) in KEYPAD_KEYS {
        let x = KEYPAD + f64::from(column);
        add(code, label, key_rect(x, row, f64::from(width), height));
    }
    keys
}

/// Light keys, as on the office keyboards of the 1990s; the rest are darker.
fn light_key(code: Scancode) -> bool {
    use Scancode::*;
    let within = |a: Scancode, b: Scancode| (a.to_i32()..=b.to_i32()).contains(&code.to_i32());
    within(A, _0)
        || within(F1, F12)
        || within(Kp1, KpPeriod)
        || within(Minus, Backslash)
        || within(Semicolon, Slash)
        || code == Space
}

/// A keycap's shades: the shadow under it, its front, right and left sides,
/// its top and the top's lit edge.
fn key_shades(colour: Option<Rgb>, light: bool) -> [Rgb; 6] {
    match colour {
        Some(colour) => [
            tone(colour, 0.55, 0.0),
            tone(colour, 0.78, 0.0),
            tone(colour, 0.7, 0.0),
            tone(colour, 0.92, 0.0),
            colour,
            tone(colour, 1.05, 30.0),
        ],
        None if light => [
            [170, 148, 120],
            [214, 193, 144],
            [205, 183, 139],
            [232, 214, 178],
            [252, 244, 214],
            [255, 255, 236],
        ],
        None => [
            [100, 76, 88],
            [138, 116, 124],
            [128, 106, 116],
            [166, 146, 150],
            [182, 162, 164],
            [206, 188, 188],
        ],
    }
}

/// The shadow in a key's well, seen above a held key.
const WELL: Rgb = [74, 46, 50];

/// One key: its top, a narrow side each way and its front below. `sunk`
/// pixels down, its front is that much shorter and the well shows above it.
fn keycap(canvas: &mut Canvas<'_>, rect: Rect, colour: Option<Rgb>, light: bool, sunk: i32) {
    let [shadow, front, right_side, left_side, top, edge] = key_shades(colour, light);
    let first = rect.top + sunk;
    let face = rect.bottom - 4 + sunk;
    for y in rect.top..=rect.bottom {
        for x in rect.left..=rect.right {
            let side = x == rect.left || x == rect.right;
            // The corners show what is under the key.
            if side && (y == rect.top || y == rect.bottom) {
                continue;
            }
            let shade = if y < first || (sunk > 0 && side && y == first) {
                WELL
            } else if y == rect.bottom {
                shadow
            } else if y > face {
                front
            } else if x == rect.left {
                left_side
            } else if x == rect.right {
                right_side
            } else if y == first {
                edge
            } else {
                top
            };
            canvas.point(x, y, shade);
        }
    }
}

/// A little key with its top left at x, y, beside an action's name.
pub fn swatch(canvas: &mut Canvas<'_>, (x, y): (i32, i32), colour: Rgb) {
    keycap(
        canvas,
        Rect::new(x, y, x + 12, y + 11),
        Some(colour),
        true,
        0,
    );
}

/// The tiny letters printed on the keys.
fn letter(c: char) -> &'static [&'static str] {
    match c {
        'A' => &[".#.", "#.#", "###", "#.#", "#.#"],
        'B' => &["##.", "#.#", "##.", "#.#", "##."],
        'C' => &[".##", "#..", "#..", "#..", ".##"],
        'D' => &["##.", "#.#", "#.#", "#.#", "##."],
        'E' => &["###", "#..", "##.", "#..", "###"],
        'F' => &["###", "#..", "##.", "#..", "#.."],
        'G' => &[".##", "#..", "#.#", "#.#", ".##"],
        'H' => &["#.#", "#.#", "###", "#.#", "#.#"],
        'I' => &["###", ".#.", ".#.", ".#.", "###"],
        'J' => &["..#", "..#", "..#", "#.#", ".#."],
        'K' => &["#.#", "#.#", "##.", "#.#", "#.#"],
        'L' => &["#..", "#..", "#..", "#..", "###"],
        'M' => &["#.#", "###", "###", "#.#", "#.#"],
        'N' => &["#..#", "##.#", "#.##", "#..#", "#..#"],
        'O' => &[".#.", "#.#", "#.#", "#.#", ".#."],
        'P' => &["##.", "#.#", "##.", "#..", "#.."],
        'Q' => &[".#.", "#.#", "#.#", "##.", ".##"],
        'R' => &["##.", "#.#", "##.", "#.#", "#.#"],
        'S' => &[".##", "#..", ".#.", "..#", "##."],
        'T' => &["###", ".#.", ".#.", ".#.", ".#."],
        'U' => &["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => &["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => &["#.#", "#.#", "#.#", "###", "#.#"],
        'X' => &["#.#", "#.#", ".#.", "#.#", "#.#"],
        'Y' => &["#.#", "#.#", ".#.", ".#.", ".#."],
        'Z' => &["###", "..#", ".#.", "#..", "###"],
        '0' => &["###", "#.#", "#.#", "#.#", "###"],
        '1' => &[".#.", "##.", ".#.", ".#.", "###"],
        '2' => &["##.", "..#", ".#.", "#..", "###"],
        '3' => &["##.", "..#", ".#.", "..#", "##."],
        '4' => &["#.#", "#.#", "###", "..#", "..#"],
        '5' => &["###", "#..", "##.", "..#", "##."],
        '6' => &[".##", "#..", "###", "#.#", "###"],
        '7' => &["###", "..#", ".#.", ".#.", ".#."],
        '8' => &["###", "#.#", "###", "#.#", "###"],
        '9' => &["###", "#.#", "###", "..#", "##."],
        '-' => &["...", "...", "###", "...", "..."],
        '=' => &["...", "###", "...", "###", "..."],
        '[' => &["##", "#.", "#.", "#.", "##"],
        ']' => &["##", ".#", ".#", ".#", "##"],
        '\\' => &["#..", "#..", ".#.", "..#", "..#"],
        ';' => &["..", ".#", "..", ".#", "#."],
        '\'' => &["#", "#", ".", ".", "."],
        ',' => &["..", "..", "..", ".#", "#."],
        '.' => &[".", ".", ".", ".", "#"],
        '/' => &["..#", "..#", ".#.", "#..", "#.."],
        '`' => &["#.", ".#", "..", "..", ".."],
        '+' => &["...", ".#.", "###", ".#.", "..."],
        '*' => &["...", "#.#", ".#.", "#.#", "..."],
        _ => &[],
    }
}

fn print_width(text: &str) -> i32 {
    let letters = text.chars().map(letter).filter(|rows| !rows.is_empty());
    letters.map(|rows| rows[0].len() as i32 + 1).sum::<i32>() - 1
}

fn print(canvas: &mut Canvas<'_>, (mut x, y): (i32, i32), text: &str, colour: Rgb) {
    for rows in text.chars().map(letter).filter(|rows| !rows.is_empty()) {
        for (dy, row) in rows.iter().enumerate() {
            for (dx, _) in row.bytes().enumerate().filter(|(_, cell)| *cell == b'#') {
                canvas.point(x + dx as i32, y + dy as i32, colour);
            }
        }
        x += rows[0].len() as i32 + 1;
    }
}

/// The Windows 98 flag without its colours, in ninths of the ink.
const FLAG: [&str; 7] = [
    "2.............",
    "..4..7.999....",
    "....6..999.999",
    "2..........999",
    "..4..7.999....",
    "....6..999.999",
    "...........999",
];

fn flag(canvas: &mut Canvas<'_>, (x, y): (i32, i32), ink: Rgb, paper: Rgb) {
    for (dy, row) in FLAG.iter().enumerate() {
        for (dx, cell) in row.bytes().enumerate() {
            if cell.is_ascii_digit() {
                let share = f64::from(cell - b'0') / 9.0;
                let colour = std::array::from_fn(|i| {
                    let (p, k) = (f64::from(paper[i]), f64::from(ink[i]));
                    (p + (k - p) * share).round_ties_even() as u8
                });
                canvas.point(x - 6 + dx as i32, y - 3 + dy as i32, colour);
            }
        }
    }
}

/// An arrow key's triangle, each row or column out from its tip two pixels
/// wider.
fn arrow(canvas: &mut Canvas<'_>, (x, y): (i32, i32), label: &str, colour: Rgb) {
    for step in 0..=3 {
        for across in -step..=step {
            let along = step - 2;
            let (dx, dy) = match label {
                "^" => (across, along),
                "v" => (across, -along),
                "<" => (along, across),
                _ => (-along, across),
            };
            canvas.point(x + dx, y + dy, colour);
        }
    }
}

/// Draw a key with what is printed on it, the keyboard's corner at x, y.
pub fn draw_key(
    canvas: &mut Canvas<'_>,
    (x, y): (i32, i32),
    key: &Key,
    colour: Option<Rgb>,
    held: bool,
) {
    let light = light_key(key.code);
    let sunk = if held { TRAVEL } else { 0 };
    let (left, right) = (x + key.rect.left, x + key.rect.right);
    let (top, bottom) = (y + key.rect.top, y + key.rect.bottom);
    let rect = Rect::new(left, top, right, bottom);
    keycap(canvas, rect, colour, light, sunk);
    let ink = match colour {
        Some(colour) => tone(colour, 0.22, 0.0),
        None if light => INK,
        None => DARK_INK,
    };
    // What is printed on it goes down with the key.
    let middle = ((left + right) / 2, (top + bottom - 4 + 2 * sunk) / 2);
    match key.label {
        "^" | "v" | "<" | ">" => arrow(canvas, middle, key.label, ink),
        "WIN" => flag(canvas, middle, ink, key_shades(colour, light)[4]),
        label => {
            // At the top left, as on those keyboards.
            let lines: Vec<_> = label.split('|').collect();
            let mut y = top + sunk + if lines.len() > 1 { 1 } else { 2 };
            for text in lines {
                let fits = print_width(text) + 3 < right - left;
                print(canvas, (left + if fits { 3 } else { 1 }, y), text, ink);
                y += 6;
            }
        }
    }
}

/// Draw the keyboard's case with its lock lights, Num, Caps and Scroll,
/// its top left corner at x, y. The keys go over it.
pub fn draw_case(canvas: &mut Canvas<'_>, (x, y): (i32, i32), locks: [bool; 3]) {
    if let (Some(sheet), Some(case)) = (sheet(), CASE) {
        case.rest(canvas, &sheet, (x, y));
    }
    let lights = key_rect(KEYPAD, 0, 4.0, 1);
    let step = f64::from(lights.right - lights.left) / 3.0;
    for (i, (name, on)) in ["NUM", "CAPS", "SCRL"].into_iter().zip(locks).enumerate() {
        let middle = f64::from(lights.left) + step * (i as f64 + 0.5);
        let (cx, top) = (x + middle.round_ties_even() as i32, y + lights.top);
        let start = cx - print_width(name) / 2;
        print(canvas, (start, top + 2), name, CASE_PRINT);
        canvas.fill(Rect::new(cx - 3, top + 9, cx + 3, top + 13), INK);
        let light = if on { [96, 200, 96] } else { [30, 64, 30] };
        canvas.fill(Rect::new(cx - 2, top + 10, cx + 2, top + 12), light);
        if on {
            canvas.point(cx - 1, top + 10, [210, 255, 200]);
        }
    }
}
