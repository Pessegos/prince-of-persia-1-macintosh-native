//! Clip an actor to room geometry before the foreground is painted.
//! Shape extents use the drawing grid, whose columns start half a tile
//! before the Prince's foot positions.

use crate::{
    actor::{Actor, Bounds, Role},
    control::{floor, position},
    level::Level,
    sequence::Frame,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clip {
    pub left: i16,
    pub top: i16,
    pub right: i16,
    pub bottom: i16,
}

const PLAYFIELD: Clip = Clip {
    left: 0,
    top: 0,
    right: 640,
    bottom: 384,
};

fn column(x: i16) -> i16 {
    (x - 58).div_euclid(14)
}

// In level four the glass shows a normal reflection. After it breaks, the
// shadow emerges eight pixels further to the right, with its own palette.
pub fn mirror(clip: Clip, reflection: bool) -> Clip {
    if reflection {
        Clip {
            left: 264,
            top: 6,
            ..PLAYFIELD
        }
    } else {
        Clip {
            left: 272,
            right: 640,
            ..clip
        }
    }
}

fn row(y: i16) -> i16 {
    ((y + 60) / 63) % 4 - 1
}

/// Out-of-room objects precede the bottom row. The Mac then visits cells
/// from left to right, bottom to top, drawing ledges before their actors.
fn order(row: i16, col: i16) -> i16 {
    if (0..3).contains(&row) && (0..10).contains(&col) {
        (2 - row) * 10 + col
    } else {
        -1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Overlap {
    Ledge,
    Climb(u8),
}

/// Within one cell most objects are ordered by the height of their
/// registration point. Two guard poses and the shadow override that order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Depth {
    Ledge,
    Recovery,
    Sprite(i16),
    Fallen,
    Shadow,
}

impl Depth {
    pub fn body(role: Role, sprite: usize, y: i16) -> Self {
        match (role, sprite) {
            (Role::Shadow, _) => Self::Shadow,
            (Role::Guard | Role::Skeleton, 8) => Self::Recovery,
            (Role::Guard | Role::Skeleton, 34) => Self::Fallen,
            _ => Self::Sprite(y),
        }
    }
}

/// The fourth band is the bottom edge of the room above.
#[derive(Default)]
pub(crate) struct Overlaps(pub [[Option<Overlap>; 10]; 4]);

impl Overlaps {
    fn mark(&mut self, row: i16, col: i16, overlap: Overlap) {
        if (0..10).contains(&col) && row < 3 {
            let entry = &mut self.0[(2 - row.max(-1)) as usize][col as usize];
            if *entry != Some(Overlap::Ledge) {
                *entry = Some(overlap);
            }
        }
    }

    pub fn slab(&mut self, col: i16, y: i16) -> i16 {
        self.mark(row(y), col + 1, Overlap::Ledge);
        self.mark(row(y - 18), col + 1, Overlap::Ledge);
        order(row(y), col)
    }

    /// Return the actor's draw order and mark the ledges that can pass
    /// in front of this pose. Hanging frames have their own finger masks.
    pub fn actor(&mut self, actor: &Actor, bounds: Bounds, frame: Frame) -> i16 {
        let bottom = actor.y + i16::from(frame.dy);
        let bottom_row = row(bottom);
        let col = crate::control::column(frame.foot_x(actor.x, actor.left));
        let airborne = matches!(actor.action, 2..=4 | 6);
        let climbing = (137..=144).contains(&actor.frame);
        if airborne || climbing || (actor.action == 5 && (102..=106).contains(&actor.frame)) {
            let left = column(bounds.left) - i16::from(actor.sword && actor.left);
            let right = column(bounds.right) + i16::from(actor.sword && !actor.left);
            let head_row = row(head(bottom, bounds));
            for x in left.max(0)..=right.min(9) {
                if head_row < 0 {
                    self.mark(head_row, x, Overlap::Ledge);
                }
                let overlap = match climbing {
                    true if actor.left || x != col => continue,
                    true => Overlap::Climb(actor.frame - 117),
                    false => Overlap::Ledge,
                };
                if actor.action != 2 && bottom_row >= 0 {
                    self.mark(bottom_row, x, overlap);
                }
                if head_row >= 0 && head_row != bottom_row {
                    self.mark(head_row, x, overlap);
                }
            }
        }
        // The final pose of a fallen guard is assigned to cell 255.
        // His body stays in front as the Prince walks past.
        if actor.frame == 185 && matches!(actor.role, Role::Guard | Role::Skeleton) {
            return 255;
        }
        let shift = i16::from(airborne || (135..=148).contains(&actor.frame));
        if actor.action == 1 {
            order(bottom_row, column(bounds.left).max(0) - shift)
        } else {
            order(i16::from(actor.row), col - shift)
        }
    }
}

fn head(bottom: i16, bounds: Bounds) -> i16 {
    let top = bottom - bounds.height + 1;
    if top >= 192 { 0 } else { top }
}

pub fn clip(level: &Level, actor: &Actor, bounds: Bounds, frame: Frame, palace: bool) -> Clip {
    if (224..229).contains(&actor.frame) {
        return exit_clip(level, actor.room, palace);
    }
    let pose = Pose {
        room: actor.room,
        row: actor.row,
        bottom: actor.y + i16::from(frame.dy),
        left: actor.left,
        action: actor.action,
        frame: actor.frame,
    };
    pose.clip(level, bounds)
}

// On the last steps of the exit animation the door itself masks the Prince.
// The two versions of the doorway have different registration points.
fn exit_clip(level: &Level, room: u8, palace: bool) -> Clip {
    let Some((index, tile)) = level
        .room(room)
        .and_then(|r| r.tiles.iter().enumerate().find(|(_, t)| t.kind == 16))
    else {
        return PLAYFIELD;
    };
    let x = 64 * (index as i16 % 10) + 80;
    let y = 126 * (index as i16 / 10) + 98;
    Clip {
        right: (x + if palace { 78 } else { 74 }).min(640),
        top: (y - 2 * i16::from(tile.modifier) + 2).max(0),
        ..PLAYFIELD
    }
}

#[derive(Clone, Copy)]
struct Pose {
    room: u8,
    row: i8,
    bottom: i16,
    left: bool,
    action: u8,
    frame: u8,
}

impl Pose {
    fn clip(self, level: &Level, bounds: Bounds) -> Clip {
        let mut clip = PLAYFIELD;
        let top = head(self.bottom, bounds);
        let head_row = row(top) as i8;
        let tile = |col, row| {
            position(level, self.room, col, row)
                .and_then(|pos| level.tile(pos))
                .map_or(20, |t| t.kind)
        };
        let covered = |col| {
            let kind = tile(col, head_row);
            kind == 20 || floor(kind)
        };

        // A low ceiling only masks the upper part of the current pose.
        let left = column(bounds.left).max(0);
        let right = column(bounds.right).min(9);
        let ceiling = i16::from(self.row) * 63 + 3;
        let turn = self.action == 0 && matches!(self.frame, 79 | 81);
        if covered(left)
            && (turn || covered(right))
            && (self.row <= 0 || (ceiling < self.bottom && ceiling - 15 < top))
        {
            clip.top = (ceiling * 2).max(0);
        }

        // A tapestry occupies the right edge of its own tile. Jumping
        // through it reveals the Prince on the other side.
        let curtain = column(bounds.hit_left() - 4);
        for col in [curtain + 1, curtain] {
            if matches!(tile(col, self.row), 7 | 12) && (col != curtain || !self.through_curtain())
            {
                clip.right = (col.rem_euclid(10) + 1) * 64;
                return clip;
            }
        }

        let edge = column(bounds.hit_right());
        let kind = tile(edge, self.row);
        if (kind == 20 || (kind == 13 && !self.left))
            && matches!(tile(edge, head_row), 20 | 13)
            && let Some(pos) = position(level, self.room, edge, head_row)
            && pos.room == self.room
        {
            clip.right = i16::from(pos.tile % 10) * 64;
        }
        clip
    }

    fn through_curtain(self) -> bool {
        self.action == 3
            || matches!((self.action, self.frame), (4, 106) | (5, 107))
            || (self.left
                && (matches!(self.action, 2 | 6)
                    || (self.action == 1 && (137..=140).contains(&self.frame))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tiles: &[(usize, u8)]) -> Level {
        let mut data = [0; 2304];
        data[2112] = 1;
        for &(index, kind) in tiles {
            data[index] = kind;
        }
        Level::parse(&data).unwrap()
    }

    const POSE: Pose = Pose {
        room: 1,
        row: 1,
        bottom: 95,
        left: false,
        frame: 1,
        action: 0,
    };
    const BOUNDS: Bounds = Bounds {
        left: 86,
        right: 102,
        height: 37,
        inset: 0,
    };

    #[test]
    fn shadow_emerges_beyond_the_edge_of_the_reflection() {
        let glass = mirror(PLAYFIELD, true);
        assert_eq!((glass.left, glass.top), (264, 6));
        let shadow = mirror(
            Clip {
                right: 256,
                ..PLAYFIELD
            },
            false,
        );
        assert_eq!((shadow.left, shadow.right), (272, 640));
    }

    #[test]
    fn recovery_fall_and_shadow_override_the_normal_height_order() {
        let sword = Depth::Sprite(62);
        assert!(Depth::body(Role::Guard, 8, 118) < sword);
        assert!(Depth::body(Role::Prince, 8, 118) > sword);
        let fallen = Depth::body(Role::Guard, 34, 118);
        assert!(fallen > Depth::Sprite(120));
        assert!(Depth::body(Role::Shadow, 8, 62) > fallen);
    }

    #[test]
    fn the_prince_walks_behind_a_fallen_guard() {
        let data = crate::data::fixture(&[15]);
        let mut actor = crate::game::Game::new(&data).unwrap().player;
        let frame = actor.pose(&data.animations).unwrap();
        let mut overlaps = Overlaps::default();
        let prince = overlaps.actor(&actor, BOUNDS, frame);
        actor.role = Role::Guard;
        actor.frame = 185;
        assert!(overlaps.actor(&actor, BOUNDS, frame) > prince);
    }

    #[test]
    fn a_rightward_climb_draws_the_hand_mask_after_the_prince() {
        let data = crate::data::fixture(&[15]);
        let mut actor = crate::game::Game::new(&data).unwrap().player;
        actor.frame = 139;
        actor.action = 6;
        actor.row = 1;
        actor.left = false;
        actor.x = 95;
        actor.y = 95;
        let frame = actor.pose(&data.animations).unwrap();
        let mut overlaps = Overlaps::default();
        assert_eq!(overlaps.actor(&actor, BOUNDS, frame), 11);
        assert_eq!(overlaps.0[1][2], Some(Overlap::Climb(22)));
        assert_eq!(overlaps.0[2][2], Some(Overlap::Climb(22)));
        assert_eq!(overlaps.0[2][3], None);
        actor.left = true;
        let mut overlaps = Overlaps::default();
        overlaps.actor(&actor, BOUNDS, frame);
        assert_eq!(overlaps.0[1][2], None);
    }

    #[test]
    fn ceiling_masks_both_shoulders_but_an_open_edge_allows_a_climb() {
        let ledge = fixture(&[(2, 1)]);
        assert_eq!(POSE.clip(&ledge, BOUNDS).top, 0);
        let ceiling = fixture(&[(2, 1), (3, 20)]);
        assert_eq!(POSE.clip(&ceiling, BOUNDS).top, 132);
    }

    #[test]
    fn tapestry_reveals_a_jump_through_it() {
        let level = fixture(&[(11, 7)]);
        assert_eq!(POSE.clip(&level, BOUNDS).right, 128);
        let jumping = Pose { action: 3, ..POSE };
        assert_eq!(jumping.clip(&level, BOUNDS).right, 640);
    }

    #[test]
    fn wall_checks_honour_the_poses_horizontal_inset() {
        let level = fixture(&[(3, 20), (13, 20)]);
        assert_eq!(POSE.clip(&level, BOUNDS).right, 192);
        assert_eq!(POSE.clip(&level, Bounds { inset: 4, ..BOUNDS }).right, 640);
    }

    #[test]
    fn an_open_exit_masks_the_climb_at_its_lintel() {
        let mut level = fixture(&[(12, 16)]);
        level
            .tile_mut(crate::level::Position { room: 1, tile: 12 })
            .unwrap()
            .modifier = 43;
        assert_eq!(
            exit_clip(&level, 1, false),
            Clip {
                top: 140,
                right: 282,
                ..PLAYFIELD
            }
        );
        assert_eq!(exit_clip(&level, 1, true).right, 286);
    }
}
