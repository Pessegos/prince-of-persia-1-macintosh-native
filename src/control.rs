//! Movement decisions at the current animation frame, before the next
//! sequence step. The keyboard has both held keys and buffered presses.

use crate::{
    actor::Bounds,
    level::{Level, Position, Tile},
};

/// A jump on one button, from the PoP2 port. The Mac only has the sideways
/// two, as 7 and 9 on the keypad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    /// The way the Prince faces, or the way an arrow points. Where Up does
    /// something of its own, such as climbing, it is Up.
    Forward,
    Left,
    Right,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Input {
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub shift: bool,
    /// Ctrl, which is also Shift to the Mac game. Only the free sword
    /// extra reads it on its own.
    pub draw: bool,
    pub jump: Option<Jump>,
}

impl Input {
    /// The Mac's own keys with those the one-button jump holds down. Its
    /// side wins over an arrow that points the other way.
    fn chord(mut self) -> Self {
        if let Some(jump) = self.jump {
            self.up = true;
            if jump != Jump::Forward {
                self.left = jump == Jump::Left;
                self.right = jump == Jump::Right;
            }
        }
        self
    }
}

/// Port choices taken from the PoP2 port. The Mac game has none of them,
/// and the demonstration always plays without them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    /// Holding Up while running keeps taking running jumps.
    pub held_jumps: bool,
    /// Down pressed while the sword goes away only puts it away, instead
    /// of crouching once it is in its sheath.
    pub quiet_sheathe: bool,
    /// Ctrl draws the sword with nobody in sight. A sword drawn that way
    /// stays out until Down puts it away.
    pub free_sword: bool,
    /// Up from the second pose of a run start waits for the running jump,
    /// as Up after the first pose does in the PoP2 port. The Mac and DOS
    /// still take a standing jump until the fourth pose.
    pub early_run_jump: bool,
    /// A press made before the Prince can use it waits for him even if the
    /// keys are let go, as in the PoP2 port: Shift with an arrow is still a
    /// careful step at the next standing pose, and a tapped Up still takes
    /// the running jump at the take-off or climbs once the grip allows it.
    /// The Mac needs the keys held at that moment, so a careful step queued
    /// during a brake or another step became a run when Shift was let go.
    /// A tapped one-button jump waits in the same way, even through a turn.
    pub queued_presses: bool,
    /// A key that moves the Prince from rest, with or without the sword out,
    /// moves him at the next tick of the 60 Hz clock, as moves from rest
    /// start at the key press in the PoP2 port. The Mac waits for the next
    /// picture, up to seven ticks later. The game's clock counts pictures,
    /// so its time is unchanged.
    pub prompt_start: bool,
    /// The next move follows a finished one at once, as in the PoP2 port.
    /// The Mac shows the Prince standing for a picture in between, and takes
    /// the first stride of a run before it repeats a standing jump.
    pub chained_moves: bool,
}

impl Extras {
    pub const ALL: Self = Self {
        held_jumps: true,
        quiet_sheathe: true,
        free_sword: true,
        early_run_jump: true,
        queued_presses: true,
        prompt_start: true,
        chained_moves: true,
    };

    /// A new player's choices: all but the early running jump.
    pub const DEFAULT: Self = Self {
        early_run_jump: false,
        ..Self::ALL
    };
}

pub struct State<'a> {
    pub frame: u8,
    pub action: u8,
    pub left: bool,
    pub x: i16,
    pub y: i16,
    pub foot_x: i16,
    pub bounds: Bounds,
    pub row: i8,
    pub room: u8,
    pub sword: bool,
    /// The Prince has found his sword.
    pub armed: bool,
    pub exit_open: bool,
    pub level: &'a Level,
    pub extras: Extras,
}

pub fn column(foot_x: i16) -> i16 {
    (foot_x - 65).div_euclid(14)
}

pub fn edge_distance(foot_x: i16, left: bool) -> i16 {
    let offset = (foot_x - 65).rem_euclid(14);
    if left { offset } else { 13 - offset }
}

pub fn floor(kind: u8) -> bool {
    !matches!(kind, 0 | 9 | 12 | 20 | 26..=29)
}

pub fn grabbable(gap: Tile, ledge: Tile, left: bool) -> bool {
    !floor(gap.kind)
        && gap.kind != 20
        && (gap.kind != 12 || left)
        && floor(ledge.kind)
        && (ledge.kind != 11 || ledge.modifier == 0)
        && (ledge.kind != 7 || !left)
}

/// The Mac crosses horizontal links first, including on diagonal lookups.
pub fn position(level: &Level, mut room: u8, mut column: i16, mut row: i8) -> Option<Position> {
    while column < 0 {
        room = level.room(room)?.left;
        column += 10;
    }
    while column >= 10 {
        room = level.room(room)?.right;
        column -= 10;
    }
    while row < 0 {
        room = level.room(room)?.up;
        row += 3;
    }
    while row >= 3 {
        room = level.room(room)?.down;
        row -= 3;
    }
    level.room(room)?;
    Some(Position {
        room,
        tile: row as u8 * 10 + column as u8,
    })
}

impl State<'_> {
    fn sign(&self) -> i16 {
        if self.left { -1 } else { 1 }
    }

    fn tile(&self, col: i16, row: i8) -> Tile {
        position(self.level, self.room, col, row)
            .and_then(|pos| self.level.tile(pos))
            .unwrap_or(Tile {
                kind: 20,
                flags: 0,
                modifier: 0,
            })
    }

    fn relative(&self, ahead: i16, above: i8) -> Tile {
        self.tile(column(self.foot_x) + ahead * self.sign(), self.row - above)
    }

    fn distance(&self) -> i16 {
        edge_distance(self.foot_x, self.left)
    }

    fn barrier(&self, col: i16, tile: Tile) -> Option<i16> {
        // Distances are measured from the front of the current pose.
        let (near, far) = match tile.kind {
            4 if i16::from(tile.modifier / 4) + 7 >= self.bounds.height => return None,
            4 | 7 | 12 => (10, 0),
            13 => (0, 10),
            18 => (-1, 13),
            20 => (0, 0),
            _ => return None,
        };
        let start = 65 + 14 * col;
        // CODE 4, $19f8 uses the sprite's collision edges. At the left
        // room boundary a half-pixel pose can round past the actor's x.
        let gap = if self.left {
            self.bounds.hit_left() - (start + 13 - far)
        } else {
            start + near - self.bounds.hit_right()
        };
        (gap >= 0).then_some(gap)
    }

    fn step_limit(&self) -> (i16, Limit) {
        let col = column(self.foot_x);
        let next = self.relative(1, 0);
        let current = self.relative(0, 0);
        let barrier = if let Some(distance) = self.barrier(col, current) {
            Some((distance, current.kind))
        } else if next.kind == 12 && !self.left {
            return (self.distance(), Limit::Edge);
        } else {
            self.barrier(col + self.sign(), next)
                .map(|d| (d, next.kind))
        };
        if let Some((distance, kind)) = barrier {
            if distance < 14 {
                return (distance, Limit::Wall(kind));
            }
        } else if !floor(next.kind)
            || next.kind == 11
            || (matches!(next.kind, 6 | 10 | 22) && self.distance() != 0)
        {
            return (self.distance(), Limit::Edge);
        }
        (11, Limit::Clear)
    }
}

/// The column of an open exit the Prince stands at, whose stairs Up takes.
fn exit_door(s: &State<'_>) -> Option<i16> {
    if !s.exit_open || s.room == s.level.start.room {
        return None;
    }
    [0, -1, 1]
        .into_iter()
        .find(|&ahead| s.relative(ahead, 0).kind == 16)
        .map(|ahead| column(s.foot_x) + ahead * s.sign())
}

