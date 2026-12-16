//! Immutable, decoded resources shared by the renderer and all playthroughs.

use crate::{
    assets::Assets,
    audio::{self, Sound},
    graphics::{self, Palette, Sprite},
    level::Level,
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

pub struct GameData {
    pub levels: Vec<Level>,
    pub animations: Animations,
    pub palette: Palette,
    pub guard_colours: Vec<Palette>,
    pub sounds: BTreeMap<i16, Sound>,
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
        let palette = graphics::palette(app.get(b"clut", 2000)?)?;
        let mut guard_colours = Vec::new();
        for id in 3000..3007 {
            let mut colours = palette;
            let table = graphics::palette(app.get(b"clut", id)?)?;
            colours[105..118].copy_from_slice(&table[..13]);
            guard_colours.push(colours);
        }
        for (kind, id) in color.resources.keys() {
            if kind == b"SHPD" {
                let bank = graphics::decode_bank(
                    color.data,
                    color.get(kind, *id)?,
                    color.get(b"SHPT", *id)?,
                )?;
                banks.insert(*id, bank);
            }
        }
        for ((kind, id), bytes) in &app.resources {
            if kind == b"snd " || kind == b"csnd" {
                sounds.insert(*id, audio::decode(*kind, bytes)?);
            }
        }
        Ok(Self {
            levels,
            animations,
            palette,
            guard_colours,
            sounds,
            banks,
        })
    }

    pub fn sprite(&self, bank: i16, slot: usize) -> Option<&Sprite> {
        self.banks.get(&bank)?.get(slot)?.as_ref()
    }

    pub fn sprite_count(&self) -> usize {
        self.banks.values().flatten().flatten().count()
    }
}
