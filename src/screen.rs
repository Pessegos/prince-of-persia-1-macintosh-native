//! A 640 by 400 indexed display, independent of the window and refresh rate.
use crate::{
    actor::{Actor, Role},
    control::column,
    data::{GameData, guard_bank, palace},
    game::Game,
    graphics::{Palette, Sprite, TRANSPARENT},
    occlusion::{self, Clip},
    scenery::{self, Draw, Fill},
};

pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 400;
pub const VIEW: Clip = Clip {
    left: 0,
    top: 0,
    right: 640,
    bottom: 384,
};
pub const FULL: Clip = Clip {
    bottom: 400,
    ..VIEW
};

pub struct Screen {
    pub pixels: Vec<u8>,
    pub palette: Palette,
}

impl Screen {
    pub fn new(palette: Palette) -> Self {
        Self {
            pixels: vec![1; WIDTH * HEIGHT],
            palette,
        }
    }

    pub fn rgb(&self, out: &mut [u8]) {
        for (pixel, index) in out.as_chunks_mut::<3>().0.iter_mut().zip(&self.pixels) {
            *pixel = self.palette[*index as usize];
        }
    }

    /// The anchor is the registration point, not the top left of the shape.
    pub fn blit(&mut self, sprite: &Sprite, x: i16, y: i16, mirror: bool, clip: Clip) {
        let w = sprite.width as i32;
        let h = sprite.height as i32;
        let x = i32::from(x)
            + if mirror {
                i32::from(sprite.x) - w
            } else {
                -i32::from(sprite.x)
            };
        let y = i32::from(y) - i32::from(sprite.y);
        let x0 = x.max(i32::from(clip.left)).max(0);
        let x1 = (x + w).min(i32::from(clip.right)).min(WIDTH as i32);
        let y0 = y.max(i32::from(clip.top)).max(0);
        let y1 = (y + h).min(i32::from(clip.bottom)).min(HEIGHT as i32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        for row in y0..y1 {
            let from = (row - y) as usize * sprite.width;
            let source = &sprite.pixels[from..from + sprite.width];
            let line = row as usize * WIDTH;
            let dest = &mut self.pixels[line + x0 as usize..line + x1 as usize];
            let offset = (x0 - x) as usize;
            for (i, pixel) in dest.iter_mut().enumerate() {
                let col = if mirror {
                    sprite.width - 1 - offset - i
                } else {
                    offset + i
                };
                let colour = source[col];
                if colour != TRANSPARENT {
                    *pixel = colour;
                }
            }
        }
    }

    pub fn fill(&mut self, rect: Fill, clip: Clip) {
        let x0 = rect.x.max(clip.left).max(0);
        let x1 = rect
            .x
            .saturating_add(rect.width)
            .min(clip.right)
            .min(WIDTH as i16);
        let y0 = rect.y.max(clip.top).max(0);
        let y1 = rect
            .y
            .saturating_add(rect.height)
            .min(clip.bottom)
            .min(HEIGHT as i16);
        if x1 <= x0 {
            return;
        }
        for row in y0..y1 {
            let line = row as usize * WIDTH;
            self.pixels[line + x0 as usize..line + x1 as usize].fill(rect.colour);
        }
    }

    fn layer(&mut self, data: &GameData, fills: &[Fill], draws: &[Draw]) {
        for &rect in fills {
            self.fill(rect, VIEW);
        }
        for draw in draws {
            let mut clip = VIEW;
            clip.top = draw.clip_top;
            if draw.clip_right != 0 {
                clip.right = draw.clip_right;
            }
            if let Some(sprite) = data.sprite(draw.bank, draw.slot) {
                self.blit(sprite, draw.x, draw.y, false, clip);
            }
        }
    }

    fn draw_actor(&mut self, data: &GameData, game: &Game, actor: &Actor) {
        let Some(pose) = actor.pose(&data.animations) else {
            return;
        };
        let guard = guard_bank(game.number);
        let bounds = actor.bounds(data, guard);
        let clip = occlusion::clip(&game.level, actor, bounds, pose, palace(game.number));
        let (x, y) = pose.anchor(actor.x, actor.y, actor.left);
        let bank = if pose.bank == 5 { guard } else { 400 };
        if let Some(sprite) = data.sprite(bank, pose.sprite) {
            self.blit(sprite, x, y, !actor.left, clip);
        }
        if (actor.sword
            || (229..238).contains(&actor.frame)
            || (actor.role == Role::Shadow && actor.hp != 0))
            && let Some((slot, dx, dy)) = data.animations.sword(pose)
            && let Some(sword) = data.sprite(700, slot)
        {
            self.blit(sword, x + dx * actor.facing(), y + dy, !actor.left, clip);
        }
    }

    fn health(&mut self, data: &GameData, game: &Game, enemy: Option<&Actor>) {
        for i in 0..game.player.max_hp {
            let slot = if i < game.player.hp { 217 } else { 218 };
            if let Some(icon) = data.sprite(400, slot) {
                self.blit(icon, 8 + 16 * i16::from(i), 396, false, FULL);
            }
        }
        if let Some(foe) = enemy
            && foe.role == Role::Guard
            && let Some(icon) = data.sprite(guard_bank(game.number), 1)
        {
            for i in 0..foe.hp {
                self.blit(icon, 616 - 16 * i16::from(i), 396, false, FULL);
            }
        }
    }

    pub fn render(&mut self, data: &GameData, game: &Game) {
        let foe = game.combat.foe();
        let variant = game.combat.colour();
        let player = &game.player;
        let foe = foe.filter(|a| a.room == player.room);
        self.palette = *foe
            .and_then(|_| data.guard_colours.get(variant as usize))
            .unwrap_or(&data.palette);
        self.pixels[..384 * WIDTH].fill(2);
        self.pixels[384 * WIDTH..].fill(1);
        let col = column(player.foot(&data.animations));
        let tile = ((0..10).contains(&col) && (0..3).contains(&player.row))
            .then(|| player.row as u8 * 10 + col as u8);
        let list = scenery::player_room(
            &game.level,
            player.room,
            palace(game.number),
            &game.environment,
            tile,
        );
        self.layer(data, &list.back_fills, &list.back);
        for actor in [
            game.story.reflection(),
            game.story.mouse(),
            game.story.shadow(),
        ]
        .into_iter()
        .flatten()
        {
            if actor.room == player.room {
                self.draw_actor(data, game, actor);
            }
        }
        if let Some(foe) = foe {
            self.draw_actor(data, game, foe);
        }
        self.draw_actor(data, game, player);
        self.layer(data, &list.front_fills, &list.front);
        if game.flipped {
            let (top, bottom) = self.pixels[..384 * WIDTH].split_at_mut(192 * WIDTH);
            for (a, b) in top
                .as_chunks_mut::<WIDTH>()
                .0
                .iter_mut()
                .zip(bottom.as_chunks_mut::<WIDTH>().0.iter_mut().rev())
            {
                a.swap_with_slice(b);
            }
        }
        self.health(data, game, foe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clips_both_facings_and_preserves_masked_pixels() {
        let mut screen = Screen::new([[0; 3]; 256]);
        let sprite = Sprite {
            width: 4,
            height: 2,
            x: 1,
            y: 1,
            pixels: vec![0, 0, 0, 0, 3, TRANSPARENT, 4, 5],
        };
        screen.blit(&sprite, 0, 0, false, VIEW);
        assert_eq!(&screen.pixels[..4], &[1, 4, 5, 1]);
        screen.blit(&sprite, 3, 0, true, Clip { left: 1, ..VIEW });
        assert_eq!(&screen.pixels[..4], &[1, 4, 5, 3]);
        screen.blit(&sprite, 640, 384, false, VIEW);
        assert_eq!(screen.pixels[384 * WIDTH - 1], 0);
        assert_eq!(screen.pixels[384 * WIDTH], 1);
    }
    #[test]
    fn status_area_is_separate_from_the_playfield() {
        let mut screen = Screen::new([[0; 3]; 256]);
        screen.fill(
            Fill {
                x: -2,
                y: 382,
                width: 8,
                height: 5,
                colour: 44,
            },
            VIEW,
        );
        assert_eq!(screen.pixels[383 * WIDTH + 5], 44);
        assert_eq!(screen.pixels[383 * WIDTH + 6], 1);
        assert_eq!(screen.pixels[384 * WIDTH], 1);
    }
}
