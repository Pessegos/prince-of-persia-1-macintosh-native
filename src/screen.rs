//! A 640 by 400 indexed display, independent of the window and refresh rate.
use crate::{
    actor::{Actor, Role},
    control::column,
    data::{GameData, guard_bank, palace},
    game::Game,
    graphics::{Palette, Sprite, TRANSPARENT},
    occlusion::{self, Clip, Depth, Overlaps},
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

// The Mac temporarily substitutes these indices for the thirteen colours
// of the Prince's costume when blitting the shadow. Scenery and weapons
// retain their original colours even where they meet the silhouette.
const SHADOW: [u8; 13] = [5, 6, 7, 23, 24, 25, 16, 17, 3, 4, 5, 18, 19];

fn visible_health(actor: &Actor, level: u8, blink: bool) -> u8 {
    match actor.role {
        Role::Mouse | Role::Skeleton => 0,
        Role::Shadow if level != 12 => 0,
        _ if actor.hp == 1 && blink && level != 15 => 0,
        _ => actor.hp,
    }
}

struct ActorLayer<'a> {
    order: (i16, Depth),
    sprite: &'a Sprite,
    x: i16,
    y: i16,
    mirror: bool,
    clip: Clip,
    shadow: bool,
}

fn sort_layers(layers: &mut [Option<ActorLayer<'_>>]) {
    // The Mac gathers each cell's objects from last to first. Sort
    // blades independently of bodies, preserving that order for ties.
    layers.reverse();
    layers.sort_by_key(|layer| layer.as_ref().map(|l| l.order));
}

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
        self.paint(sprite, x, y, mirror, clip, false);
    }

    fn paint(&mut self, sprite: &Sprite, x: i16, y: i16, mirror: bool, clip: Clip, shadow: bool) {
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
                    *pixel = if shadow && (90..=102).contains(&colour) {
                        SHADOW[usize::from(colour - 90)]
                    } else {
                        colour
                    };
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

    fn actor_layers<'a>(
        data: &'a GameData,
        game: &Game,
        actor: &Actor,
        reflection: bool,
        overlaps: &mut Overlaps,
    ) -> [Option<ActorLayer<'a>>; 2] {
        let Some(pose) = actor.pose(&data.animations) else {
            return [None, None];
        };
        let guard = guard_bank(game.number);
        let bounds = actor.bounds(data, guard);
        let cell = overlaps.actor(actor, bounds, pose);
        let mut clip = occlusion::clip(&game.level, actor, bounds, pose, palace(game.number));
        if game.number == 4 && actor.room == 4 && actor.role == Role::Shadow {
            clip = occlusion::mirror(clip, reflection);
        }
        let (x, y) = pose.anchor(actor.x, actor.y, actor.left);
        let bank = if pose.bank == 5 { guard } else { 400 };
        let shadow = (actor.role == Role::Shadow && !reflection)
            || (actor.role == Role::Prince && game.story.merging());
        let body = data.sprite(bank, pose.sprite).map(|sprite| ActorLayer {
            order: (cell, Depth::body(actor.role, pose.sprite, y)),
            sprite,
            x,
            y,
            mirror: !actor.left,
            clip,
            shadow,
        });
        // A living guard holds the sword even in his idle pose.
        let sword = if !reflection
            && (actor.sword
                || (229..238).contains(&actor.frame)
                || (actor.role == Role::Guard && actor.hp != 0))
            && let Some((slot, dx, dy)) = data.animations.sword(pose)
        {
            data.sprite(700, slot).map(|sprite| ActorLayer {
                order: (cell, Depth::Sprite(y + dy)),
                sprite,
                x: x + dx * actor.facing(),
                y: y + dy,
                mirror: !actor.left,
                clip,
                shadow: false,
            })
        } else {
            None
        };
        [body, sword]
    }

    fn impact(&mut self, data: &GameData, game: &Game, actor: &Actor) {
        if actor.frame == 178 {
            return;
        }
        let Some(pose) = actor.pose(&data.animations) else {
            return;
        };
        let prince = actor.role == Role::Prince;
        let (bank, slot) = if prince {
            (400, 219)
        } else {
            (guard_bank(game.number), 2)
        };
        let Some(sprite) = data.sprite(bank, slot) else {
            return;
        };
        let (dx, dy) = match actor.frame {
            185 | 106..=110 => (5, 4),
            177 => (-5, 0),
            _ if prince => (5, -15),
            _ => (5, -11),
        };
        // Apply the offset before conversion to the eight-sevenths grid.
        let half = i16::from((pose.flags & 128 != 0) == actor.left);
        let x = 2 * (actor.x - 58) + half + actor.facing() * (2 * i16::from(pose.dx) + dx);
        let y = actor.y + i16::from(pose.dy) + dy;
        self.blit(sprite, x * 8 / 7 * 2, y * 2, !actor.left, VIEW);
    }

    fn health(&mut self, data: &GameData, game: &Game, enemy: Option<&Actor>) {
        let blink = game.clock.within_minute().is_multiple_of(2);
        let player = &game.player;
        let hp = visible_health(player, game.number, blink);
        for i in 0..player.max_hp {
            let slot = if i < hp { 217 } else { 218 };
            if let Some(icon) = data.sprite(400, slot) {
                self.blit(icon, 8 + 16 * i16::from(i), 396, false, FULL);
            }
        }
        if let Some(foe) = enemy
            && let Some(icon) = data.sprite(guard_bank(game.number), 1)
        {
            for i in 0..visible_health(foe, game.number, blink) {
                self.blit(icon, 616 - 16 * i16::from(i), 396, false, FULL);
            }
        }
    }

    pub fn render(&mut self, data: &GameData, game: &Game) {
        self.render_scene(data, game, |_| {});
    }

    pub(crate) fn render_scene(
        &mut self,
        data: &GameData,
        game: &Game,
        backdrop: impl FnOnce(&mut Self),
    ) {
        self.draw_scene(data, game, backdrop, false);
    }

    /// The scenery of the Prince's room and the guard waiting there, for
    /// the development map. No Prince, story actors or status line.
    pub(crate) fn render_overview(&mut self, data: &GameData, game: &Game) {
        self.draw_scene(data, game, |_| {}, true);
    }

    fn draw_scene(
        &mut self,
        data: &GameData,
        game: &Game,
        backdrop: impl FnOnce(&mut Self),
        overview: bool,
    ) {
        let foe = game.combat.foe();
        let variant = game.combat.colour();
        let player = &game.player;
        let room = if player.room == 0 {
            game.environment.visible_room()
        } else {
            player.room
        };
        let foe = foe.filter(|a| a.room == room);
        self.palette = *foe
            .and_then(|_| data.guard_colours.get(variant as usize))
            .unwrap_or(&data.palette);
        if data.level_colours {
            crate::graphics::level_colours(game.number, &mut self.palette);
        }
        self.pixels[..384 * WIDTH].fill(2);
        self.pixels[384 * WIDTH..].fill(1);
        let col = column(player.foot(&data.animations));
        let tile = (player.room != 0 && !overview).then_some((player.row, col));
        let shadow = game.story.shadow().filter(|a| a.room == room && !overview);
        let enemy = foe.or(shadow);
        let mut overlaps = Overlaps::default();
        let story = |actor| if overview { None } else { actor };
        let mut actors = [
            (story(Some(player)), false),
            (enemy, false),
            (story(game.story.mouse()), false),
            (story(game.story.reflection()), true),
        ]
        .map(|(actor, reflection)| match actor {
            Some(actor) if actor.room == room => {
                Self::actor_layers(data, game, actor, reflection, &mut overlaps)
            }
            _ => [None, None],
        });
        let actors = actors.as_flattened_mut();
        sort_layers(actors);
        let list = scenery::player_room(
            &game.level,
            room,
            palace(game.number),
            &game.environment,
            tile,
            overlaps,
        );
        self.layer(data, &list.back_fills, &list.back);
        backdrop(self);
        let mut middle = list.middle.into_iter().peekable();
        for layer in actors.iter().flatten() {
            while let Some((_, draw)) = middle.next_if(|&(order, _)| order <= layer.order) {
                self.layer(data, &[], &[draw]);
            }
            self.paint(
                layer.sprite,
                layer.x,
                layer.y,
                layer.mirror,
                layer.clip,
                layer.shadow,
            );
        }
        // The mirror leaves the Prince with one heart without drawing a
        // wound over the leap. The shadow carries off his old health.
        let split = game.number == 4 && shadow.is_some() && (39..=43).contains(&player.frame);
        if game.player_hurt && !split && !overview {
            self.impact(data, game, player);
        }
        if game.guard_hurt
            && let Some(actor) = enemy
        {
            self.impact(data, game, actor);
        }
        for (_, draw) in middle {
            self.layer(data, &[], &[draw]);
        }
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
        if overview {
            return;
        }
        // The shadow's hearts appear on entering the room, before it drops
        // into view. Its sprite and collision bounds still need an active pose.
        self.health(data, game, foe.or_else(|| game.story.shadow_meter()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_blades_sort_separately_from_their_owners() {
        let sprite = Sprite {
            width: 1,
            height: 1,
            x: 0,
            y: 0,
            pixels: vec![1],
        };
        let layer = |x, y| {
            Some(ActorLayer {
                order: (7, Depth::Sprite(y)),
                sprite: &sprite,
                x,
                y,
                mirror: false,
                clip: VIEW,
                shadow: false,
            })
        };
        let mut layers = [layer(1, 114), layer(2, 72), layer(3, 110), layer(4, 62)];
        sort_layers(&mut layers);
        assert_eq!(layers.map(|layer| layer.unwrap().x), [4, 2, 3, 1]);
        let mut tied = [layer(1, 110), layer(2, 110)];
        sort_layers(&mut tied);
        assert_eq!(tied.map(|layer| layer.unwrap().x), [2, 1]);
    }

    #[test]
    fn shadow_only_replaces_the_costume_colours() {
        let mut screen = Screen::new([[0; 3]; 256]);
        let sprite = Sprite {
            width: 5,
            height: 1,
            x: 0,
            y: 0,
            pixels: vec![89, 90, TRANSPARENT, 102, 103],
        };
        screen.paint(&sprite, 5, 0, true, VIEW, true);
        assert_eq!(&screen.pixels[..5], &[103, 19, 1, 5, 89]);
        screen.blit(&sprite, 0, 0, false, VIEW);
        assert_eq!(&screen.pixels[..5], &[89, 90, 1, 102, 103]);
    }

    #[test]
    fn the_last_heart_blinks_and_only_the_duelling_shadow_has_a_meter() {
        let mut actor = Game::new(&crate::data::fixture(&[15])).unwrap().player;
        actor.hp = 1;
        assert_eq!(visible_health(&actor, 4, true), 0);
        assert_eq!(visible_health(&actor, 4, false), 1);
        assert_eq!(visible_health(&actor, 15, true), 1);
        actor.role = Role::Shadow;
        assert_eq!(visible_health(&actor, 4, false), 0);
        assert_eq!(visible_health(&actor, 12, false), 1);
        actor.role = Role::Guard;
        actor.hp = 0;
        assert_eq!(visible_health(&actor, 4, false), 0);
        actor.hp = 3;
        assert_eq!(visible_health(&actor, 4, true), 3);
    }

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
