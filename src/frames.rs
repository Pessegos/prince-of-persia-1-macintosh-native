//! Menu colours and frames made from the player's Macintosh scenery.
use crate::{
    scene::Sheet,
    ui::{Canvas, PANEL, ROW, ROW_EDGE_SOFT, Rect, Rgb, SELECTED},
};
use pop1mac::{
    data::{GameData, palace},
    graphics::{self, Palette, Sprite},
    screen::WIDTH,
    session::{Mode, Session},
};
use std::cell::RefCell;

#[path = "frames/surface.rs"]
mod surface;
#[path = "frames/trim.rs"]
mod trim;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Setting {
    Dungeon(u8),
    Palace,
}

impl Setting {
    fn level(number: u8, dos: bool) -> Self {
        if palace(number) {
            return Self::Palace;
        }
        // Only the dungeon stone changes with Level colours.
        Self::Dungeon(if dos {
            match number {
                3 | 7 => 3,
                8 | 9 => 8,
                12 | 13 => 12,
                _ => 1,
            }
        } else {
            1
        })
    }

    fn scene(mode: Mode, number: u8, dos: bool) -> Self {
        match mode {
            Mode::Cinema(_) | Mode::EnterName => Self::Palace,
            Mode::Demo => Self::Dungeon(1),
            Mode::Playing => Self::level(number, dos),
        }
    }

    // Panel, ordinary row, selected row, divider.
    fn colours(self) -> [Rgb; 4] {
        let tones: [u32; 4] = match self {
            Self::Palace => [0x06102a, 0x112450, 0x831f26, 0x24427a],
            Self::Dungeon(3) => [0x04180f, 0x0f3021, 0x325335, 0x224532],
            Self::Dungeon(8) => [0x141607, 0x292d17, 0x454c2d, 0x393e20],
            Self::Dungeon(12) => [0x211404, 0x3b240e, 0x614123, 0x4d351e],
            Self::Dungeon(_) => [0x031820, 0x092e36, 0x18505a, 0x1e444b],
        };
        tones.map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8])
    }
}

/// The map keeps its own controls and its rooms' original colours.
pub fn backdrop(level: u8, dos: bool) -> Rgb {
    Setting::level(level, dos).colours()[0]
}

/// Keep one setting at a time. A level change or a change to Level colours
/// can replace it while the menu is still open.
#[derive(Default)]
pub struct Frames(Option<(Setting, Option<Theme>)>);

impl Frames {
    pub fn for_session(&mut self, data: &GameData, session: &Session) -> Option<&Theme> {
        let setting = Setting::scene(session.mode, session.game.number, data.level_colours);
        if self.0.as_ref().is_none_or(|(last, _)| *last != setting) {
            self.0 = Some((setting, Theme::load(data, setting)));
        }
        self.0.as_ref()?.1.as_ref()
    }
}

// Ignore missing or undersized art. The plain panel still works with a
// partial set of resources or with synthetic data.
fn sprite(data: &GameData, bank: i16, slot: usize, w: usize, h: usize) -> Option<&Sprite> {
    let s = data.sprite(bank, slot)?;
    (s.width >= w && s.height >= h && s.pixels.len() >= s.width.checked_mul(s.height)?).then_some(s)
}

pub struct Theme {
    palette: Palette,
    trim: trim::Trim,
    surface: surface::Surface,
    divider: Rgb,
    panels: RefCell<Vec<Panel>>,
}

struct Panel {
    rect: Rect,
    bounds: Rect,
    rows: Vec<(i32, i32, Vec<u8>)>,
}

impl Theme {
    fn load(data: &GameData, setting: Setting) -> Option<Self> {
        // Use the original colours even during a fade, flash or palette cycle.
        let mut palette = data.palette;
        if let Setting::Dungeon(level) = setting {
            graphics::level_colours(level, &mut palette);
        }
        Some(Self {
            trim: trim::Trim::load(data, setting)?,
            surface: surface::Surface::load(data, setting, &palette)?,
            palette,
            divider: setting.colours()[3],
            panels: RefCell::new(Vec::new()),
        })
    }

