//! Port-only choices, kept beside the import in a small text file of
//! `key = value` lines. OPTS and SPEED keep the game's own switches.
use std::{
    io::{self, Write},
    path::Path,
};

use crate::control::Extras;

pub const FILE_NAME: &str = "Preferences.txt";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub fullscreen: bool,
    /// The manual challenge between the first and second levels.
    pub challenge: bool,
    pub muted: bool,
    pub controller: bool,
    /// Master, music and sound volumes in percent of the recorded level.
    pub volumes: [u8; 3],
    /// The F3 map shows every room's number.
    pub room_numbers: bool,
    /// The dungeon colours DOS 1.3 gives some levels.
    pub level_colours: bool,
    /// Controls taken from the PoP2 port.
    pub extras: Extras,
    /// The Mac's letter keys move the Prince as well as the arrows.
    pub letter_keys: bool,
    /// Lines this version does not know, kept for a later one.
    other: Vec<(String, String)>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            fullscreen: false,
            challenge: true,
            muted: false,
            controller: true,
            volumes: [100; 3],
            room_numbers: false,
            level_colours: false,
            extras: Extras::DEFAULT,
            letter_keys: false,
            other: Vec::new(),
        }
    }
}

impl Preferences {
    /// A value that does not parse keeps its default, so a hand-edited file
    /// never stops the game.
    pub fn parse(text: &str) -> Self {
        let mut prefs = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let flag = |target: &mut bool| match value {
                "on" => *target = true,
                "off" => *target = false,
                _ => (),
            };
            match key {
                "fullscreen" => flag(&mut prefs.fullscreen),
                "manual challenge" => flag(&mut prefs.challenge),
                "muted" => flag(&mut prefs.muted),
                "controller" => flag(&mut prefs.controller),
                "map room numbers" => flag(&mut prefs.room_numbers),
                "dos level colours" => flag(&mut prefs.level_colours),
                "held running jumps" => flag(&mut prefs.extras.held_jumps),
                "quiet sheathe" => flag(&mut prefs.extras.quiet_sheathe),
                "draw sword with ctrl" => flag(&mut prefs.extras.free_sword),
                "early running jump" => flag(&mut prefs.extras.early_run_jump),
                "letter keys" => flag(&mut prefs.letter_keys),
                "volume" | "music volume" | "sound volume" => {
                    let slot = match key {
                        "volume" => 0,
                        "music volume" => 1,
                        _ => 2,
                    };
                    if let Ok(level) = value.parse::<u8>()
                        && level <= 100
                    {
                        prefs.volumes[slot] = level;
                    }
                }
                "" => (),
                _ if !prefs.other.iter().any(|(k, _)| k == key) => {
                    prefs.other.push((key.into(), value.into()));
                }
                _ => (),
            }
        }
        prefs
    }

    pub fn text(&self) -> String {
        let flag = |on: bool| if on { "on" } else { "off" };
        let [volume, music, sound] = self.volumes;
        let mut text = format!(
            "fullscreen = {}\nmanual challenge = {}\ncontroller = {}\nmuted = {}\nvolume = {volume}\nmusic volume = {music}\nsound volume = {sound}\nmap room numbers = {}\ndos level colours = {}\nheld running jumps = {}\nquiet sheathe = {}\ndraw sword with ctrl = {}\nearly running jump = {}\nletter keys = {}\n",
            flag(self.fullscreen),
            flag(self.challenge),
            flag(self.controller),
            flag(self.muted),
            flag(self.room_numbers),
            flag(self.level_colours),
            flag(self.extras.held_jumps),
            flag(self.extras.quiet_sheathe),
            flag(self.extras.free_sword),
            flag(self.extras.early_run_jump),
            flag(self.letter_keys),
        );
        for (key, value) in &self.other {
            text += &format!("{key} = {value}\n");
        }
        text
    }

    /// A line kept for the window, such as a chosen key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.other
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, value)| value.as_str())
    }

    pub fn set(&mut self, key: &str, value: &str) {
        match self.other.iter_mut().find(|(k, _)| k == key) {
            Some((_, old)) => *old = value.into(),
            None => self.other.push((key.into(), value.into())),
        }
    }

    /// The Mac has one channel: whichever of music and effects is playing
    /// takes its own volume.
    pub fn gain(&self, music: bool) -> f32 {
        if self.muted {
            return 0.0;
        }
        let part = self.volumes[if music { 1 } else { 2 }];
        f32::from(self.volumes[0]) * f32::from(part) / 10_000.0
    }

    /// A missing file means the defaults.
    pub fn read(dir: &Path) -> Result<Self, String> {
        let path = dir.join(FILE_NAME);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Self::parse(&String::from_utf8_lossy(&bytes))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Replace the file in one step, leaving the old one on failure.
    pub fn write(&self, dir: &Path) -> Result<(), String> {
        let path = dir.join(FILE_NAME);
        let write = || -> io::Result<()> {
            std::fs::create_dir_all(dir)?;
            let mut temp = tempfile::NamedTempFile::new_in(dir)?;
            temp.write_all(self.text().as_bytes())?;
            temp.as_file().sync_all()?;
            temp.persist(&path)?;
            Ok(())
        };
        write().map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            Preferences::read(dir.path()).unwrap(),
            Preferences::default()
        );
    }

    #[test]
    fn choices_survive_a_round_trip_with_unknown_lines() {
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Preferences::parse("future = 3\nfullscreen = off\n");
        prefs.fullscreen = true;
        prefs.challenge = false;
        prefs.volumes = [80, 0, 100];
        prefs.controller = false;
        prefs.room_numbers = true;
        prefs.level_colours = true;
        prefs.extras.quiet_sheathe = false;
        prefs.extras.early_run_jump = true;
        prefs.letter_keys = true;
        prefs.write(dir.path()).unwrap();
        let read = Preferences::read(dir.path()).unwrap();
        assert_eq!(read, prefs);
        assert_eq!(
            read.text(),
            "fullscreen = on\nmanual challenge = off\ncontroller = off\nmuted = off\nvolume = 80\nmusic volume = 0\nsound volume = 100\nmap room numbers = on\ndos level colours = on\nheld running jumps = on\nquiet sheathe = off\ndraw sword with ctrl = on\nearly running jump = on\nletter keys = on\nfuture = 3\n"
        );
    }

    #[test]
    fn new_players_start_without_the_early_running_jump() {
        let extras = Preferences::default().extras;
        assert!(!extras.early_run_jump && extras.held_jumps);
        assert!(extras.quiet_sheathe && extras.free_sword);
    }

    #[test]
    fn damaged_values_keep_their_defaults() {
        let prefs = Preferences::parse(
            "fullscreen = maybe\nmanual challenge = 1\nvolume = 250\nmusic volume = -3\nno equals sign\n = 4\n",
        );
        assert_eq!(prefs, Preferences::default());
    }

    #[test]
    fn mute_and_both_volumes_scale_the_single_channel() {
        let mut prefs = Preferences {
            volumes: [50, 40, 100],
            ..Preferences::default()
        };
        assert!((prefs.gain(true) - 0.2).abs() < 1e-6);
        assert!((prefs.gain(false) - 0.5).abs() < 1e-6);
        prefs.muted = true;
        assert_eq!(prefs.gain(false), 0.0);
    }
}
