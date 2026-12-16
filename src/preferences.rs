//! Port-only choices, kept beside the import in a small text file of
//! `key = value` lines. OPTS and SPEED keep the game's own switches.
use std::{
    io::{self, Write},
    path::Path,
};

pub const FILE_NAME: &str = "Preferences.txt";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub fullscreen: bool,
    /// The manual challenge between the first and second levels.
    pub challenge: bool,
    /// Lines this version does not know, kept for a later one.
    other: Vec<(String, String)>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            fullscreen: false,
            challenge: true,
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
        let mut text = format!(
            "fullscreen = {}\nmanual challenge = {}\n",
            flag(self.fullscreen),
            flag(self.challenge)
        );
        for (key, value) in &self.other {
            text += &format!("{key} = {value}\n");
        }
        text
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
        prefs.write(dir.path()).unwrap();
        let read = Preferences::read(dir.path()).unwrap();
        assert_eq!(read, prefs);
        assert_eq!(
            read.text(),
            "fullscreen = on\nmanual challenge = off\nfuture = 3\n"
        );
    }

    #[test]
    fn damaged_values_keep_their_defaults() {
        let prefs =
            Preferences::parse("fullscreen = maybe\nmanual challenge = 1\nno equals sign\n = 4\n");
        assert_eq!(prefs, Preferences::default());
    }
}
