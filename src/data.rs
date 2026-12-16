//! Immutable, decoded resources shared by the renderer and all playthroughs.

use crate::{
    assets::Assets,
    audio::{self, Sound},
    graphics::{self, Palette, Sprite},
    level::Level,
    sequence::Animations,
};
use std::collections::BTreeMap;

pub struct GameData {
    pub levels: Vec<Level>,
    pub animations: Animations,
    pub palette: Palette,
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
