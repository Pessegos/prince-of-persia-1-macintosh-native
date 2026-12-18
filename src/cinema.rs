//! Title cards and animated scenes from the colour Macintosh version.
//! The picture changes every six TickCount ticks, five at DOS speed. Some cues also wait for
//! the music to finish or reach a particular position in the score.

use crate::{
    chapters::Chapter,
    data::GameData,
    graphics::ColourCycle,
    occlusion::Clip,
    screen::{FULL, Screen},
    sequence::{Animations, Command, Cursor, Frame},
    timing::Speed,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scene {
    Opening,
    Interlude { level: u8, minutes: u16 },
    Victory,
    TimeUp,
}

impl Scene {
    /// Level numbers refer to the room entered after the scene.
    pub fn before(level: u8, minutes: u16) -> Option<Self> {
        matches!(level, 2 | 4 | 6 | 8 | 9 | 12).then_some(Self::Interlude { level, minutes })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Picture {
    Black,
    Clear,
    Sky,
    Publisher,
    Designer,
    Title,
    Prologue,
    Chamber,
    Ultimatum,
    Credits,
    Scores,
    Epilogue,
}

#[derive(Clone, Copy, Debug)]
enum Effect {
    Cut,
    Fade { out: u8, incoming: u8 },
    WipeAcross,
    WipeDown,
}

impl Effect {
    const IN: Self = Self::Fade {
        out: 1,
        incoming: 8,
    };
    const OUT: Self = Self::Fade {
        out: 8,
        incoming: 1,
    };
    const CROSS: Self = Self::Fade {
        out: 8,
        incoming: 8,
    };
    const SLOW: Self = Self::Fade {
        out: 32,
        incoming: 32,
    };

    // The Mac changes the palette or copies one strip at a time, waiting
    // for a TickCount change between successive operations.
    fn duration(self) -> u8 {
        match self {
            Self::Cut => 0,
            Self::Fade { out, incoming } => out + incoming,
            Self::WipeAcross => 80,
            Self::WipeDown => 100,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
enum Wait {
    #[default]
    Frames,
    MusicEnd,
    MusicTick(u16),
}

#[derive(Clone, Debug)]
struct Performer {
    cursor: Cursor,
    frame: u8,
    x: u8,
    y: u8,
    left: bool,
    prince_bank: bool,
}

impl Performer {
    fn enter(
        a: &Animations,
        sequence: u8,
        x: u8,
        y: u8,
        left: bool,
        prince_bank: bool,
    ) -> Result<Self, String> {
        let mut actor = Self {
            cursor: a.start(sequence)?,
            frame: 0,
            x,
            y,
            left,
            prince_bank,
        };
        actor.advance(a)?;
        Ok(actor)
    }

    fn advance(&mut self, a: &Animations) -> Result<Option<i16>, String> {
        let step = self.cursor.step(a, false)?;
        let mut sound = None;
        for command in step.commands {
            match command {
                Command::MoveX(dx) => {
                    self.x =
                        self.x
                            .wrapping_add_signed(if self.left { dx.wrapping_neg() } else { dx })
                }
                Command::MoveY(dy) => self.y = self.y.wrapping_add_signed(dy),
                Command::Flip => self.left = !self.left,
                Command::Sound(1) => sound = Some(5023),
                _ => {}
            }
        }
        // Exiting on the right hides the actor for the rest of the shot.
        self.frame = if self.x >= 222 { 0 } else { step.frame };
        Ok(sound)
    }

    fn pose(&self, a: &Animations) -> Option<Frame> {
        if self.frame == 0 {
            return None;
        }
        if self.prince_bank {
            return a.frame(self.frame);
        }
        // The Princess and Jaffar share a third six-byte frame table.
        let entry = a.table(0x4ed0 - 6 * usize::from(self.frame), 6);
        (entry[0] != 255).then_some(Frame {
            sprite: usize::from(entry[0]) + 1,
            bank: 2 + (entry[1] >> 6),
            sword: 0,
            dx: entry[2] as i8,
            dy: entry[3] as i8,
            flags: entry[4],
        })
    }
}

#[derive(Clone, Debug, Default)]
struct Chamber {
    princess: Option<Performer>,
    visitor: Option<Performer>,
    flame: usize,
    glass: usize,
    sand: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Cinema {
    pub sounds: Vec<i16>,
    pub(crate) seed: u32,
    pub(crate) speed: Speed,
    pub(crate) colours: ColourCycle,
    scene: Scene,
    picture: Picture,
    previous: Picture,
    effect: Effect,
    ticks: u8,
    cue: u8,
    delay: u8,
    wait: Wait,
    music_ticks: u16,
    queued: Option<i16>,
    scores: bool,
    name_prompt: bool,
    chamber: Chamber,
    flash_frame: Option<Chamber>,
    flash: u8,
    done: bool,
    /// A chapter of a longer scene fades out before this cue.
    end: Option<u8>,
}

impl Cinema {
    /// One chapter on its own, as the Cutscene Viewer replays it: the
    /// victory leaves out the Hall of Fame.
    pub fn chapter(chapter: Chapter) -> Self {
        let mut cinema = Self::start(chapter.scene());
        (cinema.cue, cinema.end) = chapter.cues();
        cinema
    }

    pub fn set_speed(&mut self, speed: Speed) {
        self.speed = speed;
    }

    /// The chapter on screen, if this part of the scene is one.
    pub fn showing(&self) -> Option<Chapter> {
        Chapter::at(self.scene, self.cue.saturating_sub(1))
    }

    pub fn start(scene: Scene) -> Self {
        Self {
            scene,
            sounds: Vec::new(),
            seed: 0x1234_5678,
            speed: Speed::Macintosh,
            colours: ColourCycle::default(),
            picture: Picture::Black,
            previous: Picture::Black,
            effect: Effect::Cut,
            ticks: 0,
            cue: 0,
            delay: 0,
            wait: Wait::Frames,
            music_ticks: 0,
            queued: None,
            scores: false,
            name_prompt: false,
            chamber: Chamber::default(),
            flash_frame: None,
            flash: 0,
            done: false,
            end: None,
        }
    }

    pub fn enable_scores(&mut self, display: bool) {
        self.scores = display;
    }

    pub(crate) fn take_name_prompt(&mut self) -> bool {
        std::mem::take(&mut self.name_prompt)
    }

    /// The caller supplies the six saved names and times over this card.
    pub fn show_scores(&self) -> bool {
        self.picture == Picture::Scores
    }

    // CODE 3, $0e8c draws the score text before the wipe starts. Reveal
    // the same strip of the card and the lettering on each TickCount tick.
    pub(crate) fn picture_clip(&self) -> Clip {
        let elapsed = i16::from(self.effect.duration().saturating_sub(self.ticks));
        match self.effect {
            Effect::WipeAcross => Clip {
                right: elapsed * 8,
                ..FULL
            },
            Effect::WipeDown => Clip {
                bottom: elapsed * 4,
                ..FULL
            },
            _ => FULL,
        }
    }

    fn picture(&mut self, picture: Picture, effect: Effect) {
        self.previous = self.picture;
        self.picture = picture;
        self.effect = effect;
    }

    fn play(&mut self, cue: i16) {
        self.sounds.push(cue);
        self.music_ticks = 0;
    }

    /// Advance one 60 Hz tick. The last picture stays available until the
    /// caller switches to another scene or starts the next level.
    pub fn tick(&mut self, data: &GameData, audio_busy: bool) -> Result<bool, String> {
        if self.done {
            return Ok(true);
        }
        self.music_ticks = self.music_ticks.saturating_add(1);
        if self.ticks > 0 {
            self.flash_frame = None;
            self.ticks -= 1;
            return Ok(false);
        }
        if matches!(self.scene, Scene::Interlude { .. }) && self.picture == Picture::Clear {
            self.done = true;
            return Ok(true);
        }
        let chamber = self.picture == Picture::Chamber;
        self.effect = Effect::Cut;
        let waiting = audio_busy
            && match self.wait {
                Wait::Frames => false,
                Wait::MusicEnd => true,
                Wait::MusicTick(target) => self.music_ticks < target,
            };
        if self.delay > 0 {
            self.delay -= 1;
        } else if !waiting {
            self.wait = Wait::Frames;
            let cue = self.cue;
            self.cue += 1;
            let a = &data.animations;
            self.delay = if self.end == Some(cue) {
                // The next part of the scene would begin here. Fade out,
                // then take the scene's own last cue, past all the others.
                self.end = None;
                self.cue = u8::MAX - 1;
                self.picture(Picture::Clear, Effect::OUT);
                0
            } else {
                match self.scene {
                    Scene::Opening => self.opening(a, cue)?,
                    Scene::Victory => self.victory(a, cue)?,
                    Scene::TimeUp => self.time_up(cue),
                    Scene::Interlude { level, minutes } => {
                        self.interlude(a, level, minutes, cue)?
                    }
                }
            };
        }
        if self.flash > 0 {
            // The palette changes one tick before the new picture appears.
            // Retain the outgoing poses so a redraw repeats the same flash.
            self.flash_frame = Some(self.chamber.clone());
            self.flash -= 1;
            self.chamber.glass = 1;
        }
        if chamber && self.picture == Picture::Chamber {
            for actor in [&mut self.chamber.visitor, &mut self.chamber.princess]
                .into_iter()
                .flatten()
            {
                if actor.frame != 0
                    && let Some(snd) = actor.advance(&data.animations)?
                {
                    self.queued = Some(snd);
                }
            }
            // Only the most recent footstep survives a music cue.
            if !audio_busy && let Some(snd) = self.queued.take() {
                self.play(snd);
            }
        }
        // The last update belongs to the outgoing chamber even when its
        // script has already switched to a blank frame.
        if chamber {
            self.colours.advance(&data.palette, &mut self.seed);
        }
        if self.picture == Picture::Chamber {
            self.chamber.flame = (self.chamber.flame + 1) % 3;
            self.chamber.sand = self.chamber.sand.map(|s| (s + 1) % 3);
        }
        self.ticks = self.effect.duration().max(self.speed.ticks(false)) - 1;
        Ok(self.done)
    }

    fn until_music_ends(&mut self, frames: u8) -> u8 {
        self.wait = Wait::MusicEnd;
        frames
    }

    fn until_music_tick(&mut self, frames: u8, target: u16) -> u8 {
        self.wait = Wait::MusicTick(target);
        frames
    }

    fn princess(&mut self, a: &Animations, sequence: u8) -> Result<(), String> {
        self.chamber
            .princess
            .as_mut()
            .ok_or("Missing Princess")?
            .cursor = a.start(sequence)?;
        Ok(())
    }

    fn visitor(&mut self, a: &Animations, sequence: u8) -> Result<(), String> {
        self.chamber
            .visitor
            .as_mut()
            .ok_or("Missing visitor")?
            .cursor = a.start(sequence)?;
        Ok(())
    }

    // The delays below count *additional* animation steps after each cue.
    // The two title sequences surround Jaffar's visit to the chamber.
    fn opening(&mut self, a: &Animations, cue: u8) -> Result<u8, String> {
        use Effect::*;
        use Picture::*;
        Ok(match cue {
            0 => 0,
            1 => {
                self.picture(Sky, Effect::CROSS);
                0
            }
            2 => {
                self.play(5054);
                self.until_music_tick(5, 242)
            }
            3 => {
                self.picture(Publisher, Cut);
                17
            }
            4 => {
                self.picture(Sky, Cut);
                self.until_music_tick(5, 499)
            }
            5 => {
                self.picture(Designer, Cut);
                25
            }
            6 => {
                self.picture(Sky, Cut);
                self.until_music_tick(15, 968)
            }
            7 => {
                self.picture(Title, Cut);
                self.until_music_ends(35)
            }
            8 => {
                self.picture(Prologue, WipeAcross);
                0
            }
            9 => {
                self.play(5055);
                self.until_music_ends(75)
            }
            10 => {
                self.picture(Chamber, Effect::CROSS);
                self.chamber.princess = Some(Performer::enter(a, 94, 120, 166, true, false)?);
                1
            }
            11 => {
                self.play(5050);
                self.chamber.visitor = Some(Performer::enter(a, 95, 198, 166, true, false)?);
                2
            }
            12 => self.until_music_ends(5),
            13 => 5,
            14 => {
                self.play(5051);
                self.until_music_ends(1)
            }
            15 => {
                self.play(5053);
                3
            }
            16 => {
                self.princess(a, 98)?;
                5
            }
            17 => {
                self.visitor(a, 96)?;
                6
            }
            18 => {
                self.visitor(a, 97)?;
                4
            }
            19 => 6,
            20 => {
                self.visitor(a, 96)?;
                30
            }
            21 => {
                self.visitor(a, 97)?;
                self.until_music_tick(16, 835)
            }
            22 => {
                self.visitor(a, 102)?;
                1
            }
            23 => {
                self.princess(a, 99)?;
                self.until_music_tick(17, 950)
            }
            24 => {
                self.flash = 5;
                self.until_music_ends(9)
            }
            25 => {
                self.visitor(a, 100)?;
                self.play(5056);
                self.chamber.sand = Some(0);
                6
            }
            26 => 24,
            27 => {
                self.chamber.glass = 2;
                self.until_music_tick(9, 350)
            }
            28 => {
                self.princess(a, 113)?;
                self.until_music_ends(28)
            }
            29 => {
                self.picture(Clear, Effect::OUT);
                0
            }
            30 => 0,
            31 => {
                self.picture(Ultimatum, Effect::CROSS);
                0
            }
            32 => {
                self.play(5052);
                self.until_music_ends(100)
            }
            33 => {
                self.picture(Title, Effect::SLOW);
                60
            }
            34 => {
                self.picture(Credits, WipeDown);
                45
            }
            35 => {
                if !self.scores {
                    self.cue += 1;
                }
                0
            }
            36 => {
                self.picture(Scores, WipeDown);
                50
            }
            37 => 0,
            _ => {
                self.picture(Picture::Clear, Effect::Cut);
                self.done = true;
                0
            }
        })
    }

    fn interlude(
        &mut self,
        a: &Animations,
        level: u8,
        minutes: u16,
        cue: u8,
    ) -> Result<u8, String> {
        if cue == 0 {
            self.chamber.glass = hourglass(minutes);
            self.chamber.sand = Some(0);
            let mouse = matches!(level, 8 | 9);
            self.picture(
                Picture::Chamber,
                if mouse { Effect::CROSS } else { Effect::IN },
            );
            self.queued = match level {
                8 => None,
                9 => Some(5035),
                12 if minutes <= 5 => Some(5040),
                _ => Some(5027),
            };
            let (sequence, x, y, left) = match level {
                4 => (103, 93, 166, true),
                8 => (110, 131, 169, true),
                9 => (94, 144, 169, false),
                12 if minutes <= 5 => (94, 146, 166, true),
                _ => (94, 120, 166, false),
            };
            self.chamber.princess = Some(Performer::enter(a, sequence, x, y, left, false)?);
        }
        Ok(match (level, cue) {
            (8, 0) => {
                self.chamber.visitor = Some(Performer::enter(a, 106, 144, 166, true, true)?);
                20
            }
            (8, 1) => {
                self.play(5035);
                self.visitor(a, 107)?;
                20
            }
            (8, 2) => {
                self.princess(a, 111)?;
                30
            }
            (8, 3) => self.until_music_ends(0),
            (9, 0) => 0,
            (9, 1) => {
                self.chamber.visitor = Some(Performer::enter(a, 105, 210, 166, true, true)?);
                5
            }
            (9, 2) => {
                self.princess(a, 112)?;
                9
            }
            (9, 3) => {
                self.visitor(a, 114)?;
                self.until_music_ends(58)
            }
            (12, 0) if minutes <= 5 => 2,
            (12, 1) if minutes <= 5 => {
                self.princess(a, 98)?;
                self.until_music_ends(24)
            }
            (_, 0) => self.until_music_ends(75),
            _ => {
                self.picture(Picture::Clear, Effect::OUT);
                0
            }
        })
    }

    fn victory(&mut self, a: &Animations, cue: u8) -> Result<u8, String> {
        use Effect::*;
        use Picture::*;
        Ok(match cue {
            0 => {
                self.picture(Chamber, Cut);
                self.chamber.princess = Some(Performer::enter(a, 109, 118, 164, true, false)?);
                self.queued = Some(5026);
                4
            }
            1 => {
                self.chamber.visitor = Some(Performer::enter(a, 1, 198, 164, true, true)?);
                12
            }
            2 => {
                self.princess(a, 108)?;
                4
            }
            3 => {
                self.visitor(a, 13)?;
                1
            }
            4 => {
                self.chamber.visitor = None;
                self.until_music_ends(39)
            }
            5 => {
                self.chamber.visitor = Some(Performer::enter(a, 105, 208, 164, true, true)?);
                14
            }
            6 => {
                self.visitor(a, 101)?;
                41
            }
            7 => {
                self.picture(Clear, Effect::OUT);
                0
            }
            8 => {
                self.picture(Epilogue, Effect::CROSS);
                0
            }
            9 => {
                self.play(5057);
                self.until_music_tick(150, 1400)
            }
            10 => {
                if !self.scores {
                    self.cue += 3;
                }
                0
            }
            11 => {
                self.picture(Scores, Cut);
                2
            }
            // CODE 3 $26c2 opens the modal over the existing table.
            // The following cue redraws it with the new entry.
            12 => {
                self.name_prompt = true;
                1
            }
            13 => 90,
            14 => {
                self.picture(Sky, Cut);
                self.until_music_ends(60)
            }
            15 => {
                self.picture(Black, Effect::SLOW);
                20
            }
            _ => {
                self.picture(Picture::Clear, Effect::Cut);
                self.done = true;
                0
            }
        })
    }

    fn time_up(&mut self, cue: u8) -> u8 {
        match cue {
            0 => {
                self.picture(Picture::Chamber, Effect::IN);
                self.chamber.glass = 7;
                self.queued = Some(5036);
                2
            }
            1 => self.until_music_ends(100),
            2 => {
                self.picture(Picture::Clear, Effect::OUT);
                0
            }
            3 => {
                self.picture(Picture::Black, Effect::Cut);
                30
            }
            _ => {
                self.picture(Picture::Clear, Effect::Cut);
                self.done = true;
                0
            }
        }
    }

    pub fn render(&self, data: &GameData, screen: &mut Screen) {
        use Effect::*;
        screen.palette = data.palette;
        self.colours.apply(&mut screen.palette);
        let elapsed = self.effect.duration().saturating_sub(self.ticks);
        let mut brightness = 256;
        let mut picture = self.picture;
        if let Fade { out, incoming } = self.effect {
            if elapsed <= out {
                picture = self.previous;
                brightness = 256 - 256 * u16::from(elapsed) / u16::from(out);
            } else {
                brightness = 256 * u16::from(elapsed - out) / u16::from(incoming);
            }
        }
        if matches!(self.effect, WipeAcross | WipeDown) {
            self.draw(data, screen, self.previous, FULL);
            self.draw(data, screen, picture, self.picture_clip());
        } else {
            self.draw(data, screen, picture, FULL);
        }
        self.colours
            .fade(&mut screen.palette, &data.palette_low, brightness);
        if self.flash_frame.is_some() {
            screen.palette[2] = screen.palette[7];
        }
    }

    fn draw(&self, data: &GameData, screen: &mut Screen, picture: Picture, clip: Clip) {
        use Picture::*;
        let colour = match picture {
            Prologue | Ultimatum => 23,
            Scores if self.scene == Scene::Victory => 16,
            Scores | Credits => 27,
            Epilogue => 16,
            Clear => 1,
            _ => 2,
        };
        screen.fill(
            crate::scenery::Fill {
                x: 0,
                y: 0,
                width: 640,
                height: 400,
                colour,
            },
            clip,
        );
        let mut blit = |bank, slot, x, y, mirror| {
            if let Some(sprite) = data.sprite(bank, slot) {
                screen.blit(sprite, x, y, mirror, clip);
            }
        };
        match picture {
            Black | Clear => return,
            Chamber => blit(950, 1, 0, 0, false),
            _ => blit(40, 1, 0, 0, false),
        }
        if matches!(picture, Sky | Publisher | Designer | Title) {
            blit(50, 1, 0, 0, false);
        }
        match picture {
            Publisher => blit(50, 2, 184, 212, false),
            Designer => blit(50, 3, 192, 244, false),
            Title => {
                blit(50, 4, 46, 214, false);
                blit(50, 5, 80, 368, false);
            }
            Prologue => blit(40, 2, 48, 50, false),
            Ultimatum => blit(40, 3, 48, 50, false),
            Credits => blit(40, 5, 48, 52, false),
            Scores => blit(50, 4, 46, 40, false),
            Epilogue => blit(40, 4, 48, 50, false),
            Chamber => {
                let chamber = self.flash_frame.as_ref().unwrap_or(&self.chamber);
                blit(960, 13 + chamber.flame, 156, 242, false);
                blit(960, 13 + (chamber.flame + 2) % 3, 580, 242, false);
                let mut actors = [&chamber.princess, &chamber.visitor];
                if matches!(self.scene, Scene::Interlude { level: 8 | 9, .. }) {
                    actors.reverse();
                }
                for actor in actors.into_iter().flatten() {
                    if let Some(pose) = actor.pose(&data.animations) {
                        let bank = match pose.bank {
                            2 => 400,
                            3 => 800,
                            4 if matches!(self.scene, Scene::Opening) => 850,
                            4 => 900,
                            _ => continue,
                        };
                        let (x, y) = pose.anchor(actor.x.into(), actor.y.into(), actor.left);
                        blit(bank, pose.sprite, x, y, !actor.left);
                    }
                }
                if chamber.glass > 0 {
                    blit(960, 2 + chamber.glass, 304, 336, false);
                }
                blit(960, 2, 480, 334, false);
                if let Some(sand) = chamber.sand {
                    blit(960, 10 + sand, 320, 328, false);
                }
            }
            Black | Clear | Sky => {}
        }
    }
}

fn hourglass(minutes: u16) -> usize {
    match minutes {
        0..=5 => 6,
        6..=16 => 5,
        17..=32 => 4,
        33..=64 => 3,
        _ => 2,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::fixture;

    #[test]
    fn interludes_use_the_incoming_level_and_remaining_minutes() {
        let levels: Vec<_> = (1..=14)
            .filter(|&level| Scene::before(level, 60).is_some())
            .collect();
        assert_eq!(levels, [2, 4, 6, 8, 9, 12]);
        assert_eq!(
            [5, 6, 16, 17, 32, 33, 64, 65].map(hourglass),
            [6, 5, 5, 4, 4, 3, 3, 2]
        );
    }

    #[test]
    fn dos_speed_shows_a_new_picture_every_five_ticks() {
        let data = fixture(&[]);
        for (speed, shortest) in [(Speed::Macintosh, 6), (Speed::Dos, 5)] {
            let mut film = Cinema::start(Scene::Opening);
            film.speed = speed;
            let mut gaps = Vec::new();
            let mut last = 0;
            for tick in 0..600 {
                if film.ticks == 0 {
                    gaps.push(tick - last);
                    last = tick;
                }
                film.tick(&data, false).unwrap();
            }
            // Fades and wipes still take their full time.
            assert_eq!(gaps[1..].iter().min(), Some(&shortest));
            assert!(gaps.iter().any(|&gap| gap > 6));
        }
    }

    #[test]
    fn credits_wait_for_the_music_marker_if_the_score_is_playing() {
        let data = fixture(&[]);
        for (busy, ticks) in [(true, 246), (false, 36)] {
            let mut film = Cinema::start(Scene::Opening);
            while film.sounds.is_empty() {
                film.tick(&data, false).unwrap();
            }
            assert_eq!(film.sounds, [5054]);
            for _ in 1..ticks {
                film.tick(&data, busy).unwrap();
                assert_eq!(film.picture, Picture::Sky);
            }
            film.tick(&data, busy).unwrap();
            assert_eq!(film.picture, Picture::Publisher);
        }
    }

    #[test]
    fn the_opening_splits_into_two_chapters_that_fade_out_on_their_own() {
        let data = fixture(&[]);
        let mut title = Cinema::chapter(Chapter::Title);
        let mut pictures = vec![];
        let mut ticks = 0;
        while !title.tick(&data, false).unwrap() {
            if pictures.last() != Some(&title.picture) {
                pictures.push(title.picture);
            }
            assert_eq!(title.showing().unwrap_or(Chapter::Title), Chapter::Title);
            ticks += 1;
            assert!(ticks < 2000);
        }
        use Picture::*;
        assert_eq!(
            pictures,
            [Black, Sky, Publisher, Sky, Designer, Sky, Title, Clear]
        );
        assert_eq!(title.sounds, [5054]);

        let mut ultimatum = Cinema::chapter(Chapter::Ultimatum);
        ultimatum.tick(&data, false).unwrap();
        assert_eq!(ultimatum.picture, Prologue);
        assert_eq!(ultimatum.showing(), Some(Chapter::Ultimatum));
        while ultimatum.sounds.is_empty() {
            ultimatum.tick(&data, false).unwrap();
        }
        assert_eq!(ultimatum.sounds, [5055]);
        // From the ultimatum's card it fades out, not to the second title.
        (ultimatum.cue, ultimatum.delay, ultimatum.ticks) = (31, 0, 0);
        let mut pictures = vec![];
        while !ultimatum.tick(&data, false).unwrap() {
            if pictures.last() != Some(&ultimatum.picture) {
                pictures.push(ultimatum.picture);
            }
        }
        assert_eq!(pictures, [Ultimatum, Clear]);
        assert!(!ultimatum.show_scores() && !ultimatum.take_name_prompt());
    }

    #[test]
    fn a_wipe_reveals_eight_columns_per_tick() {
        let data = fixture(&[]);
        let mut screen = Screen::new(data.palette);
        let mut film = Cinema::start(Scene::Opening);
        film.cue = 8;
        film.tick(&data, false).unwrap();
        film.render(&data, &mut screen);
        assert!(
            screen
                .pixels
                .as_chunks::<640>()
                .0
                .iter()
                .all(|row| row[..8] == [23; 8] && row[8] == 2)
        );
        for _ in 1..80 {
            film.tick(&data, false).unwrap();
        }
        film.render(&data, &mut screen);
        assert!(screen.pixels.iter().all(|&pixel| pixel == 23));
    }

    #[test]
    fn scores_follow_the_opening_wipe_and_appear_at_once_on_victory() {
        let data = fixture(&[]);
        let mut opening = Cinema::start(Scene::Opening);
        opening.cue = 36;
        for tick in 1..=100 {
            opening.tick(&data, false).unwrap();
            assert!(opening.show_scores());
            assert_eq!(opening.picture_clip().bottom, tick * 4);
        }

        let mut victory = Cinema::start(Scene::Victory);
        victory.cue = 11;
        victory.tick(&data, false).unwrap();
        assert!(victory.show_scores());
        assert_eq!(victory.picture_clip(), FULL);
    }

    #[test]
    fn a_performer_obeys_turns_offsets_and_the_right_exit() {
        let data = fixture(&[1, 0xfb, 4, 0xfe, 0xfb, 8, 2, 0xfb, 9, 3]);
        let a = &data.animations;
        let mut actor = Performer::enter(a, 7, 210, 166, true, true).unwrap();
        actor.advance(a).unwrap();
        assert_eq!((actor.frame, actor.x, actor.left), (2, 214, false));
        actor.advance(a).unwrap();
        assert_eq!((actor.frame, actor.x), (0, 223));
    }

    #[test]
    fn the_hourglass_appears_after_the_first_flash() {
        let mut data = fixture(&[]);
        data.palette[2] = [1; 3];
        data.palette[7] = [250; 3];
        let mut screen = Screen::new(data.palette);
        let mut film = Cinema::start(Scene::Opening);
        film.cue = 24;
        film.picture = Picture::Chamber;
        for i in 0..5 {
            let flame = film.chamber.flame;
            film.tick(&data, false).unwrap();
            let previous = film.flash_frame.as_ref().unwrap();
            assert_eq!(previous.glass, usize::from(i != 0));
            assert_eq!(previous.flame, flame);
            assert_ne!(film.chamber.flame, flame);
            for _ in 0..2 {
                film.render(&data, &mut screen);
                assert_eq!(screen.palette[2], [250; 3]);
            }
            for _ in 1..6 {
                film.tick(&data, false).unwrap();
                assert!(film.flash_frame.is_none());
                assert_eq!(film.chamber.glass, 1);
                film.render(&data, &mut screen);
                assert_eq!(screen.palette[2], [1; 3]);
            }
        }
        film.tick(&data, false).unwrap();
        assert!(film.flash_frame.is_none());
    }

    #[test]
    fn a_chamber_cycles_colours_on_picture_changes_including_the_last() {
        let data = fixture(&[]);
        let mut film = Cinema::start(Scene::TimeUp);
        film.seed = 0x5938_3c7d;
        film.tick(&data, false).unwrap();
        assert_eq!(film.picture, Picture::Chamber);
        for _ in 1..9 {
            film.tick(&data, false).unwrap();
            assert_eq!(film.seed, 0x5938_3c7d);
        }
        film.tick(&data, false).unwrap();
        assert_eq!(film.seed, 0x2d33_f450);
        film.ticks = 0;
        film.delay = 0;
        film.cue = 2;
        film.tick(&data, false).unwrap();
        assert_eq!(film.picture, Picture::Clear);
        assert_ne!(film.seed, 0x2d33_f450);
    }

    #[test]
    fn timeout_animates_while_waiting_for_the_end_of_the_music() {
        let data = fixture(&[]);
        let mut film = Cinema::start(Scene::TimeUp);
        for _ in 0..800 {
            assert!(!film.tick(&data, !film.sounds.is_empty()).unwrap());
        }
        assert_eq!(film.sounds, [5036]);
        assert_eq!(film.chamber.glass, 7);
        assert!(film.chamber.sand.is_none());
        let flame = film.chamber.flame;
        for _ in 0..6 {
            film.tick(&data, true).unwrap();
        }
        assert_ne!(film.chamber.flame, flame);
        assert!((0..220).any(|_| film.tick(&data, false).unwrap()));
        assert!(film.tick(&data, false).unwrap());
    }
}
