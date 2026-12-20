//! Port-only choices, kept beside the import in a small text file of
//! `key = value` lines. OPTS and SPEED keep the game's own switches.
use std::{
    io::{self, Write},
    path::Path,
};

pub const FILE_NAME: &str = "Preferences.txt";

/// The PoP2 port keeps its recordings 12 dB below full scale, room for its
/// channels to sound together. The Mac's single channel plays at that level
/// too, so both ports sound alike at the same volumes.
const OUTPUT: f32 = 0.25;

/// A volume's gain, by the PoP2 port's square law: even steps to the ear
/// (50% is -12 dB).
fn level_gain(percent: u8) -> f32 {
    (f32::from(percent.min(100)) / 100.0).powi(2)
}

/// How the picture's pixels come out in the window, as in the PoP2 port.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    /// Hard edges, some pixels a screen pixel wider than others when the
    /// size is not a whole multiple.
    #[default]
    Original,
    /// Pixels all of one size, blended where two meet inside a screen pixel.
    Sharp,
    /// A fine Macintosh monitor.
    Macintosh,
    /// A coarse arcade monitor.
    Arcade,
}

impl Filter {
    pub const ALL: [Self; 4] = [Self::Original, Self::Sharp, Self::Macintosh, Self::Arcade];
    /// Their names in the file, in that order.
    const KEYS: [&str; 4] = ["original", "sharp", "crt macintosh", "crt arcade"];
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preferences {
    pub fullscreen: bool,
    pub filter: Filter,
    /// The picture in whole multiples of its own pixels.
    pub integer_scaling: bool,
    /// The copy protection between the first and second levels.
    pub challenge: bool,
    pub muted: bool,
    pub controller: bool,
    /// Master, music and sound volumes in percent, heard as `gain` says.
    pub volumes: [u8; 3],
    /// The menus' own sounds, and a volume heard while it is set.
    pub menu_sounds: bool,
    /// The F3 map shows every room's number.
    pub room_numbers: bool,
    /// The dungeon colours DOS 1.3 and 1.4 give some levels.
    pub level_colours: bool,
    /// Flasks at the second game's scale.
    pub small_potions: bool,
    /// Lines this version does not know, kept for a later one.
    other: Vec<(String, String)>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            fullscreen: false,
            filter: Filter::default(),
            integer_scaling: false,
            challenge: true,
            muted: false,
            controller: true,
            volumes: [100; 3],
            menu_sounds: true,
            room_numbers: false,
            level_colours: false,
            small_potions: false,
            other: Vec::new(),
        }
    }
}

impl Preferences {
    /// A value that does not parse keeps its default, so a hand-edited file
    /// never stops the game.
    pub fn parse(text: &str) -> Self {
        let mut prefs = Self::default();
        // The picture was always Sharp before there were filters, and a
        // player from then keeps it.
        let filters = |line: &str| line.split('=').next().map(str::trim) == Some("display filter");
        if text.contains('=') && !text.lines().any(filters) {
            prefs.filter = Filter::Sharp;
        }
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
                "display filter" => {
                    let filters = Filter::ALL.into_iter().zip(Filter::KEYS);
                    if let Some((filter, _)) = filters.into_iter().find(|(_, key)| *key == value) {
                        prefs.filter = filter;
                    }
                }
                "integer scaling" => flag(&mut prefs.integer_scaling),
                "manual challenge" => flag(&mut prefs.challenge),
                "muted" => flag(&mut prefs.muted),
                "controller" => flag(&mut prefs.controller),
                "menu sounds" => flag(&mut prefs.menu_sounds),
                "map room numbers" => flag(&mut prefs.room_numbers),
                "dos level colours" => flag(&mut prefs.level_colours),
                "proportional potions" => flag(&mut prefs.small_potions),
                // Earlier versions let the player turn these off.
                "held running jumps"
                | "quiet sheathe"
                | "draw sword with ctrl"
                | "early running jump"
                | "letter keys" => (),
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
            "fullscreen = {}\ndisplay filter = {}\ninteger scaling = {}\nmanual challenge = {}\ncontroller = {}\nmuted = {}\nvolume = {volume}\nmusic volume = {music}\nsound volume = {sound}\nmenu sounds = {}\nmap room numbers = {}\ndos level colours = {}\nproportional potions = {}\n",
            flag(self.fullscreen),
            Filter::KEYS[self.filter as usize],
            flag(self.integer_scaling),
            flag(self.challenge),
            flag(self.controller),
            flag(self.muted),
            flag(self.menu_sounds),
            flag(self.room_numbers),
            flag(self.level_colours),
            flag(self.small_potions),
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
        OUTPUT * level_gain(self.volumes[0]) * level_gain(part)
    }

