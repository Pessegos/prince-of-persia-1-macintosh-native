//! Macintosh 1.0 saved-game data forks (PPsg) and HIGH resource payloads.
//! The application and its disk image stay read-only. Scores live separately.
use crate::timing::Speed;
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const MINUTE: u16 = 719;
const HOUR: u16 = 60 * MINUTE;
const SAVE_SIZE: usize = 16;
const RECORD: usize = 32;
const SLOTS: usize = 10;
const VISIBLE: usize = 6;
const NAME_LIMIT: usize = 20;
const TABLE_SIZE: usize = RECORD * SLOTS;

/// Keep the two audio switches alongside the import, leaving OPTS untouched.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Options {
    pub sounds: bool,
    pub music: bool,
}

impl Options {
    fn decode(bytes: &[u8]) -> Result<Self, String> {
        match *bytes {
            [sounds @ 0..=1, music @ 0..=1] => Ok(Self {
                sounds: sounds != 0,
                music: music != 0,
            }),
            _ => Err("Invalid sound preferences".into()),
        }
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        Self::decode(&read_file::<2>(path)?.unwrap_or([1, 1]))
    }

    pub fn write(self, path: &Path) -> Result<(), String> {
        replace(path, &[self.sounds.into(), self.music.into()], Self::decode)
    }
}

/// The speed choice lives in its own one-byte file, so OPTS keeps the
/// Macintosh layout. A player who never chose one gets the DOS pace, the
/// PoP2 port's own.
pub fn read_speed(path: &Path) -> Result<Speed, String> {
    decode_speed(&read_file::<1>(path)?.unwrap_or([1]))
}

pub fn write_speed(path: &Path, speed: Speed) -> Result<(), String> {
    replace(path, &[u8::from(speed == Speed::Dos)], decode_speed)
}

fn decode_speed(bytes: &[u8]) -> Result<Speed, String> {
    match *bytes {
        [0] => Ok(Speed::Macintosh),
        [1] => Ok(Speed::Dos),
        _ => Err("Invalid speed preference".into()),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SaveGame {
    pub level: u8,
    /// Maximum health at level entry, or at the level 3 checkpoint.
    pub hp: u8,
    pub checkpoint: bool,
    pub kills: u16,
    pub deaths: u16,
    pub remaining: u16,
}

// The minute counter is rounded up. On rollover, including timeout, the
// second word is reset to a full minute rather than zero.
fn clock(remaining: u16) -> (u16, u16) {
    let fraction = remaining % MINUTE;
    (
        remaining.div_ceil(MINUTE),
        if fraction == 0 { MINUTE } else { fraction },
    )
}

fn checksum(words: &[u16; 7]) -> u16 {
    // CODE 2 uses 16-bit subtraction, including when a counter wraps.
    words
        .iter()
        .zip([11, 1, 17, 37, 193, 23, 13])
        .fold(0x1b39u16, |n, (word, weight)| {
            n.wrapping_sub(word.wrapping_mul(weight))
        })
}

impl SaveGame {
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let bytes: &[u8; SAVE_SIZE] = bytes
            .try_into()
            .map_err(|_| "Expected a 16-byte saved game")?;
        let words = std::array::from_fn(|i| u16::from_be_bytes([bytes[2 * i], bytes[2 * i + 1]]));
        if checksum(&words) != u16::from_be_bytes([bytes[14], bytes[15]]) {
            return Err("Saved game checksum mismatch".into());
        }
        let [minutes, steps, level, hp, checkpoint, kills, deaths] = words;
        if minutes > 60 || !(1..=MINUTE).contains(&steps) || (minutes == 0 && steps != MINUTE) {
            return Err("Invalid saved game time".into());
        }
        if !(1..=14).contains(&level)
            || !(1..=10).contains(&hp)
            || checkpoint > 1
            || (checkpoint == 1 && level != 3)
        {
            return Err("Invalid saved game level, health or checkpoint".into());
        }
        Ok(Self {
            level: level as u8,
            hp: hp as u8,
            checkpoint: checkpoint != 0,
            kills,
            deaths,
            remaining: if minutes == 0 {
                0
            } else {
                (minutes - 1) * MINUTE + steps
            },
        })
    }

    pub fn encode(&self) -> Result<[u8; SAVE_SIZE], String> {
        let (minutes, steps) = clock(self.remaining);
        let words = [
            minutes,
            steps,
            u16::from(self.level),
            u16::from(self.hp),
            u16::from(self.checkpoint),
            self.kills,
            self.deaths,
        ];
        let mut bytes = [0; SAVE_SIZE];
        for (pair, word) in bytes
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(words.into_iter().chain([checksum(&words)]))
        {
            pair.copy_from_slice(&word.to_be_bytes());
        }
        Self::decode(&bytes)?;
        Ok(bytes)
    }

    /// Whole minutes left, rounded up as the game shows them.
    pub fn minutes_left(&self) -> u16 {
        self.remaining.div_ceil(MINUTE)
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = read_file::<SAVE_SIZE>(path)?
            .ok_or_else(|| format!("{} was not found", path.display()))?;
        Self::decode(&bytes)
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        replace(path, &self.encode()?, Self::decode)
    }
}

/// A HIGH record ranks the time the Prince had left when Jaffar fell.
/// The Mac also records display and sound settings, statistics and a timestamp.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Score {
    pub name: String,
    pub minutes: u8,
    pub seconds: u8,
    pub flags: u8,
    pub hp: u8,
    pub kills: u8,
    pub deaths: u8,
    /// Seconds since 1 January 1904.
    pub timestamp: u32,
}

