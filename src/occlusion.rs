//! Clip an actor to room geometry before the foreground is painted.
//! Shape extents use the drawing grid, whose columns start half a tile
//! before the Prince's foot positions.

use crate::{
    actor::{Actor, Bounds},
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
        let mut top = self.bottom - bounds.height + 1;
        if top >= 192 {
            top = 0;
        }
        let head_row = (((top + 60) / 63) % 4 - 1) as i8;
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