    /// The levels of the music and of the effects, for the mixer.
    pub fn gains(&self) -> [f32; 2] {
        [self.gain(true), self.gain(false)]
    }

    /// The menus' sounds follow the master volume alone.
    pub fn menu_gain(&self) -> f32 {
        if self.muted || !self.menu_sounds {
            return 0.0;
        }
        level_gain(self.volumes[0])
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
    fn a_new_player_starts_with_the_original_picture_and_an_old_one_keeps_theirs() {
        let dir = tempfile::tempdir().unwrap();
        let new = Preferences::read(dir.path()).unwrap();
        assert_eq!((new.filter, new.integer_scaling), (Filter::Original, false));
        // Written before there were filters, when the picture was Sharp.
        let old = Preferences::parse("fullscreen = on\nscreenshot scale = 2\n");
        assert_eq!((old.filter, old.integer_scaling), (Filter::Sharp, false));
        old.write(dir.path()).unwrap();
        assert_eq!(Preferences::read(dir.path()).unwrap().filter, Filter::Sharp);
        for (filter, key) in Filter::ALL.into_iter().zip(Filter::KEYS) {
            let text = format!("fullscreen = on\n display filter={key} \n");
            assert_eq!(Preferences::parse(&text).filter, filter);
        }
    }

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
        prefs.filter = Filter::Macintosh;
        prefs.integer_scaling = true;
        prefs.challenge = false;
        prefs.volumes = [80, 0, 100];
        prefs.controller = false;
        prefs.menu_sounds = false;
        prefs.room_numbers = true;
        prefs.level_colours = true;
        prefs.small_potions = true;
        prefs.write(dir.path()).unwrap();
        let read = Preferences::read(dir.path()).unwrap();
        assert_eq!(read, prefs);
        assert_eq!(
            read.text(),
            "fullscreen = on\ndisplay filter = crt macintosh\ninteger scaling = on\nmanual challenge = off\ncontroller = off\nmuted = off\nvolume = 80\nmusic volume = 0\nsound volume = 100\nmenu sounds = off\nmap room numbers = on\ndos level colours = on\nproportional potions = on\nfuture = 3\n"
        );
    }

    #[test]
    fn switches_for_the_controls_are_dropped() {
        let prefs = Preferences::parse("quiet sheathe = off\nletter keys = on\nfuture = 3\n");
        assert_eq!(prefs.text().lines().last(), Some("future = 3"));
        assert!(!prefs.text().contains("sheathe"));
    }

    #[test]
    fn damaged_values_keep_their_defaults() {
        let prefs = Preferences::parse(
            "fullscreen = maybe\ndisplay filter = CRT\ninteger scaling = yes\nmanual challenge = 1\nvolume = 250\nmusic volume = -3\nno equals sign\n = 4\n",
        );
        assert_eq!(prefs, Preferences::default());
    }

    #[test]
    fn mute_and_both_volumes_scale_the_single_channel() {
        let mut prefs = Preferences {
            volumes: [50, 40, 100],
            ..Preferences::default()
        };
        assert!((prefs.gain(true) - 0.25 * 0.25 * 0.16).abs() < 1e-6);
        assert!((prefs.gain(false) - 0.25 * 0.25).abs() < 1e-6);
        prefs.muted = true;
        assert_eq!(prefs.gain(false), 0.0);
    }

    #[test]
    fn the_menus_sounds_follow_the_master_volume_and_their_own_switch() {
        let mut prefs = Preferences {
            volumes: [50, 0, 0],
            ..Preferences::default()
        };
        assert_eq!(prefs.menu_gain(), 0.25);
        prefs.menu_sounds = false;
        assert_eq!(prefs.menu_gain(), 0.0);
        prefs.menu_sounds = true;
        prefs.muted = true;
        assert_eq!(prefs.menu_gain(), 0.0);
    }

    #[test]
    fn full_volume_plays_at_the_pop2_ports_level() {
        let prefs = Preferences::default();
        assert_eq!(prefs.gain(true), 0.25);
        assert_eq!(prefs.gain(false), 0.25);
        // Half the master volume is a quarter of the amplitude, -12 dB.
        let half = Preferences {
            volumes: [50, 100, 100],
            ..Preferences::default()
        };
        assert!((20.0 * (half.gain(false) / prefs.gain(false)).log10() + 12.04).abs() < 0.01);
    }
}