fn time_left(remaining: u16) -> (u8, u8) {
    let (minutes, steps) = clock(remaining);
    if minutes == 0 {
        (0, 0)
    } else {
        ((minutes - 1) as u8, (steps / 12) as u8)
    }
}

impl Score {
    /// Macintosh system time is stored in whole seconds since 1904.
    pub(crate) fn timestamp() -> u32 {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        (seconds + 2_082_844_800) as u32
    }

    pub fn new(name: &str, game: &SaveGame, sounds: bool, music: bool) -> Result<Self, String> {
        Self::at(name, game, sounds, music, Self::timestamp())
    }

    pub(crate) fn at(
        name: &str,
        game: &SaveGame,
        sounds: bool,
        music: bool,
        timestamp: u32,
    ) -> Result<Self, String> {
        if game.remaining > HOUR {
            return Err("Invalid time remaining".into());
        }
        let (minutes, seconds) = time_left(game.remaining);
        let score = Self {
            name: name.chars().take(NAME_LIMIT).collect(),
            minutes,
            seconds,
            // Full colour on the main display, with sound and music independent.
            flags: 0xce | (u8::from(music) << 5) | (u8::from(sounds) << 4),
            hp: game.hp,
            kills: game.kills as u8,
            deaths: game.deaths as u8,
            timestamp,
        };
        score.validate()?;
        Ok(score)
    }

    fn validate(&self) -> Result<(), String> {
        if self.minutes >= 60 || self.seconds >= 60 || !(1..=10).contains(&self.hp) {
            return Err("Invalid high score time or health".into());
        }
        if self.name.is_empty()
            || self.name.chars().count() > NAME_LIMIT
            || !self.name.chars().all(|c| encode_char(c).is_some())
        {
            return Err("Use 1 to 20 Macintosh Roman characters for the name".into());
        }
        Ok(())
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let len = usize::from(bytes[0]);
        if len > NAME_LIMIT {
            return Err("Invalid high score name length".into());
        }
        let score = Self {
            name: bytes[1..1 + len].iter().map(|&c| decode_char(c)).collect(),
            minutes: bytes[22],
            seconds: bytes[23],
            flags: bytes[24],
            hp: bytes[25],
            kills: bytes[26],
            deaths: bytes[27],
            timestamp: u32::from_be_bytes(bytes[28..32].try_into().unwrap()),
        };
        score.validate()?;
        Ok(score)
    }

