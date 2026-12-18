//! The game's scenes as the chapters of the Cutscene Viewer, as in the PoP2
//! port: each opens when a game first shows it, and plays again on its own.
use crate::{
    cinema::{Cinema, Scene},
    data::GameData,
    screen::{HEIGHT, Screen, WIDTH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Chapter {
    /// The opening's title cards, up to the title.
    Title,
    /// The opening's prologue, Jaffar in the Princess's chamber and his
    /// ultimatum.
    Ultimatum,
    /// The interludes before levels 2, 4, 6, 8, 9 and 12.
    Hourglass,
    Tears,
    LongWait,
    SmallFriend,
    Messenger,
    FinalHour,
    /// Level 12 reached with five minutes or less: another scene.
    LastMinutes,
    /// The victory.
    TyrantFalls,
    /// The Princess's chamber when the hour is up.
    TimeRunsOut,
}

pub const ALL: [Chapter; 11] = [
    Chapter::Title,
    Chapter::Ultimatum,
    Chapter::Hourglass,
    Chapter::Tears,
    Chapter::LongWait,
    Chapter::SmallFriend,
    Chapter::Messenger,
    Chapter::FinalHour,
    Chapter::LastMinutes,
    Chapter::TyrantFalls,
    Chapter::TimeRunsOut,
];

/// The opening's prologue begins at this cue.
const PROLOGUE: u8 = 8;
/// The opening's second title, after the ultimatum.
const SECOND_TITLE: u8 = 33;

impl Chapter {
    pub fn number(self) -> usize {
        self as usize + 1
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Title => "The Title",
            Self::Ultimatum => "Jaffar's Ultimatum",
            Self::Hourglass => "The Hourglass",
            Self::Tears => "Tears",
            Self::LongWait => "The Long Wait",
            Self::SmallFriend => "A Small Friend",
            Self::Messenger => "The Messenger",
            Self::FinalHour => "The Final Hour",
            Self::LastMinutes => "The Last Minutes",
            Self::TyrantFalls => "The Tyrant Falls",
            Self::TimeRunsOut => "Time Runs Out",
        }
    }

    /// Its name in the preferences file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Ultimatum => "ultimatum",
            Self::Hourglass => "level 2",
            Self::Tears => "level 4",
            Self::LongWait => "level 6",
            Self::SmallFriend => "level 8",
            Self::Messenger => "level 9",
            Self::FinalHour => "level 12",
            Self::LastMinutes => "level 12 late",
            Self::TyrantFalls => "victory",
            Self::TimeRunsOut => "time up",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        ALL.into_iter().find(|c| c.key() == key.trim())
    }

    /// The scene that plays it. An interlude's hourglass shows the time a
    /// game usually has left by then.
    pub fn scene(self) -> Scene {
        let interlude = |level, minutes| Scene::Interlude { level, minutes };
        match self {
            Self::Title | Self::Ultimatum => Scene::Opening,
            Self::Hourglass => interlude(2, 57),
            Self::Tears => interlude(4, 50),
            Self::LongWait => interlude(6, 42),
            Self::SmallFriend => interlude(8, 32),
            Self::Messenger => interlude(9, 28),
            Self::FinalHour => interlude(12, 15),
            Self::LastMinutes => interlude(12, 4),
            Self::TyrantFalls => Scene::Victory,
            Self::TimeRunsOut => Scene::TimeUp,
        }
    }

    /// The cues of its scene it plays: from the first, and up to the one
    /// where the next part of a longer scene begins.
    pub(crate) fn cues(self) -> (u8, Option<u8>) {
        match self {
            Self::Title => (0, Some(PROLOGUE)),
            Self::Ultimatum => (PROLOGUE, Some(SECOND_TITLE)),
            _ => (0, None),
        }
    }

    /// The chapter a scene's `cue` belongs to, if any. The opening's
    /// second title and credits belong to no chapter.
    pub fn at(scene: Scene, cue: u8) -> Option<Self> {
        Some(match scene {
            Scene::Opening if cue < PROLOGUE => Self::Title,
            Scene::Opening if cue < SECOND_TITLE => Self::Ultimatum,
            Scene::Opening => return None,
            Scene::Interlude { level, minutes } => match level {
                2 => Self::Hourglass,
                4 => Self::Tears,
                6 => Self::LongWait,
                8 => Self::SmallFriend,
                9 => Self::Messenger,
                12 if minutes <= 5 => Self::LastMinutes,
                12 => Self::FinalHour,
                _ => return None,
            },
            Scene::Victory => Self::TyrantFalls,
            Scene::TimeUp => Self::TimeRunsOut,
        })
    }

    /// Its cover: the moment of its scene, in ticks from the start with the
    /// music left aside, and the part of the picture shown, 16 by 9.
    fn cover_at(self) -> (u16, usize, usize, usize) {
        match self {
            Self::Title => (600, 0, 36, 640),
            Self::Ultimatum => (1300, 170, 170, 320),
            Self::Hourglass => (160, 170, 170, 320),
            Self::Tears => (160, 100, 180, 320),
            Self::LongWait => (300, 80, 115, 480),
            Self::SmallFriend => (200, 190, 170, 320),
            Self::Messenger => (360, 200, 170, 320),
            Self::FinalHour => (220, 230, 227, 224),
            Self::LastMinutes => (100, 200, 170, 320),
            Self::TyrantFalls => (160, 210, 160, 320),
            Self::TimeRunsOut => (160, 200, 170, 320),
        }
    }

    /// The chapters every game shows before this one. Either of level
    /// 12's scenes may come before the victory, so neither is implied.
    fn before(self) -> &'static [Chapter] {
        let story = &ALL[..7];
        match self {
            Self::Title => &[],
            Self::Ultimatum => &ALL[..1],
            Self::Hourglass => &ALL[..2],
            Self::Tears => &ALL[..3],
            Self::LongWait => &ALL[..4],
            Self::SmallFriend => &ALL[..5],
            Self::Messenger => &ALL[..6],
            Self::FinalHour | Self::LastMinutes | Self::TyrantFalls => story,
            Self::TimeRunsOut => &ALL[..2],
        }
    }
}

