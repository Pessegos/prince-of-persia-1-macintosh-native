//! Movement shared by the Prince and his opponents. Horizontal and vertical
//! positions are in the game's own units (14 by 63 per tile), not pixels.
use crate::{
    data::GameData,
    level::Position,
    sequence::{Animations, Command, Cursor, Frame, Step},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    pub left: i16,
    pub right: i16,
    pub height: i16,
    pub inset: i16,
}

impl Bounds {
    fn new(frame: Frame, x: i16, left: bool, width: usize, height: usize) -> Self {
        // The game first finds the logical width covering the sprite and
        // then truncates to horizontal movement units. Wide poses can opt
        // for an inset collision box without affecting room transitions.
        let width = (width.div_ceil(2) * 7 / 16) as i16;
        let dx = i16::from(frame.dx);
        let anchor = x + if left { -dx } else { dx };
        // Convert the draw position back to movement units relative to
        // the room edge. Signed division rounds towards zero even offscreen.
        let half = i16::from((frame.flags & 128 != 0) == left);
        let anchor = 58 + ((anchor - 58) * 2 + half) / 2;
        let start = if left { anchor } else { anchor - width };
        Self {
            left: start,
            right: start + width,
            height: height.div_ceil(2) as i16,
            inset: if frame.flags & 32 != 0 { 4 } else { 0 },
        }
    }

    pub fn hit_left(self) -> i16 {
        self.left + self.inset
    }

    pub fn hit_right(self) -> i16 {
        self.right - self.inset
    }
}

pub fn baseline(row: i8) -> i16 {
    55 + i16::from(row) * 63
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Prince,
    Guard,
    Shadow,
    Mouse,
    Skeleton,
}

#[derive(Clone, Debug)]
pub struct Actor {
    pub role: Role,
    pub room: u8,
    pub row: i8,
    pub x: i16,
    pub y: i16,
    pub left: bool,
    pub frame: u8,
    pub action: u8,
    pub vx: i16,
    pub vy: i16,
    pub sword: bool,
    pub hp: u8,
    pub max_hp: u8,
    /// F3's God mode: nothing takes the Prince's life. Never set by the
    /// original game.
    pub god: bool,
    cursor: Cursor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Sound(i16),
    /// Alert a nearby guard without playing a sound sample.
    Noise,
    Chomped(Position),
    Impaled(Position),
    StartChompers(u8, i8),
    Pursuit(bool),
    Shake(i8),
    UseItem,
    NextLevel,
    ExitMusic,
}

impl Actor {
    pub fn new(role: Role, pos: Position, left: bool, hp: u8, cursor: Cursor) -> Self {
        let row = (pos.tile / 10) as i8;
        Self {
            role,
            room: pos.room,
            row,
            x: 72 + 14 * i16::from(pos.tile % 10),
            y: baseline(row),
            left,
            frame: 0,
            action: 0,
            vx: 0,
            vy: 0,
            sword: false,
            hp,
            max_hp: hp,
            god: false,
            cursor,
        }
    }

    pub fn facing(&self) -> i16 {
        if self.left { -1 } else { 1 }
    }

    pub fn pose(&self, animations: &Animations) -> Option<Frame> {
        match self.role {
            Role::Guard | Role::Skeleton => animations.guard_frame(self.frame),
            Role::Shadow if (150..190).contains(&self.frame) => animations.guard_frame(self.frame),
            _ => animations.frame(self.frame),
        }
    }

    pub fn foot(&self, animations: &Animations) -> i16 {
        self.pose(animations)
            .map_or(self.x, |p| p.foot_x(self.x, self.left))
    }

    pub fn bounds(&self, data: &GameData, guard_bank: i16) -> Bounds {
        if let Some(frame) = self.pose(&data.animations) {
            let bank = if frame.bank == 5 { guard_bank } else { 400 };
            if let Some(sprite) = data.sprite(bank, frame.sprite) {
                return Bounds::new(frame, self.x, self.left, sprite.width, sprite.height);
            }
        }
        Bounds {
            left: self.x,
            right: self.x,
            ..Bounds::default()
        }
    }

    pub fn select(&mut self, animations: &Animations, sequence: u8) -> Result<(), String> {
        self.cursor = animations.start(sequence)?;
        Ok(())
    }

    pub fn animate(
        &mut self,
        animations: &Animations,
        floating: bool,
        events: &mut Vec<Event>,
    ) -> Result<(), String> {
        let step = self.cursor.step(animations, floating)?;
        self.apply(step, events);
        Ok(())
    }

    fn apply(&mut self, step: Step, events: &mut Vec<Event>) {
        use Command::*;
        for command in step.commands {
            match command {
                MoveX(dx) => self.x += self.facing() * i16::from(dx),
                MoveY(dy) => self.y += i16::from(dy),
                Flip => self.left = !self.left,
                Up | Down => {
                    self.row += if matches!(command, Up) { -1 } else { 1 };
                    events.push(Event::StartChompers(self.room, self.row));
                }
                Action(n) => self.action = n,
                Fall(vx, vy) => {
                    self.vx = vx.into();
                    self.vy = vy.into();
                }
                Sound(0) => events.push(Event::Noise),
                Sound(1) => events.push(Event::Sound(5023)),
                Sound(2) => events.push(Event::Sound(5008)),
                Sound(3) => events.push(Event::Sound(5018)),
                Sound(4) => events.push(Event::ExitMusic),
                Shake(delta) => events.push(Event::Shake(delta)),
                NextLevel => events.push(Event::NextLevel),
                Item(1) => events.push(Event::UseItem),
                Sound(_) | Item(_) => {}
            }
        }
        self.frame = step.frame;
    }

    /// The fall command takes effect on the same step that starts free fall.
    pub fn accelerate(&mut self, floating: bool) {
        if self.action == 4 {
            self.vy = if floating {
                (self.vy + 1).min(4)
            } else {
                (self.vy + 3).min(33)
            };
            self.x += self.facing() * self.vx;
        }
        self.y += self.vy;
        // The fall can outlast the two-step room transition lockout.
        // Vertical movement is a byte in the original actor record.
        if self.y >= 256 {
            self.y -= 256;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_animation_cue_still_alerts_the_guard() {
        let data = crate::data::fixture(&[0xf2, 0, 158]);
        let mut actor = Actor::new(
            Role::Prince,
            Position { room: 1, tile: 7 },
            true,
            3,
            data.animations.start(7).unwrap(),
        );
        let mut events = Vec::new();
        actor.animate(&data.animations, false, &mut events).unwrap();
        assert_eq!(events, [Event::Noise]);
        assert_eq!(actor.frame, 158);
    }

    #[test]
    fn mirrors_the_box_before_applying_the_pose_inset() {
        let pose = Frame {
            sprite: 1,
            bank: 2,
            dx: 4,
            dy: 0,
            sword: 0,
            flags: 32,
        };
        let left = Bounds::new(pose, 91, true, 51, 79);
        let right = Bounds::new(pose, 91, false, 51, 79);
        assert_eq!(
            left,
            Bounds {
                left: 87,
                right: 98,
                height: 40,
                inset: 4
            }
        );
        assert_eq!((right.left, right.right), (84, 95));
        assert_eq!((right.hit_left(), right.hit_right()), (88, 91));
    }

    #[test]
    fn rows_continue_across_room_boundaries() {
        assert_eq!(baseline(-1) + 189, baseline(2));
        assert_eq!(baseline(3) - 189, baseline(0));
    }
}