    fn encode(&self, bytes: &mut [u8]) {
        bytes[0] = self.name.chars().count() as u8;
        for (slot, ch) in bytes[1..].iter_mut().zip(self.name.chars()) {
            *slot = encode_char(ch).unwrap();
        }
        bytes[22..28].copy_from_slice(&[
            self.minutes,
            self.seconds,
            self.flags,
            self.hp,
            self.kills,
            self.deaths,
        ]);
        bytes[28..32].copy_from_slice(&self.timestamp.to_be_bytes());
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HighScores {
    entries: Vec<Score>,
}

impl HighScores {
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() != TABLE_SIZE {
            return Err("Expected a 320-byte HIGH table".into());
        }
        let mut entries = Vec::new();
        for (i, record) in bytes.as_chunks::<RECORD>().0.iter().enumerate() {
            if record[0] == 0 {
                if record.iter().any(|&b| b != 0) {
                    return Err("Invalid empty high score".into());
                }
            } else {
                if i != entries.len() {
                    return Err("Gap in high score table".into());
                }
                entries.push(Score::decode(record)?);
            }
        }
        Ok(Self { entries })
    }

    pub fn encode(&self) -> [u8; TABLE_SIZE] {
        let mut bytes = [0; TABLE_SIZE];
        for (entry, record) in self.entries.iter().zip(bytes.as_chunks_mut::<RECORD>().0) {
            entry.encode(record);
        }
        bytes
    }

    pub fn visible(&self) -> &[Score] {
        &self.entries[..self.entries.len().min(VISIBLE)]
    }

    // Only the first six positions qualify. The insertion itself shifts
    // all subsequent records, including the four that are never displayed.
    fn rank(&self, time: (u8, u8)) -> usize {
        self.visible()
            .iter()
            .position(|s| time > (s.minutes, s.seconds))
            .unwrap_or(self.visible().len())
    }

    pub fn qualifies(&self, remaining: u16) -> bool {
        remaining <= HOUR && self.rank(time_left(remaining)) < VISIBLE
    }

    pub fn insert(&mut self, score: Score) -> Result<bool, String> {
        score.validate()?;
        let rank = self.rank((score.minutes, score.seconds));
        if rank >= VISIBLE {
            return Ok(false);
        }
        self.entries.insert(rank, score);
        self.entries.truncate(SLOTS);
        Ok(true)
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        match read_file::<TABLE_SIZE>(path)? {
            Some(bytes) => Self::decode(&bytes),
            None => Ok(Self::default()),
        }
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        replace(path, &self.encode(), Self::decode)
    }
}

// One byte per character in a Macintosh Pascal string.
const ROMAN: &str = concat!(
    "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü",
    "†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø",
    "¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ",
    "‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ",
);

fn decode_char(byte: u8) -> char {
    if byte < 128 {
        char::from(byte)
    } else {
        ROMAN.chars().nth(usize::from(byte - 128)).unwrap()
    }
}

fn encode_char(c: char) -> Option<u8> {
    if c.is_ascii_control() {
        None
    } else if c.is_ascii() {
        Some(c as u8)
    } else {
        ROMAN.chars().position(|ch| ch == c).map(|i| i as u8 + 128)
    }
}

fn read_file<const N: usize>(path: &Path) -> Result<Option<[u8; N]>, String> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut bytes = [0; N];
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len != N as u64 {
        return Err(format!("{}: expected {N} bytes", path.display()));
    }
    file.read_exact(&mut bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(bytes))
}

