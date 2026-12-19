//! Decoded resources shared by the renderer and all playthroughs.

use crate::{
    assets::Assets,
    audio::{self, Sound},
    font::Font,
    graphics::{self, Palette, Sprite},
    level::Level,
    music::Music,
    sequence::Animations,
};
use std::collections::BTreeMap;

pub fn palace(number: u8) -> bool {
    matches!(number, 4..=6 | 10 | 11 | 14)
}

pub fn guard_bank(number: u8) -> i16 {
    match number {
        3 => 2750,
        6 => 3750,
        12 => 4750,
        13 => 5750,
        14 | 15 => 0,
        _ => 1750,
    }
}

/// The dungeon exit door's panel shares two stone colours. Unused entries
/// keep copies, so the DOS level colours leave the panel as it is.
const PANEL: [(usize, usize); 2] = [(43, 250), (44, 251)];

fn keep_panel(bank: &mut [Option<Sprite>]) {
    if let Some(Some(panel)) = bank.get_mut(33) {
        for pixel in &mut panel.pixels {
            if let Some((_, spare)) = PANEL
                .iter()
                .find(|(stone, _)| *stone == usize::from(*pixel))
            {
                *pixel = *spare as u8;
            }
        }
    }
}

/// The torches, swords, flasks and the bubbles over the flasks.
const ITEMS: i16 = 150;
/// The plain and the tall flask, for the dungeon and then for the palace.
const FLASKS: std::ops::RangeInclusive<usize> = 12..=15;
const BUBBLES: std::ops::RangeInclusive<usize> = 16..=33;
/// The Mac stands its flasks eight pixels below the Prince's soles. In the
/// second game the gap is three, at the same scale.
const FLASK_RISE: i16 = 5;

/// Flasks about as large beside the Prince as in the second game, standing
/// where his feet do. They fill the same slots and are drawn at the same
/// points, so only their shapes and registration points differ.
fn small_potions(bank: &[Option<Sprite>], palette: &Palette) -> BTreeMap<usize, Sprite> {
    let shape = |slot: usize| Some((slot, bank.get(slot)?.as_ref()?));
    let mut shapes = BTreeMap::new();
    let mut drop = 0;
    for (slot, flask) in FLASKS.filter_map(shape) {
        let mut small = flask.reduced(palette);
        let shorter = (flask.height - small.height) as i16;
        small.x -= ((flask.width - small.width) / 2) as i16;
        small.y -= shorter - FLASK_RISE;
        // Only the plain flask bubbles.
        if slot == *FLASKS.start() {
            drop = shorter - FLASK_RISE;
        }
        shapes.insert(slot, small);
    }
    for (slot, bubbles) in BUBBLES.filter_map(shape) {
        let mut bubbles = bubbles.clone();
        bubbles.y -= drop;
        shapes.insert(slot, bubbles);
    }
    shapes
}

pub struct GameData {
    pub levels: Vec<Level>,
    pub animations: Animations,
    pub palette: Palette,
    pub(crate) palette_low: Palette,
    pub guard_colours: Vec<Palette>,
    pub sounds: BTreeMap<i16, Sound>,
    pub music: Music,
    pub font: Font,
    /// Recolour the dungeon of some levels as DOS 1.3 and 1.4 do.
    pub level_colours: bool,
    /// Draw the flasks at the second game's scale instead of the Mac's.
    pub small_potions: bool,
    potions: BTreeMap<usize, Sprite>,
    banks: BTreeMap<i16, Vec<Option<Sprite>>>,
}

impl GameData {
    pub fn decode(assets: &Assets<'_>) -> Result<Self, String> {
        let app = &assets.app;
        let color = &assets.color;
        let mut banks = BTreeMap::new();
        let mut sounds = BTreeMap::new();
        let mut levels = Vec::new();
        for id in 0..=15 {
            levels.push(Level::parse(app.get(b"LEVL", id)?)?);
        }
        let animations = Animations::parse(app.get(b"DATA", 0)?, app.get(b"ZERO", 0)?)?;
        let (mut palette, mut palette_low) = graphics::palette_bytes(app.get(b"clut", 2000)?)?;
        for (stone, spare) in PANEL {
            palette[spare] = palette[stone];
            palette_low[spare] = palette_low[stone];
        }
        let mut guard_colours = Vec::new();
        for id in 3000..3007 {
            let mut colours = palette;
            let table = graphics::palette(app.get(b"clut", id)?)?;
            colours[105..118].copy_from_slice(&table[..13]);
            guard_colours.push(colours);
        }
        for (kind, id) in color.resources.keys() {
            if kind == b"SHPD" {
                let mut bank = graphics::decode_bank(
                    color.data,
                    color.get(kind, *id)?,
                    color.get(b"SHPT", *id)?,
                )?;
                if *id == 1200 {
                    keep_panel(&mut bank);
                }
                banks.insert(*id, bank);
            }
        }
        let potions = banks
            .get(&ITEMS)
            .map(|bank| small_potions(bank, &palette))
            .unwrap_or_default();
        for ((kind, id), bytes) in &app.resources {
            if kind == b"snd " || kind == b"csnd" {
                sounds.insert(*id, audio::decode(*kind, bytes)?);
            }
        }
        Ok(Self {
            levels,
            animations,
            palette,
            palette_low,
            guard_colours,
            sounds,
            music: Music::decode(&app.resources)?,
            font: Font::decode(app.get(b"FONT", 25616)?)?,
            level_colours: false,
            small_potions: false,
            potions,
            banks,
        })
    }