/// Whether Up takes the Prince to a ledge, in front of him or right overhead.
fn climbable(s: &State<'_>) -> bool {
    let above = s.relative(0, 1);
    grabbable(above, s.relative(1, 1), s.left)
        || s.distance() >= 6 && grabbable(s.relative(-1, 1), above, s.left)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Limit {
    Clear,
    Wall(u8),
    Edge,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Key {
    #[default]
    Free,
    Pending,
    Used,
}

impl Key {
    fn update(&mut self, held: bool) {
        // A release alone cannot cancel a press the animation hasn't used.
        if *self == Self::Pending {
            return;
        }
        if !held {
            *self = Self::Free;
        } else if *self == Self::Free {
            *self = Self::Pending;
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Keys {
    forward: Key,
    back: Key,
    up: Key,
    down: Key,
    shift: Key,
}

impl Keys {
    fn sideways(&self) -> bool {
        self.forward == Key::Pending || self.back == Key::Pending
    }
}

#[derive(Clone, Debug, Default)]
pub struct Controls {
    keys: Keys,
    /// Ctrl's own latch for the free sword, apart from the directions
    /// that movement changes clear.
    draw: Key,
    /// The player drew the sword, so it stays out with nobody in sight.
    drawn: bool,
    /// The sword is going away and Down presses only put it away.
    sheathing: bool,
    /// Shift was down while a left or right press waited, so that press is
    /// a careful step even if Shift is let go first.
    careful: bool,
    /// A one-button jump waiting for a pose that can take it. An arrow that
    /// steers the forward jump has already made it Left or Right.
    leap: Option<Jump>,
    /// The one-button jump held at the last step, so each press counts once.
    jump: Option<Jump>,
    /// That press came with this step.
    leapt: bool,
    stepped: bool,
    /// He is climbing up, or has just climbed and not stood yet.
    climbing: bool,
    sheathed_in: Option<u8>,
    catch_delay: u8,
    pub(crate) hang_bump: bool,
    /// Set when the Prince has a sword and an opponent is in sight.
    pub opponent: Option<Opponent>,
    /// Adjustment in world coordinates before the next animation frame.
    pub offset_x: i16,
    pub face_left: bool,
    pub pickup: Option<Position>,
    /// Also true when a strike is queued during the draw or recovery.
    pub(crate) attack_requested: bool,
    /// Against an incoming frame 153, advance the parry once immediately.
    pub quick_parry: bool,
    /// CODE 4, $03fa. Set when an opponent comes within reach of the
    /// standing Prince. Only a deliberate sheathe or living out of reach
    /// with the sword drawn clears it, so losing the sword in a fall keeps
    /// the duel's death music (CODE 3, $5616).
    pub(crate) engaged: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Opponent {
    /// Signed distance along the Prince's facing direction, including the
    /// extra 13 units when approaching an opponent facing the other way.
    pub distance: i16,
    pub frame: u8,
}

impl Controls {
    /// Demo input replaces key state every step. The recovery timer
    /// belongs to the current ledge grab and must keep counting down.
    pub(crate) fn reset(&mut self) {
        *self = Self {
            catch_delay: self.catch_delay,
            engaged: self.engaged,
            drawn: self.drawn,
            ..Self::default()
        };
    }

    /// A one-button jump held from before this level or since the Prince
    /// died, as when it starts the level again, is not a press in it.
    pub(crate) fn hold_jump(&mut self, jump: Option<Jump>) {
        self.jump = jump;
        self.keys.up = self.spent_up();
    }

    pub(crate) fn held_jump(&self) -> Option<Jump> {
        self.jump
    }

    /// CODE 3, $4ab8. Catching a ledge during a fall briefly prevents
    /// climbing. Releasing Shift still lets go of the ledge immediately.
    pub(crate) fn caught(&mut self) {
        self.catch_delay = 12;
    }

    // Movement changes clear directional presses. Shift has its own latch,
    // so holding an attack through recovery cannot start another strike.
    fn cleared_directions(&self) -> Keys {
        Keys {
            shift: self.keys.shift,
            up: self.spent_up(),
            ..Keys::default()
        }
    }

    /// Up once its press is cleared. The Mac takes a key still held for a
    /// new press, but one press of the forward jump never jumps twice.
    fn spent_up(&self) -> Key {
        if self.jump == Some(Jump::Forward) {
            Key::Used
        } else {
            Key::Free
        }
    }

    /// Where a new press of a one-button jump goes. An arrow held, pressed
    /// with it or still waiting for the Prince steers the forward jump.
    fn steer(&self, jump: Jump, input: Input) -> Jump {
        let held = (input.left, input.right);
        let waiting = (
            self.keys.forward == Key::Pending,
            self.keys.back == Key::Pending,
        );
        match (jump, held, waiting) {
            (Jump::Forward, (true, false), _) => Jump::Left,
            (Jump::Forward, (false, true), _) => Jump::Right,
            (Jump::Forward, (false, false), (true, false)) => Jump::Left,
            (Jump::Forward, (false, false), (false, true)) => Jump::Right,
            _ => jump,
        }
    }

    /// CODE 3, $4e76. Key presses are recorded even when the opening
    /// sound keeps the Prince crouched for another frame.
    pub(crate) fn buffer(&mut self, input: Input) -> Input {
        self.leapt = input.jump.is_some() && input.jump != self.jump;
        if let Some(jump) = input.jump.filter(|_| self.leapt) {
            self.leap = Some(self.steer(jump, input));
        }
        self.jump = input.jump;
        let mut input = input.chord();
        if input.left && input.right {
            input.left = false;
            input.right = false;
        }
        if input.up && input.down {
            input.up = false;
            input.down = false;
        }
        // Decided before the update, so a press that was used or cleared
        // never lends its Shift to the next one.
        self.careful &= self.keys.sideways();
        self.keys.forward.update(input.left);
        self.keys.back.update(input.right);
        self.keys.up.update(input.up);
        self.keys.down.update(input.down);
        self.keys.shift.update(input.shift);
        self.draw.update(input.draw);
        self.careful |= input.shift && self.keys.sideways();
        input
    }

    /// A key in `input` that the controls have not taken in yet. A key held
    /// since its last use is not new.
    pub(crate) fn fresh(&self, input: Input) -> bool {
        let input = input.chord();
        let sideways = !(input.left && input.right);
        let vertical = !(input.up && input.down);
        [
            (sideways && input.left, self.keys.forward),
            (sideways && input.right, self.keys.back),
            (vertical && input.up, self.keys.up),
            (vertical && input.down, self.keys.down),
            (input.shift, self.keys.shift),
            (input.draw, self.draw),
        ]
        .iter()
        .any(|&(pressed, key)| pressed && key == Key::Free)
    }

    /// Whether `input` would start a move now, decided on a copy.
    pub(crate) fn starts(&self, state: &State<'_>, input: Input) -> bool {
        let mut trial = self.clone();
        trial.decide(state, input).is_some() || trial.offset_x != 0
    }

    /// Whether a move that has just ended may lead straight into the next.
    /// As in the PoP2 port, the Prince stands for a moment after a climb.
    /// Near a guard the Mac's order stays: his distance dates from before
    /// the move, and it decides whether the Prince turns or draws.
    pub(crate) fn may_chain(&self) -> bool {
        let near = |enemy: Opponent| (-24..104).contains(&enemy.distance);
        !self.climbing && !self.opponent.is_some_and(near)
    }

    pub fn decide(&mut self, state: &State<'_>, input: Input) -> Option<u8> {
        // CODE 3, $2c66. Entering a room ends the deliberate sheathe,
        // including when the same guard follows through the doorway.
        if self.sheathed_in != Some(state.room) {
            self.sheathed_in = None;
        }
        self.offset_x = 0;
        self.face_left = false;
        self.pickup = None;
        self.attack_requested = false;
        self.quick_parry = false;
        self.catch_delay = self.catch_delay.saturating_sub(1);
        self.hang_bump = false;
        let mut input = self.buffer(input);

        // The game evaluates controls facing left and restores the physical
        // key order before saving the latches for the next tick.
        if !state.left {
            std::mem::swap(&mut self.keys.forward, &mut self.keys.back);
            std::mem::swap(&mut input.left, &mut input.right);
        }
        let choice = self.select(state, input);
        if !state.left {
            std::mem::swap(&mut self.keys.forward, &mut self.keys.back);
        }
        choice
    }

    fn select(&mut self, s: &State<'_>, held: Input) -> Option<u8> {
        if !s.sword {
            self.drawn = false;
        }
        let standing = matches!(s.frame, 15 | 50..=52);
        // As in the PoP2 port, Ctrl away from rest does not wait for it.
        if self.draw == Key::Pending && (s.sword || !standing) {
            self.draw = Key::Used;
        }
        // The Mac needs a key held until the Prince can use it, and its
        // sideways jumps are no more than the two keys at once.
        let kept = match held.jump {
            None => s.extras.queued_presses && s.action != 5,
            Some(Jump::Forward) => true,
            Some(Jump::Left | Jump::Right) => s.extras.queued_presses,
        };
        if !kept {
            self.leap = None;
        }
        // In a run, in the air, on a ledge and with the sword out, the
        // one-button jump is just Up. A press that comes as the run ends
        // waits for the end of the brake.
        let braking = self.leapt && matches!(s.frame, 7 | 11) && !held.left && !held.right;
        if s.sword
            || s.action == 4
            || (matches!(s.frame, 4..=14 | 34..=44 | 87..=99 | 135..=148) && !braking)
        {
            self.leap = None;
        }
        if matches!(s.action, 4 | 5) {
            self.climbing = false;
            self.keys = self.cleared_directions();
            return None;
        }
        if s.sword {
            self.sheathing = false;
            return self.fight(s);
        }
        // The sheathe ends at rest, after poses 50-52 that already take
        // commands. Until then Down only puts the sword away.
        if self.sheathing {
            self.sheathing = s.frame != 15;
            if self.sheathing && self.keys.down == Key::Pending {
                self.keys.down = Key::Used;
            }
        }
        match s.frame {
            15 | 50..=52 => self.standing(s, held),
            48 if held.left && !held.shift && !held.up && self.leap.is_none() => Some(43),
            // The extra leaves Up pending at poses 2 and 3, for running().
            0..=3 if held.left && held.up && !(s.extras.early_run_jump && s.frame >= 2) => {
                self.jump()
            }
            // The arrow was let go before the one-button jump.
            0..=3 if !held.left && self.leaps_ahead(s) => self.jump(),
            67..=69 if held.left || self.keys.forward == Key::Pending => self.jump(),
            4..=14 => self.running(s, held),
            // Landing from a running jump. The extra waits for a tapped Up
            // in the run, but as in the PoP2 port a press made in the air
            // does not take off again the moment the Prince lands.
            44 if s.extras.queued_presses => {
                if self.keys.up == Key::Pending {
                    self.keys.up = Key::Used;
                }
                None
            }
            87..=99 => self.hanging(s, held),
            109 => {
                if self.keys.shift == Key::Pending
                    && let Some(seq) = self.collect(s)
                {
                    return Some(seq);
                }
                if !held.down {
                    return Some(49);
                }
                if self.keys.forward == Key::Pending {
                    self.keys.forward = Key::Used;
                    return Some(79);
                }
                None
            }
            _ => None,
        }
    }

    fn standing(&mut self, s: &State<'_>, held: Input) -> Option<u8> {
        self.climbing = false;
        if held.shift
            && self.keys.shift == Key::Pending
            && let Some(seq) = self.collect(s)
        {
            self.leap = None;
            return Some(seq);
        }
        if self.opponent.is_none() && held.shift {
            self.sheathed_in = None;
        }
        if self.draw == Key::Pending {
            self.draw = Key::Used;
            let directions = [
                self.keys.forward,
                self.keys.back,
                self.keys.up,
                self.keys.down,
            ];
            if s.extras.free_sword
                && s.armed
                && !held.left
                && !held.right
                && !directions.contains(&Key::Pending)
            {
                self.keys = Keys {
                    shift: Key::Used,
                    ..Keys::default()
                };
                self.drawn = true;
                self.sheathed_in = None;
                return Some(55);
            }
        }
        if let Some(enemy) = self.opponent
            && (self.sheathed_in.is_none() || held.shift)
            && (-10..90).contains(&enemy.distance)
        {
            self.engaged = true;
            if (-6..0).contains(&enemy.distance) {
                return Some(self.turn(s));
            }
            self.keys = Keys {
                forward: Key::Used,
                shift: Key::Used,
                ..Keys::default()
            };
            self.sheathed_in = None;
            return Some(55);
        }
        if let Some(leap) = self.leap {
            // As on the Mac, only Up pressed with an arrow passes the stairs.
            let ahead = leap == Jump::Forward;
            if (exit_door(s).is_some() && (ahead || !self.leapt)) || (ahead && climbable(s)) {
                self.leap = None;
                self.keys.up = Key::Pending;
            } else if self.leaps_ahead(s) {
                return self.jump();
            } else {
                // The jump follows once he has turned.
                return Some(self.turn(s));
            }
        }
        let queued = s.extras.queued_presses;
        let careful = held.shift || (queued && self.careful);
        if self.keys.forward == Key::Pending && !careful {
            if self.keys.up == Key::Pending {
                return self.jump();
            }
            return self.run(s);
        }
        if self.keys.back == Key::Pending {
            return Some(self.turn(s));
        }
        if self.keys.up == Key::Pending {
            if let Some(col) = exit_door(s) {
                self.offset_x = 68 + 14 * col - s.x;
                self.face_left = true;
                return Some(70);
            }
            if held.left {
                return self.jump();
            }
            return Some(self.vertical(s));
        }
        if self.keys.down == Key::Pending {
            return self.duck(s);
        }
        // The Mac steps only while the arrow is still held.
        if self.keys.forward == Key::Pending && careful && (held.left || queued) {
            return Some(self.step(s));
        }
        if held.left && !held.shift {
            let run = self.run(s);
            // Up and the arrow held through a standing jump repeat it. The
            // Mac gets there after the first stride of a run.
            if s.extras.chained_moves && held.up && run == Some(1) {
                return self.jump();
            }
            return run;
        }
        None
    }

    fn turn(&mut self, s: &State<'_>) -> u8 {
        self.keys = Keys {
            back: Key::Used,
            ..self.cleared_directions()
        };
        // CODE 4, $063e. Turning to face a guard can draw the sword
        // even when the guard is too far behind for an automatic turn.
        if self.opponent.is_some_and(|enemy| enemy.distance <= 0) && s.distance() >= 2 {
            self.sheathed_in = None;
            89
        } else {
            5
        }
    }

    fn run(&mut self, s: &State<'_>) -> Option<u8> {
        let (distance, limit) = s.step_limit();
        if let Limit::Wall(kind) = limit
            && kind != 18
            && distance < 8
        {
            return (self.keys.forward == Key::Pending).then(|| self.step(s));
        }
        Some(1)
    }

    fn step(&mut self, s: &State<'_>) -> u8 {
        self.keys.forward = Key::Used;
        self.keys.shift = Key::Used;
        let (distance, limit) = s.step_limit();
        if distance != 0 {
            self.stepped = true;
            return 28 + distance as u8;
        }
        if limit == Limit::Edge && self.stepped {
            self.stepped = false;
            return 44;
        }
        39
    }

    /// A one-button jump waits for the side the Prince already faces.
    fn leaps_ahead(&self, s: &State<'_>) -> bool {
        self.leap.is_some_and(|jump| match jump {
            Jump::Forward => true,
            Jump::Left => s.left,
            Jump::Right => !s.left,
        })
    }

    fn jump(&mut self) -> Option<u8> {
        self.leap = None;
        self.keys.forward = Key::Used;
        self.keys.up = Key::Used;
        Some(3)
    }

    fn running(&mut self, s: &State<'_>, held: Input) -> Option<u8> {
        if !held.left && !held.right && matches!(s.frame, 7 | 11) {
            self.keys = Keys {
                forward: Key::Used,
                ..self.cleared_directions()
            };
            return Some(13);
        }
        if held.right {
            self.keys = Keys {
                back: Key::Used,
                ..self.cleared_directions()
            };
            return Some(6);
        }
        let queued_up = s.extras.queued_presses && self.keys.up == Key::Pending;
        if held.up || queued_up {
            let fresh = self.keys.up == Key::Pending || s.extras.held_jumps;
            if !fresh || s.frame < 7 {
                return None;
            }
            // Look two tiles ahead. Early requests remain pending until a
            // take-off position is in reach of the running jump sequence.
            let probe = s.x + 4 * s.sign();
            for ahead in 1..=2 {
                let tile = s.tile(column(probe) + s.sign() * ahead, s.row);
                if tile.kind == 2 || !floor(tile.kind) {
                    let delta = edge_distance(probe, s.left) + 14 * (ahead - 2);
                    if delta >= 2 {
                        return None;
                    }
                    self.offset_x = (4 + if delta < -8 { -3 } else { delta }) * s.sign();
                    break;
                }
            }
            self.keys = Keys {
                up: Key::Used,
                ..self.cleared_directions()
            };
            return Some(4);
        }
        if self.keys.down == Key::Pending {
            self.keys.down = Key::Used;
            return Some(26);
        }
        None
    }
}

impl Controls {
    fn duck(&mut self, s: &State<'_>) -> Option<u8> {
        self.keys.down = Key::Used;
        let distance = s.distance();
        if !floor(s.relative(1, 0).kind) && distance < 3 {
            self.offset_x = 5 * s.sign();
            return None;
        }
        let here = s.relative(0, 0);
        if distance >= 8
            && grabbable(s.relative(-1, 0), here, s.left)
            && !(s.left && here.kind == 4 && here.modifier < 24)
        {
            self.offset_x = (distance - 9) * s.sign();
            return Some(68);
        }
        self.keys = Keys {
            down: Key::Used,
            ..self.cleared_directions()
        };
        Some(50)
    }

    fn collect(&mut self, s: &State<'_>) -> Option<u8> {
        let col = column(s.foot_x);
        let mut target = col + s.sign();
        if matches!(s.relative(0, 0).kind, 10 | 22) {
            if !floor(s.relative(-1, 0).kind) {
                return None;
            }
            self.offset_x = -14 * s.sign();
            target = col;
        }
        let item = s.tile(target, s.row);
        if !matches!(item.kind, 10 | 22) {
            return None;
        }
        if s.frame != 109 {
            if s.distance() > 0 {
                self.offset_x += s.distance() * s.sign();
            }
            if !s.left {
                self.offset_x -= if item.kind == 10 { 1 } else { 2 };
            }
            self.keys = Keys {
                down: Key::Used,
                ..self.cleared_directions()
            };
            return Some(50);
        }
        self.keys.shift = Key::Used;
        self.pickup = position(s.level, s.room, target, s.row);
        Some(if item.kind == 22 { 91 } else { 78 })
    }

    fn vertical(&mut self, s: &State<'_>) -> u8 {
        self.keys = Keys {
            up: Key::Used,
            ..self.cleared_directions()
        };
        let above = s.relative(0, 1);
        let distance = s.distance();
        if grabbable(above, s.relative(1, 1), s.left) {
            if distance < 4 && s.step_limit().1 == Limit::Edge {
                self.offset_x = distance * s.sign();
                return 8;
            }
            self.offset_x = (distance - 4) * s.sign();
            return 24;
        }
        if distance >= 6 && grabbable(s.relative(-1, 1), above, s.left) {
            if !floor(s.relative(-1, 0).kind) {
                self.offset_x = (distance - 10) * s.sign();
                return 16;
            }
            self.offset_x = (distance - 18) * s.sign();
            return 24;
        }
        let (limit, kind) = s.step_limit();
        if matches!(kind, Limit::Wall(_)) && limit < 4 {
            self.offset_x = (limit - 3) * s.sign();
        }
        let head = (s.foot_x + self.offset_x - 64).div_euclid(14);
        let ceiling = s.tile(head, s.row - 1);
        if floor(ceiling.kind) || ceiling.kind == 20 {
            14
        } else {
            28
        }
    }

    fn hanging(&mut self, s: &State<'_>, held: Input) -> Option<u8> {
        let ledge = s.relative(0, 1);
        let up = held.up || (s.extras.queued_presses && self.keys.up == Key::Pending);
        if self.catch_delay == 0 && up {
            self.climbing = true;
            self.keys = Keys {
                shift: Key::Used,
                up: Key::Used,
                ..Keys::default()
            };
            return Some(
                if (!s.left && matches!(ledge.kind, 13 | 18))
                    || (s.left && ledge.kind == 4 && ledge.modifier < 24)
                {
                    73
                } else {
                    10
                },
            );
        }
        let here = s.relative(0, 0);
        let blocked = here.kind == 20 || (s.left && matches!(here.kind, 7 | 12));
        if held.shift {
            if s.action != 6 && blocked {
                self.hang_bump = self.catch_delay == 0;
                return Some(25);
            }
            if floor(ledge.kind) {
                return None;
            }
        }
        self.keys = Keys {
            down: Key::Used,
            ..self.cleared_directions()
        };
        if !floor(here.kind) && !floor(s.relative(-1, 0).kind) {
            return Some(23);
        }
        if blocked {
            self.offset_x = -7 * s.sign();
        }
        Some(11)
    }

    fn fight(&mut self, s: &State<'_>) -> Option<u8> {
        if s.action >= 2 {
            return None;
        }
        let enemy = self.opponent.filter(|enemy| enemy.distance < 90);
        if enemy.is_none() {
            // CODE 4, $0d5e.
            self.engaged = false;
            if !self.drawn {
                if s.frame != 171 {
                    return None;
                }
                self.sheathing = s.extras.quiet_sheathe;
                return Some(92);
            }
        }
        if enemy.is_some_and(|enemy| enemy.distance < -4) {
            return Some(60);
        }
        if self.keys.shift == Key::Pending {
            self.attack_requested = true;
            let attack = match s.frame {
                157 | 158 | 170 | 171 | 165 => Some(75),
                150 | 161 => Some(66),
                _ => None,
            };
            if attack.is_some() {
                self.keys.shift = Key::Used;
                return attack;
            }
        } else if s.frame == 161 {
            return Some(57);
        }
        let ready = matches!(s.frame, 158 | 170 | 171);
        if self.keys.down == Key::Pending {
            if !ready {
                return None;
            }
            self.keys.down = Key::Used;
            self.sheathed_in = Some(s.room);
            // CODE 4, $0e0e.
            self.engaged = false;
            self.drawn = false;
            self.sheathing = s.extras.quiet_sheathe;
            return Some(93);
        }
        if self.keys.up == Key::Pending {
            if s.frame == 167 {
                self.keys.up = Key::Used;
                return Some(61);
            }
            if (ready || matches!(s.frame, 168 | 165))
                && enemy.is_none_or(|enemy| enemy.frame != 168)
            {
                self.keys.up = Key::Used;
                self.quick_parry = enemy.is_some_and(|enemy| enemy.frame == 153);
                return Some(62);
            }
        } else if ready && self.keys.forward == Key::Pending {
            self.keys.forward = Key::Used;
            return Some(86);
        } else if ready && self.keys.back == Key::Pending {
            self.keys.back = Key::Used;
            return Some(57);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: Input = Input {
        left: false,
        right: true,
        up: false,
        down: false,
        shift: false,
        draw: false,
        jump: None,
    };
    const DIAGONAL: Input = Input { up: true, ..RIGHT };
    const CAREFUL: Input = Input {
        shift: true,
        ..RIGHT
    };

    fn level(changes: &[(usize, u8)]) -> Level {
        let mut bytes = [0u8; 2304];
        bytes[10..20].fill(1);
        bytes[2112] = 1;
        bytes[2136..2160].fill(30);
        for &(at, value) in changes {
            bytes[at] = value;
        }
        Level::parse(&bytes).unwrap()
    }

    fn standing(level: &Level) -> State<'_> {
        State {
            frame: 15,
            action: 0,
            left: false,
            x: 77,
            y: 118,
            foot_x: 74,
            bounds: Bounds {
                left: 73,
                right: 77,
                height: 43,
                inset: 0,
            },
            row: 1,
            room: 1,
            sword: false,
            armed: true,
            exit_open: false,
            level,
            extras: Extras::default(),
        }
    }

    #[test]
    fn a_gate_across_the_room_boundary_limits_the_step_from_the_pose_edge() {
        let level = level(&[(19, 4), (1956, 1)]);
        let state = State {
            room: 2,
            x: 57,
            foot_x: 54,
            bounds: Bounds {
                left: 54,
                right: 58,
                height: 43,
                inset: 0,
            },
            ..standing(&level)
        };
        assert_eq!(state.step_limit(), (3, Limit::Wall(4)));
        assert_eq!(Controls::default().decide(&state, RIGHT), Some(31));
    }

    #[test]
    fn first_stride_allows_standing_jump_then_waits_for_takeoff() {
        let level = level(&[(14, 0)]);
        let mut state = standing(&level);
        let mut controls = Controls::default();
        assert_eq!(controls.decide(&state, DIAGONAL), Some(3));
        controls = Controls::default();
        assert_eq!(controls.decide(&state, RIGHT), Some(1));
        state.action = 1;
        state.frame = 4;
        assert_eq!(controls.decide(&state, DIAGONAL), None);
        state.frame = 7;
        state.x = 91;
        assert_eq!(controls.decide(&state, DIAGONAL), None);
        state.frame = 11;
        state.x = 103;
        assert_eq!(controls.decide(&state, DIAGONAL), Some(4));
        assert_eq!(controls.offset_x, 3);
        assert_eq!(controls.decide(&state, DIAGONAL), None);
        assert_eq!(controls.offset_x, 0);
    }

    #[test]
    fn early_running_jump_keeps_up_from_the_second_pose() {
        let level = level(&[]);
        for extras in [Extras::default(), Extras::ALL] {
            let early = extras.early_run_jump;
            for frame in 1..=3 {
                let mut state = State {
                    extras,
                    ..standing(&level)
                };
                let mut controls = Controls::default();
                assert_eq!(controls.decide(&state, RIGHT), Some(1));
                state.action = 1;
                state.frame = frame;
                let standing_jump = !early || frame == 1;
                let choice = controls.decide(&state, DIAGONAL);
                assert_eq!(choice, standing_jump.then_some(3), "{frame} {early}");
                if standing_jump {
                    continue;
                }
                // Up stays pending and still needs holding at take-off.
                for frame in 4..=6 {
                    state.frame = frame;
                    assert_eq!(controls.decide(&state, DIAGONAL), None);
                }
                state.frame = 7;
                assert_eq!(controls.decide(&state, DIAGONAL), Some(4));
            }
        }
    }

    #[test]
    fn holding_up_repeats_running_jumps_only_with_the_extra() {
        let level = level(&[]);
        for extras in [Extras::default(), Extras::ALL] {
            let mut state = State {
                extras,
                ..standing(&level)
            };
            let mut controls = Controls::default();
            assert_eq!(controls.decide(&state, RIGHT), Some(1));
            state.action = 1;
            state.frame = 7;
            assert_eq!(controls.decide(&state, DIAGONAL), Some(4));
            // Landing back in the run with Up still held.
            state.frame = 9;
            let again = controls.decide(&state, DIAGONAL);
            assert_eq!(again, extras.held_jumps.then_some(4));
            // A short Up never repeats.
            controls.decide(&state, RIGHT);
            assert_eq!(controls.decide(&state, RIGHT), None);
        }
    }

    fn en_garde(level: &Level, extras: Extras) -> State<'_> {
        State {
            frame: 171,
            action: 1,
            sword: true,
            extras,
            ..standing(level)
        }
    }

    const DOWN: Input = Input {
        right: false,
        down: true,
        ..RIGHT
    };
    const CTRL: Input = Input {
        right: false,
        shift: true,
        draw: true,
        ..RIGHT
    };

    #[test]
    fn down_during_the_automatic_sheathe_crouches_only_without_the_extra() {
        let level = level(&[]);
        for extras in [Extras::default(), Extras::ALL] {
            let mut controls = Controls::default();
            let mut state = en_garde(&level, extras);
            // The guard has fallen and Down arrives as the sword goes away.
            assert_eq!(controls.decide(&state, DOWN), Some(92));
            state.sword = false;
            state.frame = 233;
            assert_eq!(controls.decide(&state, Input::default()), None);
            // Pose 51 already takes commands, but the sheathe is not over.
            state.frame = 51;
            let late = controls.decide(&state, DOWN);
            assert_eq!(late, (!extras.quiet_sheathe).then_some(50));
            if late.is_some() {
                continue;
            }
            state.frame = 15;
            state.action = 0;
            assert_eq!(controls.decide(&state, Input::default()), None);
            // A new press still crouches.
            assert_eq!(controls.decide(&state, DOWN), Some(50));
        }
    }

    #[test]
    fn ctrl_draws_the_sword_only_with_the_extra_and_once_found() {
        let level = level(&[]);
        for (extras, armed, drawn) in [
            (Extras::default(), true, false),
            (Extras::ALL, false, false),
            (Extras::ALL, true, true),
        ] {
            let state = State {
                armed,
                extras,
                ..standing(&level)
            };
            let mut controls = Controls::default();
            let choice = controls.decide(&state, CTRL);
            assert_eq!(choice, drawn.then_some(55), "{extras:?} {armed}");
        }
        // Ctrl with a direction is still the Mac's careful step.
        let state = State {
            extras: Extras::ALL,
            ..standing(&level)
        };
        let careful = Input {
            right: true,
            ..CTRL
        };
        let step = Controls::default().decide(&state, CAREFUL);
        assert!(matches!(step, Some(29..=44)));
        assert_eq!(Controls::default().decide(&state, careful), step);
    }

    #[test]
    fn ctrl_away_from_rest_is_not_kept_for_later() {
        let level = level(&[]);
        let mut state = State {
            extras: Extras::ALL,
            ..standing(&level)
        };
        state.frame = 130;
        let mut controls = Controls::default();
        assert_eq!(controls.decide(&state, CTRL), None);
        state.frame = 15;
        assert_eq!(controls.decide(&state, Input::default()), None);
    }

    #[test]
    fn a_sword_drawn_with_ctrl_stays_out_until_down() {
        let level = level(&[]);
        let mut controls = Controls::default();
        let rest = State {
            extras: Extras::ALL,
            ..standing(&level)
        };
        assert_eq!(controls.decide(&rest, CTRL), Some(55));
        let mut state = en_garde(&level, Extras::ALL);
        for _ in 0..3 {
            assert_eq!(controls.decide(&state, Input::default()), None);
        }
        assert_eq!(controls.decide(&state, RIGHT), Some(86));
        assert_eq!(controls.decide(&state, Input::default()), None);
        let strike = Input {
            shift: true,
            ..Input::default()
        };
        assert_eq!(controls.decide(&state, strike), Some(75));
        state.frame = 171;
        assert_eq!(controls.decide(&state, DOWN), Some(93));
        // Once put away, the next drawn sword is the game's own again.
        state.sword = false;
        controls.decide(&state, Input::default());
        state.sword = true;
        assert_eq!(controls.decide(&state, Input::default()), Some(92));
    }

    #[test]
    fn releasing_a_run_stops_only_on_a_plant_frame() {
        let level = level(&[]);
        let mut state = standing(&level);
        let mut controls = Controls::default();
        assert_eq!(controls.decide(&state, RIGHT), Some(1));
        for frame in [5, 6, 8, 9, 10] {
            state.frame = frame;
            assert_eq!(controls.decide(&state, Input::default()), None);
        }
        state.frame = 11;
        assert_eq!(controls.decide(&state, Input::default()), Some(13));
    }

    /// The brake (sequence 13) ends with poses 49-52, and 50 already
    /// takes commands.
    fn braking(level: &Level, extras: Extras) -> (Controls, State<'_>) {
        let mut state = State {
            extras,
            ..standing(level)
        };
        let mut controls = Controls::default();
        assert_eq!(controls.decide(&state, RIGHT), Some(1));
        state.action = 1;
        state.frame = 11;
        assert_eq!(controls.decide(&state, Input::default()), Some(13));
        state.frame = 53;
        assert_eq!(controls.decide(&state, Input::default()), None);
        state.frame = 54;
        (controls, state)
    }

    #[test]
    fn shift_and_an_arrow_tapped_in_a_brake_step_only_with_the_extra() {
        let level = level(&[]);
        for extras in [Extras::default(), Extras::ALL] {
            let (mut controls, mut state) = braking(&level, extras);
            assert_eq!(controls.decide(&state, CAREFUL), None);
            state.frame = 49;
            assert_eq!(controls.decide(&state, Input::default()), None);
            state.frame = 50;
            let choice = controls.decide(&state, Input::default());
            if extras.queued_presses {
                assert!(matches!(choice, Some(29..=44)), "{choice:?}");
            } else {
                assert_eq!(choice, Some(1));
            }
        }
    }

    #[test]
    fn an_arrow_tapped_with_shift_held_steps_only_with_the_extra() {
        let level = level(&[]);
        let shift = Input {
            shift: true,
            ..Input::default()
        };
        for extras in [Extras::default(), Extras::ALL] {
            let (mut controls, mut state) = braking(&level, extras);
            assert_eq!(controls.decide(&state, CAREFUL), None);
            state.frame = 50;
            let choice = controls.decide(&state, shift);
            if extras.queued_presses {
                assert!(matches!(choice, Some(29..=44)), "{choice:?}");
                continue;
            }
            // The Mac waits while Shift is held, then runs.
            for frame in [51, 52, 15] {
                state.frame = frame;
                assert_eq!(controls.decide(&state, shift), None);
            }
            assert_eq!(controls.decide(&state, Input::default()), Some(1));
        }
    }

    #[test]
    fn a_queued_arrow_without_shift_still_runs_and_used_presses_lend_no_shift() {
        let level = level(&[]);
        let (mut controls, mut state) = braking(&level, Extras::ALL);
        assert_eq!(controls.decide(&state, RIGHT), None);
        state.frame = 50;
        assert_eq!(controls.decide(&state, Input::default()), Some(1));

        // A careful step uses its Shift. The next tap alone is a run.
        let mut state = State {
            extras: Extras::ALL,
            ..standing(&level)
        };
        let mut controls = Controls::default();
        assert!(matches!(controls.decide(&state, CAREFUL), Some(29..=44)));
        state.frame = 121;
        controls.decide(&state, Input::default());
        assert_eq!(controls.decide(&state, RIGHT), None);
        state.frame = 15;
        assert_eq!(controls.decide(&state, Input::default()), Some(1));
    }

    #[test]
    fn a_second_careful_tap_during_a_step_is_the_next_step() {
        let level = level(&[]);
        let shift = Input {
            shift: true,
            ..Input::default()
        };
        for extras in [Extras::default(), Extras::ALL] {
            let mut state = State {
                extras,
                ..standing(&level)
            };
            let mut controls = Controls::default();
            assert!(matches!(controls.decide(&state, CAREFUL), Some(29..=44)));
            state.frame = 121;
            assert_eq!(controls.decide(&state, shift), None);
            assert_eq!(controls.decide(&state, CAREFUL), None);
            state.frame = 132;
            assert_eq!(controls.decide(&state, shift), None);
            state.frame = 15;
            let choice = controls.decide(&state, shift);
            if extras.queued_presses {
                assert!(matches!(choice, Some(29..=44)), "{choice:?}");
            } else {
                assert_eq!(choice, None);
                assert_eq!(controls.decide(&state, Input::default()), Some(1));
            }
        }
    }

    #[test]
    fn a_tapped_up_waits_for_the_running_take_off_only_with_the_extra() {
        let level = level(&[(14, 0)]);
        for extras in [Extras::default(), Extras::ALL] {
            let mut state = State {
                extras,
                ..standing(&level)
            };
            let mut controls = Controls::default();
            assert_eq!(controls.decide(&state, RIGHT), Some(1));
            state.action = 1;
            state.frame = 7;
            state.x = 91;
            assert_eq!(controls.decide(&state, DIAGONAL), None);
            state.frame = 9;
            assert_eq!(controls.decide(&state, RIGHT), None);
            state.frame = 11;
            state.x = 103;
            let choice = controls.decide(&state, RIGHT);
            assert_eq!(choice, extras.queued_presses.then_some(4));
        }
    }

    #[test]
    fn only_a_key_not_yet_taken_in_is_fresh() {
        let level = level(&[]);
        let state = standing(&level);
        let mut controls = Controls::default();
        assert!(controls.fresh(RIGHT));
        assert!(controls.fresh(DOWN));
        let both = Input {
            left: true,
            ..RIGHT
        };
        assert!(!controls.fresh(both));
        assert!(controls.fresh(CTRL));
        assert_eq!(controls.decide(&state, DOWN), Some(50));
        assert!(!controls.fresh(DOWN));
        controls.decide(&state, Input::default());
        assert!(controls.fresh(DOWN));
    }

    #[test]
    fn a_key_starts_a_step_only_when_it_moves_the_prince() {
        let level = level(&[]);
        let shift = Input {
            shift: true,
            ..Input::default()
        };
        let rest = State {
            extras: Extras::ALL,
            ..standing(&level)
        };
        let controls = Controls::default();
        for key in [RIGHT, DOWN, CTRL, CAREFUL] {
            assert!(controls.starts(&rest, key), "{key:?}");
        }
        // Shift by itself only picks things up, and there is nothing here.
        assert!(!controls.starts(&rest, shift));
        let guard = en_garde(&level, Extras::ALL);
        let controls = Controls {
            opponent: Some(Opponent {
                distance: 40,
                frame: 158,
            }),
            ..Controls::default()
        };
        for key in [RIGHT, DOWN, shift] {
            assert!(controls.starts(&guard, key), "{key:?}");
        }
        // The middle of a strike takes nothing new.
        let striking = State {
            frame: 153,
            action: 1,
            ..guard
        };
        assert!(!controls.starts(&striking, RIGHT));
    }

    #[test]
    fn a_standing_jump_held_through_its_landing_repeats_without_a_stride() {
        let level = level(&[]);
        for extras in [Extras::default(), Extras::ALL] {
            let state = State {
                extras,
                ..standing(&level)
            };
            let mut controls = Controls::default();
            assert_eq!(controls.decide(&state, DIAGONAL), Some(3));
            let next = if extras.chained_moves { 3 } else { 1 };
            assert_eq!(controls.decide(&state, DIAGONAL), Some(next));
        }
    }

    #[test]
    fn a_climb_or_a_guard_close_by_keeps_the_standing_pose() {
        let level = level(&[]);
        let mut controls = Controls::default();
        assert!(controls.may_chain());
        controls.climbing = true;
        assert!(!controls.may_chain());
        // Once he has stood, the climb is over.
        controls.decide(&standing(&level), Input::default());
        assert!(controls.may_chain());
        for (distance, chains) in [(150, true), (60, false), (-10, false), (-40, true)] {
            controls.opponent = Some(Opponent {
                distance,
                frame: 158,
            });
            assert_eq!(controls.may_chain(), chains, "{distance}");
        }
    }

    #[test]
    fn up_tapped_in_the_air_does_not_jump_again_on_landing() {
        let level = level(&[]);
        let mut state = State {
            extras: Extras::ALL,
            ..standing(&level)
        };
        let mut controls = Controls::default();
        assert_eq!(controls.decide(&state, RIGHT), Some(1));
        state.action = 1;
        state.frame = 7;
        assert_eq!(controls.decide(&state, DIAGONAL), Some(4));
        state.frame = 37;
        assert_eq!(controls.decide(&state, RIGHT), None);
        assert_eq!(controls.decide(&state, DIAGONAL), None);
        state.frame = 44;
        assert_eq!(controls.decide(&state, RIGHT), None);
        state.frame = 7;
        assert_eq!(controls.decide(&state, RIGHT), None);
        // Up held through the landing still repeats the jump.
        state.frame = 37;
        assert_eq!(controls.decide(&state, DIAGONAL), None);
        state.frame = 44;
        assert_eq!(controls.decide(&state, DIAGONAL), None);
        state.frame = 7;
        assert_eq!(controls.decide(&state, DIAGONAL), Some(4));
    }

    #[test]
    fn a_tapped_up_climbs_once_the_grip_allows_only_with_the_extra() {
        let level = level(&[(0, 1), (10, 0)]);
        let grip = Input {
            shift: true,
            ..Input::default()
        };
        for extras in [Extras::default(), Extras::ALL] {
            let mut state = State {
                extras,
                ..standing(&level)
            };
            state.frame = 87;
            let mut controls = Controls::default();
            controls.caught();
            assert_eq!(controls.decide(&state, Input { up: true, ..grip }), None);
            let mut climbed = None;
            for step in 0..12 {
                if let Some(seq) = controls.decide(&state, grip) {
                    climbed = Some((step, seq));
                    break;
                }
            }
            assert_eq!(climbed, extras.queued_presses.then_some((10, 10)));
        }
    }

    #[test]
    fn buffered_press_survives_release_and_step_requires_a_new_press() {
        let level = level(&[(11, 0)]);
        let mut state = standing(&level);
        let mut controls = Controls::default();
        state.frame = 130;
        assert_eq!(controls.decide(&state, RIGHT), None);
        state.frame = 15;
        assert_eq!(controls.decide(&state, Input::default()), Some(1));

        controls = Controls::default();
        assert_eq!(controls.decide(&state, CAREFUL), Some(32));
        state.x += 4;
        state.foot_x += 4;
        assert_eq!(controls.decide(&state, CAREFUL), None);
        assert_eq!(controls.decide(&state, Input::default()), None);
        assert_eq!(controls.decide(&state, CAREFUL), Some(44));
    }

    #[test]
    fn catching_a_ledge_delays_the_climb_and_softens_the_wall_impact() {
        let level = level(&[(0, 1), (10, 20)]);
        let mut state = standing(&level);
        state.frame = 91;
        state.action = 2;
        let mut controls = Controls::default();
        let grip = Input {
            shift: true,
            ..Input::default()
        };
        let climb = Input { up: true, ..grip };
        assert_eq!(controls.decide(&state, grip), Some(25));
        assert!(controls.hang_bump);
        controls.caught();
        controls.reset();
        assert_eq!(controls.decide(&state, climb), Some(25));
        assert!(!controls.hang_bump);
        state.action = 6;
        for _ in 2..12 {
            assert_eq!(controls.decide(&state, climb), None);
        }
        assert_eq!(controls.decide(&state, climb), Some(10));
        controls.caught();
        assert_eq!(
            controls.decide(
                &state,
                Input {
                    up: true,
                    ..Input::default()
                }
            ),
            Some(23)
        );
    }

    #[test]
    fn hanging_requires_shift_until_climbing() {
        let level = level(&[(0, 1), (10, 0)]);
        let mut state = standing(&level);
        state.frame = 87;
        let mut controls = Controls::default();
        let grip = Input {
            shift: true,
            ..Input::default()
        };
        assert_eq!(controls.decide(&state, grip), None);
        assert_eq!(
            controls.decide(&state, Input { up: true, ..grip }),
            Some(10)
        );
        assert_eq!(controls.decide(&state, Input::default()), Some(23));
    }

    #[test]
    fn turning_towards_a_guard_draws_the_sword_if_there_is_room() {
        let level = level(&[]);
        let mut state = standing(&level);
        let mut controls = Controls {
            opponent: Some(Opponent {
                distance: -22,
                frame: 165,
            }),
            ..Controls::default()
        };
        let back = Input {
            left: true,
            ..Input::default()
        };
        assert_eq!(controls.decide(&state, Input::default()), None);
        assert_eq!(controls.decide(&state, back), Some(89));
        assert_eq!(controls.decide(&state, Input::default()), None);
        state.foot_x = 77;
        assert_eq!(controls.decide(&state, back), Some(5));
    }

    #[test]
    fn a_tap_during_the_opening_sound_can_start_a_crouching_step() {
        let level = level(&[]);
        let mut state = standing(&level);
        state.frame = 109;
        let mut controls = Controls::default();
        let down = Input {
            down: true,
            shift: true,
            ..Input::default()
        };
        controls.buffer(CAREFUL);
        controls.buffer(down);
        assert_eq!(controls.decide(&state, down), Some(79));
        assert_eq!(controls.decide(&state, down), None);
    }

    #[test]
    fn leaving_the_room_cancels_a_deliberate_sheathe() {
        let level = level(&[]);
        let mut state = standing(&level);
        state.frame = 158;
        state.sword = true;
        let mut controls = Controls {
            opponent: Some(Opponent {
                distance: 23,
                frame: 171,
            }),
            ..Controls::default()
        };
        let down = Input {
            down: true,
            ..Input::default()
        };
        controls.engaged = true;
        assert_eq!(controls.decide(&state, down), Some(93));
        assert!(!controls.engaged);
        state.frame = 15;
        state.sword = false;
        assert_eq!(controls.decide(&state, Input::default()), None);
        state.room = 2;
        assert_eq!(controls.decide(&state, Input::default()), Some(55));
        assert!(controls.engaged);
        // Out of reach with the sword drawn, the duel is over.
        state.frame = 158;
        state.sword = true;
        controls.opponent = None;
        controls.decide(&state, Input::default());
        assert!(!controls.engaged);
    }

    #[test]
    fn a_queued_sheathe_blocks_a_parry_until_the_prince_is_ready() {
        let level = level(&[]);
        let mut state = standing(&level);
        state.sword = true;
        state.frame = 165;
        let mut controls = Controls {
            opponent: Some(Opponent {
                distance: 18,
                frame: 153,
            }),
            ..Controls::default()
        };
        let down = Input {
            down: true,
            ..Input::default()
        };
        assert_eq!(controls.decide(&state, down), None);
        assert_eq!(controls.decide(&state, DIAGONAL), None);
        state.frame = 158;
        assert_eq!(controls.decide(&state, DIAGONAL), Some(93));
    }

    #[test]
    fn a_queued_attack_warns_the_guard_before_the_sword_is_ready() {
        let level = level(&[]);
        let mut state = standing(&level);
        state.sword = true;
        state.frame = 208;
        let mut controls = Controls {
            opponent: Some(Opponent {
                distance: 34,
                frame: 158,
            }),
            ..Controls::default()
        };
        let shift = Input {
            shift: true,
            ..Input::default()
        };
        assert_eq!(controls.decide(&state, shift), None);
        assert!(controls.attack_requested);
        state.frame = 158;
        assert_eq!(controls.decide(&state, shift), Some(75));
        assert!(controls.attack_requested);
        assert_eq!(controls.decide(&state, shift), None);
        assert!(!controls.attack_requested);
    }

    #[test]
    fn sword_pickup_and_drawing_have_distinct_sequences() {
        let level = level(&[(11, 22)]);
        let mut state = standing(&level);
        let mut controls = Controls::default();
        let shift = Input {
            shift: true,
            ..Input::default()
        };
        assert_eq!(controls.decide(&state, shift), Some(50));
        assert_eq!(controls.pickup, None);
        state.frame = 109;
        assert_eq!(controls.decide(&state, shift), Some(91));
        assert_eq!(controls.pickup, Some(Position { room: 1, tile: 11 }));
        state.frame = 15;
        controls.opponent = Some(Opponent {
            distance: 45,
            frame: 171,
        });
        assert_eq!(controls.decide(&state, Input::default()), Some(55));
        assert_eq!(controls.pickup, None);
        state.sword = true;
        state.frame = 171;
        assert_eq!(controls.decide(&state, Input::default()), None);
        assert_eq!(controls.decide(&state, shift), Some(75));
        controls.opponent.as_mut().unwrap().frame = 153;
        assert_eq!(
            controls.decide(
                &state,
                Input {
                    up: true,
                    ..Input::default()
                }
            ),
            Some(62)
        );
        assert!(controls.quick_parry);
        assert_eq!(controls.decide(&state, Input::default()), None);
        assert!(!controls.quick_parry);
    }

    #[test]
    fn holding_shift_through_recovery_does_not_repeat_a_strike() {
        let level = level(&[]);
        let mut state = standing(&level);
        state.sword = true;
        state.frame = 171;
        let mut controls = Controls {
            opponent: Some(Opponent {
                distance: 22,
                frame: 171,
            }),
            ..Controls::default()
        };
        let shift = Input {
            shift: true,
            ..Input::default()
        };
        assert_eq!(controls.decide(&state, shift), Some(75));
        state.action = 5;
        state.frame = 155;
        assert_eq!(controls.decide(&state, shift), None);
        state.action = 1;
        state.frame = 157;
        assert_eq!(controls.decide(&state, shift), None);
        assert_eq!(controls.decide(&state, Input::default()), None);
        assert_eq!(controls.decide(&state, shift), Some(75));
    }

    fn button(jump: Jump) -> Input {
        Input {
            jump: Some(jump),
            ..Input::default()
        }
    }

    /// What the Prince does as the poses go by, with `input` at the first.
    fn after(state: &mut State<'_>, input: Input, poses: &[(u8, bool)]) -> Vec<Option<u8>> {
        let mut controls = Controls::default();
        poses
            .iter()
            .enumerate()
            .map(|(i, &(frame, left))| {
                (state.frame, state.left) = (frame, left);
                controls.decide(state, if i == 0 { input } else { Input::default() })
            })
            .collect()
    }

    #[test]
    fn one_button_jumps_ahead_or_the_way_an_arrow_points() {
        let level = level(&[]);
        for left in [false, true] {
            let state = State {
                left,
                ..standing(&level)
            };
            let decide = |input| Controls::default().decide(&state, input);
            assert_eq!(decide(button(Jump::Forward)), Some(3));
            // The sideways ones turn him first if they must.
            let turns = |turn: bool| Some(if turn { 5 } else { 3 });
            assert_eq!(decide(button(Jump::Left)), turns(!left));
            assert_eq!(decide(button(Jump::Right)), turns(left));
            let steered = Input { up: false, ..RIGHT };
            let steered = Input {
                jump: Some(Jump::Forward),
                ..steered
            };
            assert_eq!(decide(steered), turns(left));
            // Shift, held to catch a ledge, does not make it a careful step.
            let grabbing = Input {
                shift: true,
                ..button(Jump::Forward)
            };
            assert_eq!(decide(grabbing), Some(3));
        }
    }

    #[test]
    fn a_tapped_jump_waits_for_the_turn_and_the_brake() {
        let level = level(&[]);
        let mut state = State {
            extras: Extras::ALL,
            ..standing(&level)
        };
        let turn = [(15, false), (45, true), (48, true), (50, true), (16, true)];
        let jumps = [Some(5), None, None, Some(3), None];
        let left = Input {
            left: true,
            ..button(Jump::Forward)
        };
        assert_eq!(after(&mut state, button(Jump::Left), &turn), jumps);
        assert_eq!(after(&mut state, left, &turn), jumps);
        let brake = [(54, false), (49, false), (50, false), (16, false)];
        let jumps = [None, None, Some(3), None];
        assert_eq!(after(&mut state, button(Jump::Forward), &brake), jumps);
        // The press that comes as the run ends is not lost.
        let end = [(7, false), (53, false), (50, false)];
        let jumps = [Some(13), None, Some(3)];
        assert_eq!(after(&mut state, button(Jump::Forward), &end), jumps);
        // On the Mac a tap on the keypad only turns him.
        state.extras = Extras::default();
        let turned = [Some(5), None, None, None, None];
        assert_eq!(after(&mut state, button(Jump::Left), &turn), turned);
    }

    #[test]
    fn a_tap_before_the_jump_still_steers_it() {
        let level = level(&[]);
        let mut state = State {
            extras: Extras::ALL,
            frame: 54,
            ..standing(&level)
        };
        let mut controls = Controls::default();
        let left = Input {
            left: true,
            ..Input::default()
        };
        assert_eq!(controls.decide(&state, left), None);
        assert_eq!(controls.decide(&state, Input::default()), None);
        assert_eq!(controls.decide(&state, button(Jump::Forward)), None);
        state.frame = 50;
        assert_eq!(controls.decide(&state, Input::default()), Some(5));
    }

    #[test]
    fn the_forward_jump_is_up_where_up_does_something_of_its_own() {
        let ledge = level(&[(1, 1)]);
        let mut state = standing(&ledge);
        let forward = button(Jump::Forward);
        assert_eq!(Controls::default().decide(&state, forward), Some(24));
        // An arrow asks for the jump even there.
        let steered = Input {
            jump: Some(Jump::Forward),
            ..RIGHT
        };
        assert_eq!(Controls::default().decide(&state, steered), Some(3));
        assert_eq!(
            Controls::default().decide(&state, button(Jump::Right)),
            Some(3)
        );
        // Hanging it climbs, and with the sword drawn it parries.
        state.frame = 91;
        state.action = 2;
        assert_eq!(Controls::default().decide(&state, forward), Some(10));
        let up = Input {
            up: true,
            ..Input::default()
        };
        state.sword = true;
        state.action = 1;
        for frame in [150, 157, 158, 171] {
            state.frame = frame;
            let fight = |input| {
                let mut controls = Controls {
                    opponent: Some(Opponent {
                        distance: 22,
                        frame: 153,
                    }),
                    ..Controls::default()
                };
                controls.decide(&state, input)
            };
            assert_eq!(fight(forward), fight(up), "{frame}");
        }
        // The stairs of an open exit come first too.
        let door = level(&[(40, 16), (41, 1)]);
        let state = State {
            room: 2,
            exit_open: true,
            ..standing(&door)
        };
        assert_eq!(Controls::default().decide(&state, forward), Some(70));
        assert_eq!(Controls::default().decide(&state, steered), Some(3));
    }

    #[test]
    fn one_press_of_the_forward_jump_jumps_once() {
        let level = level(&[]);
        let mut state = State {
            extras: Extras::ALL,
            ..standing(&level)
        };
        let forward = button(Jump::Forward);
        let mut controls = Controls::default();
        assert!(controls.fresh(forward));
        assert_eq!(controls.decide(&state, forward), Some(3));
        assert!(!controls.fresh(forward));
        // Held through the flight, the landing and a later turn.
        for frame in [16, 33, 15, 15] {
            state.frame = frame;
            assert_eq!(controls.decide(&state, forward), None, "{frame}");
        }
        let left = Input {
            left: true,
            ..forward
        };
        assert_eq!(controls.decide(&state, left), Some(5));
        (state.frame, state.left) = (50, true);
        assert_eq!(controls.decide(&state, forward), None);
        assert_eq!(controls.decide(&state, Input::default()), None);
        assert_eq!(controls.decide(&state, forward), Some(3));
    }

    #[test]
    fn a_one_button_jump_does_not_outlast_a_run_or_a_fall() {
        let level = level(&[]);
        let mut state = State {
            extras: Extras::ALL,
            ..standing(&level)
        };
        let forward = button(Jump::Forward);
        // Let go with the arrow, a jump that found no take-off goes too.
        let run = [(5, false), (7, false), (53, false), (50, false)];
        let stops = [None, Some(13), None, None];
        assert_eq!(after(&mut state, forward, &run), stops);
        state.action = 4;
        assert_eq!(after(&mut state, forward, &[(106, false)]), [None]);
        let mut controls = Controls::default();
        assert_eq!(controls.decide(&state, forward), None);
        state.action = 0;
        state.frame = 15;
        assert_eq!(controls.decide(&state, forward), None);
        // Nor does one held since before the level began.
        let mut controls = Controls::default();
        controls.hold_jump(Some(Jump::Forward));
        assert_eq!(controls.decide(&state, forward), None);
        controls.decide(&state, Input::default());
        assert_eq!(controls.decide(&state, forward), Some(3));
    }

    #[test]
    fn linked_room_coordinates_and_missing_boundaries() {
        let level = level(&[(1952, 2), (1958, 3)]);
        assert_eq!(
            position(&level, 1, -1, -1),
            Some(Position { room: 3, tile: 29 })
        );
        assert_eq!(position(&level, 1, 10, 0), None);
        assert_eq!(column(64), -1);
        assert_eq!(edge_distance(64, false), 0);
        assert_eq!(edge_distance(65, true), 0);
    }
}