// Modern files lack the original Finder type and creator. Validate any
// existing file before replacing it and keep it intact on write failure.
fn replace<const N: usize, T>(
    path: &Path,
    bytes: &[u8; N],
    decode: fn(&[u8]) -> Result<T, String>,
) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let write = || -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    };
    if let Some(old) = read_file::<N>(path)? {
        decode(&old)?;
    }
    write().map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_and_effects_are_independent_across_launches() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("OPTS");
        let mut options = Options::read(&path).unwrap();
        assert!(options.music && options.sounds);
        options.music = false;
        options.write(&path).unwrap();
        assert_eq!(Options::read(&path).unwrap(), options);
        std::fs::write(&path, [1, 9]).unwrap();
        assert!(options.write(&path).is_err());
        assert_eq!(std::fs::read(path).unwrap(), [1, 9]);
    }

    #[test]
    fn speed_defaults_to_dos_and_a_choice_survives_a_relaunch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("SPEED");
        assert_eq!(read_speed(&path).unwrap(), Speed::Dos);
        for speed in [Speed::Macintosh, Speed::Dos] {
            write_speed(&path, speed).unwrap();
            assert_eq!(read_speed(&path).unwrap(), speed);
        }
        std::fs::write(&path, [7]).unwrap();
        assert!(read_speed(&path).is_err());
        assert!(write_speed(&path, Speed::Macintosh).is_err());
        assert_eq!(std::fs::read(path).unwrap(), [7]);
    }

    fn checkpoint() -> SaveGame {
        SaveGame {
            level: 3,
            hp: 6,
            checkpoint: true,
            kills: 11,
            deaths: 5,
            remaining: 35 * MINUTE + 322,
        }
    }

    #[test]
    fn mac_save_words_and_checksum_match_a_level_three_checkpoint() {
        let expected = [0, 36, 1, 66, 0, 3, 0, 6, 0, 1, 0, 11, 0, 5, 0x15, 0x5b];
        assert_eq!(SaveGame::decode(&expected).unwrap(), checkpoint());
        assert_eq!(checkpoint().encode().unwrap(), expected);
        for i in 0..expected.len() {
            let mut damaged = expected;
            damaged[i] ^= 1;
            assert!(SaveGame::decode(&damaged).is_err());
        }
        assert!(SaveGame::decode(&expected[..15]).is_err());
    }

    #[test]
    fn full_minutes_timeout_and_wrapped_counters_round_trip() {
        for remaining in [0, 1, MINUTE - 1, MINUTE, MINUTE + 1, HOUR] {
            let save = SaveGame {
                remaining,
                kills: 65535,
                deaths: 65535,
                ..checkpoint()
            };
            let bytes = save.encode().unwrap();
            assert_eq!(SaveGame::decode(&bytes).unwrap(), save);
            if remaining % MINUTE == 0 {
                assert_eq!(bytes[2..4], MINUTE.to_be_bytes());
            }
        }
        for save in [
            SaveGame {
                level: 2,
                ..checkpoint()
            },
            SaveGame {
                hp: 11,
                ..checkpoint()
            },
            SaveGame {
                remaining: HOUR + 1,
                ..checkpoint()
            },
        ] {
            assert!(save.encode().is_err());
        }
    }

    #[test]
    fn scores_use_remaining_minutes_seconds_and_mac_roman_pascal_names() {
        let mut high = HighScores::default();
        let mut score = Score::new("Príncipe", &checkpoint(), true, false).unwrap();
        score.timestamp = 0x12345678;
        assert!(high.insert(score).unwrap());
        let bytes = high.encode();
        assert_eq!(&bytes[..9], b"\x08Pr\x92ncipe");
        assert_eq!(
            bytes[22..32],
            [35, 26, 0xde, 6, 11, 5, 0x12, 0x34, 0x56, 0x78]
        );
        assert_eq!(HighScores::decode(&bytes).unwrap(), high);
        for byte in 32..=255u8 {
            if byte != 127 {
                assert_eq!(encode_char(decode_char(byte)), Some(byte));
            }
        }
    }

    #[test]
    fn a_tie_follows_older_scores_and_only_six_places_qualify() {
        let mut high = HighScores::default();
        for i in 0..10 {
            let game = SaveGame {
                remaining: i * MINUTE,
                ..checkpoint()
            };
            let score = Score::new(&format!("Name {i}"), &game, true, true).unwrap();
            assert!(high.qualifies(game.remaining));
            assert!(high.insert(score).unwrap());
        }
        assert_eq!(high.visible().len(), 6);
        assert_eq!(high.visible()[5].name, "Name 4");
        assert!(!high.qualifies(4 * MINUTE));
        let game = SaveGame {
            remaining: 9 * MINUTE,
            ..checkpoint()
        };
        assert!(
            high.insert(Score::new("Tie", &game, false, true).unwrap())
                .unwrap()
        );
        assert_eq!(high.visible()[0].name, "Name 9");
        assert_eq!(high.visible()[1].name, "Tie");
        let saved = HighScores::decode(&high.encode()).unwrap();
        assert_eq!(saved.entries.len(), 10);
        assert_eq!(saved.entries[9].name, "Name 1");
    }

    #[test]
    fn limits_names_to_twenty_bytes_and_checks_imported_records() {
        let score = Score::new(&"ã".repeat(25), &checkpoint(), false, false).unwrap();
        assert_eq!(score.name, "ã".repeat(20));
        for name in ["", "\n", "🎮"] {
            assert!(Score::new(name, &checkpoint(), false, false).is_err());
        }
        assert!(HighScores::decode(&[0; TABLE_SIZE - 1]).is_err());
        let mut bytes = [0; TABLE_SIZE];
        bytes[0] = 255;
        assert!(HighScores::decode(&bytes).is_err());
        bytes[0] = 1;
        bytes[1] = b'A';
        bytes[23] = 60;
        bytes[25] = 5;
        assert!(HighScores::decode(&bytes).is_err());
    }

    #[test]
    fn unrelated_files_and_previous_saves_survive_failed_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Jogos").join("Príncipe");
        let high = dir.path().join("HIGH");
        assert_eq!(HighScores::read(&high).unwrap(), HighScores::default());
        assert!(SaveGame::read(&path).is_err());
        checkpoint().write(&path).unwrap();
        let replacement = SaveGame {
            hp: 8,
            ..checkpoint()
        };
        replacement.write(&path).unwrap();
        assert!(
            SaveGame {
                hp: 0,
                ..replacement
            }
            .write(&path)
            .is_err()
        );
        assert_eq!(SaveGame::read(&path).unwrap(), replacement);
        assert!(HighScores::default().write(&path).is_err());
        assert_eq!(SaveGame::read(&path).unwrap(), replacement);
        HighScores::default().write(&high).unwrap();
        assert_eq!(std::fs::read(&high).unwrap(), [0; TABLE_SIZE]);
        std::fs::write(&path, [0x42; SAVE_SIZE]).unwrap();
        assert!(replacement.write(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), [0x42; SAVE_SIZE]);
    }
}