/// A chapter's cover, drawn from the player's own files: its width,
/// height and RGB pixels.
pub fn cover(data: &GameData, chapter: Chapter) -> Result<(usize, usize, Vec<u8>), String> {
    let (tick, left, top, width) = chapter.cover_at();
    let mut film = Cinema::chapter(chapter);
    for _ in 0..=tick {
        if film.tick(data, false)? {
            break;
        }
        film.sounds.clear();
    }
    let mut screen = Screen::new(data.palette);
    film.render(data, &mut screen);
    let mut rgb = vec![0; WIDTH * HEIGHT * 3];
    screen.rgb(&mut rgb);
    let height = width * 9 / 16;
    let mut out = Vec::with_capacity(width * height * 3);
    for row in rgb
        .as_chunks::<{ WIDTH * 3 }>()
        .0
        .iter()
        .skip(top)
        .take(height)
    {
        out.extend_from_slice(&row[left * 3..(left + width) * 3]);
    }
    Ok((width, height, out))
}

/// The chapters a player has seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chapters(u16);

impl Chapters {
    pub const EVERY: Self = Self((1 << ALL.len()) - 1);

    pub fn contains(self, chapter: Chapter) -> bool {
        self.0 & 1 << chapter as u16 != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// A game showed `chapter`: the story got there, so the chapters
    /// before it are seen too, as in the PoP2 port.
    pub fn see(&mut self, chapter: Chapter) {
        for &c in chapter.before().iter().chain([&chapter]) {
            self.0 |= 1 << c as u16;
        }
    }

    pub fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub fn iter(self) -> impl Iterator<Item = Chapter> {
        ALL.into_iter().filter(move |&c| self.contains(c))
    }

    /// A list such as "title, ultimatum, level 2". Unknown names are
    /// left out; a list read back keeps only what it says.
    pub fn parse(text: &str) -> Self {
        Self(
            text.split(',')
                .filter_map(Chapter::from_key)
                .fold(0, |bits, c| bits | 1 << c as u16),
        )
    }
}

impl std::fmt::Display for Chapters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let keys: Vec<&str> = self.iter().map(Chapter::key).collect();
        f.write_str(&keys.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_scene_of_a_game_is_a_chapter_in_order() {
        let interlude = |level, minutes| Scene::Interlude { level, minutes };
        assert_eq!(Chapter::at(Scene::Opening, 0), Some(Chapter::Title));
        assert_eq!(Chapter::at(Scene::Opening, 7), Some(Chapter::Title));
        assert_eq!(Chapter::at(Scene::Opening, 8), Some(Chapter::Ultimatum));
        assert_eq!(Chapter::at(Scene::Opening, 32), Some(Chapter::Ultimatum));
        assert_eq!(Chapter::at(Scene::Opening, 33), None);
        let levels = [2, 4, 6, 8, 9, 12];
        let chapters: Vec<_> = levels
            .iter()
            .map(|&l| Chapter::at(interlude(l, 30), 0).unwrap())
            .collect();
        assert_eq!(chapters, ALL[2..8]);
        assert_eq!(Chapter::at(interlude(12, 5), 0), Some(Chapter::LastMinutes));
        for chapter in ALL {
            let (first, _) = chapter.cues();
            assert_eq!(Chapter::at(chapter.scene(), first), Some(chapter));
            assert_eq!(Chapter::from_key(chapter.key()), Some(chapter));
            assert_eq!(
                chapter.number(),
                ALL.iter().position(|&c| c == chapter).unwrap() + 1
            );
        }
    }

    #[test]
    fn covers_are_sixteen_by_nine_inside_the_picture() {
        for chapter in ALL {
            let (_, left, top, width) = chapter.cover_at();
            assert_eq!(width % 16, 0, "{chapter:?}");
            assert!(left + width <= WIDTH && top + width * 9 / 16 <= HEIGHT);
        }
        let data = crate::data::fixture(&[]);
        let (width, height, rgb) = cover(&data, Chapter::Title).unwrap();
        assert_eq!((width, height, rgb.len()), (640, 360, 640 * 360 * 3));
    }

    #[test]
    fn seeing_a_chapter_opens_the_story_before_it() {
        let mut seen = Chapters::default();
        seen.see(Chapter::Messenger);
        assert_eq!(seen.iter().collect::<Vec<_>>(), ALL[..7]);
        seen.see(Chapter::TyrantFalls);
        assert!(!seen.contains(Chapter::FinalHour) && !seen.contains(Chapter::LastMinutes));
        let mut late = Chapters::default();
        late.see(Chapter::TimeRunsOut);
        assert_eq!(late.to_string(), "title, ultimatum, time up");
        assert_eq!(Chapters::parse(" time up,title,nonsense, ultimatum"), late);
        assert_eq!(
            Chapters::parse(&Chapters::EVERY.to_string()),
            Chapters::EVERY
        );
        assert!(Chapters::parse("").is_empty());
        assert_eq!(Chapters::EVERY.without(late).with(late), Chapters::EVERY);
    }
}