    pub fn fill(&self, colour: Rgb) -> Option<surface::Fill<'_>> {
        let role = match colour {
            PANEL => 0,
            ROW => 1,
            SELECTED => 2,
            _ => return None,
        };
        Some(self.surface.fill(role))
    }

    pub fn edge(&self, colour: Rgb) -> Rgb {
        if colour == ROW_EDGE_SOFT {
            self.divider
        } else {
            colour
        }
    }

    pub fn panel(&self, canvas: &mut Canvas, rect: Rect) -> Rect {
        let mut panels = self.panels.borrow_mut();
        if let Some(i) = panels.iter().position(|p| p.rect == rect) {
            panels.swap(0, i);
        } else {
            // The page and a dialog over it can alternate on every redraw.
            panels.truncate(1);
            panels.insert(0, self.build(canvas, rect));
        }
        for (x, y, row) in &panels[0].rows {
            canvas.panel_row(*x, *y, row);
        }
        panels[0].bounds
    }

    fn build(&self, canvas: &Canvas, rect: Rect) -> Panel {
        let mut sheet = Sheet::default();
        let width = WIDTH as i32 + canvas.spread();
        sheet.clear(width as usize);
        let mut c = Canvas::over(&mut sheet, 0, width, canvas.font, canvas.title);
        c.theme = Some(self);
        c.fill(rect, PANEL);
        self.trim.draw(&mut c, &self.palette, rect);
        // Keep only painted runs. The room must show through around the
        // skulls and above the arch, also on the wide, transparent pages.
        let mut rows = Vec::new();
        let mut bounds = rect;
        for (y, line) in sheet.cover.chunks_exact(sheet.units).enumerate() {
            let mut x = 0;
            while x < line.len() {
                if line[x] == 0 {
                    x += 1;
                    continue;
                }
                let from = x;
                while x < line.len() && line[x] != 0 {
                    x += 1;
                }
                let base = y * sheet.units;
                let rgb = &sheet.rgb[(base + from) * 3..(base + x) * 3];
                bounds.left = bounds.left.min(from as i32);
                bounds.right = bounds.right.max(x as i32 - 1);
                bounds.top = bounds.top.min(y as i32);
                bounds.bottom = bounds.bottom.max(y as i32);
                rows.push((from as i32, y as i32, rgb.to_vec()));
            }
        }
        Panel { rect, bounds, rows }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use Setting::{Dungeon, Palace};
    use pop1mac::cinema::Scene;

    #[test]
    fn only_dungeon_stone_follows_level_colours() {
        for (number, dos_stone) in [
            (0, 1),
            (1, 1),
            (2, 1),
            (3, 3),
            (7, 3),
            (8, 8),
            (9, 8),
            (12, 12),
            (13, 12),
            (15, 1),
        ] {
            assert_eq!(Setting::level(number, false), Dungeon(1));
            assert_eq!(Setting::level(number, true), Dungeon(dos_stone));
            assert_eq!(backdrop(number, true), Dungeon(dos_stone).colours()[0]);
        }
        for number in [4, 5, 6, 10, 11, 14] {
            assert_eq!(Setting::level(number, true), Palace);
            assert_eq!(Setting::level(number, false), Palace);
        }
    }

    #[test]
    fn scenes_ignore_the_last_room() {
        for scene in [
            Scene::Opening,
            Scene::Interlude {
                level: 12,
                minutes: 5,
            },
            Scene::TimeUp,
            Scene::Victory,
        ] {
            assert_eq!(Setting::scene(Mode::Cinema(scene), 12, true), Palace);
        }
        assert_eq!(Setting::scene(Mode::EnterName, 12, true), Palace);
        assert_eq!(Setting::scene(Mode::Demo, 5, true), Dungeon(1));
    }

    #[test]
    fn compact_lintels_reach_under_both_skulls_and_leave_the_strip_free() {
        let font = pop1mac::lettering::ours();
        let blank = Sprite {
            width: 70,
            height: 33,
            pixels: vec![graphics::TRANSPARENT; 70 * 33],
            x: 0,
            y: 0,
        };
        let trim = trim::Trim::Dungeon {
            post: blank.clone(),
            left: blank.clone(),
            right: blank,
        };
        for (width, panel, left, right) in [
            (640, Rect::centred(560, 376), 33, 607),
            (711, Rect::new(16, 8, 694, 375), 15, 695),
        ] {
            let mut sheet = Sheet::default();
            sheet.clear(width);
            let mut canvas = Canvas::over(&mut sheet, 0, width as i32, &font, &font);
            trim.draw(&mut canvas, &[[0; 3]; 256], panel);
            for row in sheet.cover.chunks_exact(width).take(12) {
                assert!(row[left..=right].iter().all(|v| *v == 255));
            }
            assert!(sheet.cover[width * 384..].iter().all(|v| *v == 0));
        }
    }
}