    pub fn sprite(&self, bank: i16, slot: usize) -> Option<&Sprite> {
        if self.small_potions
            && bank == ITEMS
            && let Some(sprite) = self.potions.get(&slot)
        {
            return Some(sprite);
        }
        self.banks.get(&bank)?.get(slot)?.as_ref()
    }

    pub fn sprite_count(&self) -> usize {
        self.banks.values().flatten().flatten().count()
    }
}

#[cfg(test)]
pub(crate) fn fixture(script: &[u8]) -> GameData {
    let mut bytes = vec![0; 2304];
    bytes[10..30].fill(1);
    bytes[2112..2115].copy_from_slice(&[1, 4, 255]);
    bytes[2136..2160].fill(30);
    let level = Level::parse(&bytes).unwrap();

    // Entrance, recoil and fall sequences use the same synthetic script.
    let mut globals = vec![0; 0x69e8];
    let end = globals.len();
    for sequence in [5, 7, 22, 51, 65, 81, 85, 88] {
        globals[end - 0x74 + sequence] = 1;
    }
    globals[end - 0x318..end - 0x314].copy_from_slice(&(-0x800_i32).to_be_bytes());
    globals[end - 0x800..end - 0x800 + script.len()].copy_from_slice(script);
    let counts = vec![
        0;
        2 * globals
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|w| **w == [0, 0])
            .count()
    ];
    GameData {
        levels: vec![level; 2],
        animations: Animations::parse(&globals, &counts).unwrap(),
        palette: [[0; 3]; 256],
        palette_low: [[0; 3]; 256],
        guard_colours: vec![],
        sounds: BTreeMap::new(),
        music: Music::default(),
        font: Font::default(),
        level_colours: false,
        small_potions: false,
        potions: BTreeMap::new(),
        banks: BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_potions_stand_higher_with_their_bubbles_at_the_mouth() {
        let sprite = |width: usize, height: usize, x: i16, y: i16| {
            Some(Sprite {
                width,
                height,
                x,
                y,
                pixels: vec![1; width * height],
            })
        };
        // The sizes and registration points of the Mac's own shapes.
        let mut bank = vec![None; 34];
        bank[11] = sprite(65, 15, 0, 13);
        bank[12] = sprite(26, 24, 10, 22);
        bank[13] = sprite(23, 40, 10, 38);
        bank[20] = sprite(23, 19, 13, 18);
        let mut data = fixture(&[]);
        data.potions = small_potions(&bank, &data.palette);
        data.banks.insert(ITEMS, bank);
        let edges = |data: &GameData, slot| {
            let s = data.sprite(ITEMS, slot).unwrap();
            let (width, height) = (s.width as i16, s.height as i16);
            (-s.x, width - s.x, -s.y, height - s.y)
        };
        let slots = [11, 12, 13, 20];
        assert_eq!(
            slots.map(|slot| edges(&data, slot)),
            [
                (0, 65, -13, 2),
                (-10, 16, -22, 2),
                (-10, 13, -38, 2),
                (-13, 10, -18, 1)
            ]
        );
        data.small_potions = true;
        assert_eq!(
            slots.map(|slot| edges(&data, slot)),
            [
                (0, 65, -13, 2),
                (-5, 11, -18, -3),
                (-6, 8, -27, -3),
                (-13, 10, -14, 5)
            ]
        );
    }

    #[test]
    fn the_exit_door_panel_moves_to_spare_entries() {
        let sprite = |pixels: Vec<u8>| {
            Some(Sprite {
                width: pixels.len(),
                height: 1,
                x: 0,
                y: 0,
                pixels,
            })
        };
        let mut bank = vec![None; 40];
        bank[33] = sprite(vec![43, 44, 48, 52]);
        bank[37] = sprite(vec![43, 44]);
        keep_panel(&mut bank);
        assert_eq!(bank[33].as_ref().unwrap().pixels, [250, 251, 48, 52]);
        assert_eq!(bank[37].as_ref().unwrap().pixels, [43, 44]);
    }
}
