//! Original Macintosh bitmap lettering and messages below the playfield.
use crate::{
    data::GameData,
    game::{Game, Status},
    occlusion::Clip,
    screen::{FULL, Screen, WIDTH},
    timing::Clock,
};

#[derive(Clone, Copy, Debug, Default)]
struct Glyph {
    start: usize,
    width: usize,
    offset: i16,
    advance: i16,
}

#[derive(Clone, Debug, Default)]
pub struct Font {
    bitmap: Vec<u8>,
    stride: usize,
    ascent: i16,
    glyphs: Vec<Glyph>,
    /// Lowercase letters have their own glyphs; otherwise text is drawn in
    /// capitals, as the game does.
    cased: bool,
    /// Characters drawn with another one's glyph.
    aliases: Vec<(char, char)>,
}

impl Font {
    /// Decode the one-bit strike, location table and offset/width table of
    /// FONT 25616. QuickDraw measures advances independently of ink bounds.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let header = bytes.first_chunk::<26>().ok_or("Missing FONT header")?;
        let word = |i: usize| u16::from_be_bytes([header[i], header[i + 1]]);
        let first = usize::from(word(2));
        let last = usize::from(word(4));
        let kern = word(8) as i16;
        let height = usize::from(word(14));
        let ascent = word(18) as i16;
        let stride = usize::from(word(24)) * 2;
        if word(0) & !3 != 0x9000
            || first > last
            || last > 255
            || stride == 0
            || height == 0
            || height > 256
            || ascent < 0
            || ascent as usize > height
        {
            return Err("Invalid Macintosh bitmap font".into());
        }
        let count = last - first + 2; // The last entry is the missing character.
        let locations = 26 + stride * height;
        let metrics = 16 + 2 * usize::from(word(16));
        if locations + 2 * (count + 1) > metrics || metrics + 2 * count > bytes.len() {
            return Err("Invalid FONT tables".into());
        }
        let mut glyphs = vec![Glyph::default(); 256];
        let mut missing = [true; 256];
        let read_location = |i: usize| {
            let at = locations + 2 * i;
            usize::from(u16::from_be_bytes([bytes[at], bytes[at + 1]]))
        };
        for i in 0..count {
            let start = read_location(i);
            let end = read_location(i + 1);
            if start > end || end > stride * 8 {
                return Err("Invalid FONT glyph bounds".into());
            }
            let at = metrics + 2 * i;
            let (offset, advance) = (bytes[at], bytes[at + 1]);
            if (offset, advance) == (255, 255) {
                continue;
            }
            let glyph = Glyph {
                start,
                width: end - start,
                offset: kern
                    .checked_add(i16::from(offset))
                    .ok_or("Invalid FONT bearing")?,
                advance: i16::from(advance),
            };
            if i + 1 == count {
                for (slot, absent) in glyphs.iter_mut().zip(missing) {
                    if absent {
                        *slot = glyph;
                    }
                }
            } else {
                glyphs[first + i] = glyph;
                missing[first + i] = false;
            }
        }
        Ok(Self {
            bitmap: bytes[26..locations].to_vec(),
            stride,
            ascent,
            glyphs,
            ..Self::default()
        })
    }

    /// A cased face from a strike drawn in code: each glyph's character,
    /// first column, width and advance. Other characters use '?'.
    pub fn from_strike(
        bitmap: Vec<u8>,
        stride: usize,
        ascent: i16,
        glyphs: &[(char, usize, usize, i16)],
        space: i16,
    ) -> Self {
        let mut table = vec![Glyph::default(); 256];
        for &(c, start, width, advance) in glyphs {
            if let Some(slot) = table.get_mut(c as usize) {
                *slot = Glyph {
                    start,
                    width,
                    offset: 0,
                    advance,
                };
            }
        }
        let missing = table[usize::from(b'?')];
        for (code, slot) in table.iter_mut().enumerate() {
            if slot.advance == 0 && code != usize::from(b' ') {
                *slot = missing;
            }
        }
        table[usize::from(b' ')] = Glyph {
            advance: space,
            ..Glyph::default()
        };
        Self {
            bitmap,
            stride,
            ascent,
            glyphs: table,
            cased: true,
            aliases: Vec::new(),
        }
    }

    /// Draw lowercase letters with their own glyphs. PoP2's menu face puts
    /// a trademark sign where '+' would be, so '+' borrows the hyphen.
    pub fn keep_case(&mut self) {
        self.cased = true;
        self.aliases.push(('+', '-'));
    }

    fn glyph(&self, c: char) -> Glyph {
        let c = self
            .aliases
            .iter()
            .find(|(from, _)| *from == c)
            .map_or(c, |&(_, to)| to);
        let letter = match c {
            'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Æ' => 'A',
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'æ' => 'a',
            'Ç' => 'C',
            'ç' => 'c',
            'È' | 'É' | 'Ê' | 'Ë' => 'E',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'Ì' | 'Í' | 'Î' | 'Ï' => 'I',
            'ì' | 'í' | 'î' | 'ï' | 'ı' => 'i',
            'Ñ' => 'N',
            'ñ' => 'n',
            'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Œ' => 'O',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'œ' => 'o',
            'Ù' | 'Ú' | 'Û' | 'Ü' => 'U',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'Ÿ' => 'Y',
            'ÿ' => 'y',
            '‘' | '’' => '\'',
            '“' | '”' => '"',
            '–' | '—' => '-',
            '\u{a0}' => ' ',
            // FONT 25616 puts these three symbols in ASCII slots.
            // The high Mac Roman slots themselves have no ink.
            '•' if !self.cased => '@',
            '®' if !self.cased => ']',
            '©' if !self.cased => '^',
            c if c.is_ascii_graphic() || c == ' ' => c,
            _ => '?',
        };
        // The game calls UprString before measuring and drawing. Its strike
        // has capitals but no lowercase letters or accented Latin glyphs.
        let letter = if self.cased {
            letter
        } else {
            letter.to_ascii_uppercase()
        };
        self.glyphs
            .get(letter as usize)
            .copied()
            .unwrap_or_default()
    }

    pub fn width(&self, text: &str) -> i16 {
        text.chars()
            .fold(0i16, |w, c| w.saturating_add(self.glyph(c).advance))
    }

    pub fn draw(&self, screen: &mut Screen, x: i16, baseline: i16, text: &str, colour: u8) {
        self.draw_clipped(screen, x, baseline, text, colour, FULL);
    }

    pub(crate) fn draw_clipped(
        &self,
        screen: &mut Screen,
        x: i16,
        baseline: i16,
        text: &str,
        colour: u8,
        clip: Clip,
    ) {
        if self.stride == 0 {
            return;
        }
        let rows = i32::from(clip.top.max(0))..i32::from(clip.bottom.min(FULL.bottom));
        let cols = i32::from(clip.left.max(0))..i32::from(clip.right.min(FULL.right));
        let mut pen = i32::from(x);
        let top = i32::from(baseline) - i32::from(self.ascent);
        for c in text.chars() {
            let glyph = self.glyph(c);
            let left = pen.saturating_add(i32::from(glyph.offset));
            pen = pen.saturating_add(i32::from(glyph.advance));
            if left >= cols.end || left + glyph.width as i32 <= cols.start {
                continue;
            }
            for (row, bits) in self.bitmap.chunks_exact(self.stride).enumerate() {
                let y = top + row as i32;
                if !rows.contains(&y) {
                    continue;
                }
                for col in 0..glyph.width {
                    let x = left + col as i32;
                    let bit = glyph.start + col;
                    if cols.contains(&x) && bits[bit / 8] & (0x80 >> (bit % 8)) != 0 {
                        screen.pixels[y as usize * WIDTH + x as usize] = colour;
                    }
                }
            }
        }
    }

    /// Rows from the top of the strike to the baseline.
    pub fn ascent(&self) -> i16 {
        self.ascent
    }

    /// Rows in the strike.
    pub fn height(&self) -> i16 {
        self.bitmap.len().checked_div(self.stride).unwrap_or(0) as i16
    }

    /// Every inked pixel of `text`, with its left edge at 0 and the top of
    /// the strike at row 0, for pictures that are not the game's screen.
    pub fn ink(&self, text: &str, mut plot: impl FnMut(i32, i32)) {
        if self.stride == 0 {
            return;
        }
        let mut pen = 0i32;
        for c in text.chars() {
            let glyph = self.glyph(c);
            let left = pen.saturating_add(i32::from(glyph.offset));
            pen = pen.saturating_add(i32::from(glyph.advance));
            for (row, bits) in self.bitmap.chunks_exact(self.stride).enumerate() {
                for col in 0..glyph.width {
                    let bit = glyph.start + col;
                    if bits[bit / 8] & (0x80 >> (bit % 8)) != 0 {
                        plot(left + col as i32, row as i32);
                    }
                }
            }
        }
    }

    pub fn center(&self, screen: &mut Screen, baseline: i16, text: &str, colour: u8) {
        self.draw(
            screen,
            (WIDTH as i16 - self.width(text)) / 2,
            baseline,
            text,
            colour,
        );
    }
}

#[derive(Clone, Debug, Default)]
pub struct Hud {
    level: u8,
    clock: Clock,
    message: String,
    steps: u8,
    time_pending: bool,
    dead: bool,
}

impl Hud {
    pub(crate) fn idle(&self) -> bool {
        self.steps == 0 && !self.time_pending
    }

    pub fn enter(&mut self, game: &Game) {
        *self = Self {
            level: game.number,
            clock: game.clock,
            ..Self::default()
        };
        self.show_level(game);
        self.time_pending = self.steps != 0;
    }

    pub fn show_level(&mut self, game: &Game) {
        let number = match game.number {
            1..=12 => game.number,
            13 => 12,
            _ => return,
        };
        // One-digit numbers occupy the left of the two-character field.
        self.message = format!("Level {number:<2}");
        self.steps = 24;
        self.time_pending = false;
    }

    pub fn saved(&mut self) {
        self.message = "Game Saved".into();
        self.steps = 15;
    }

    pub fn show_time(&mut self, game: &Game) {
        self.time_pending = true;
        if self.steps == 0 {
            self.display_time(game.clock);
        }
    }

    fn display_time(&mut self, clock: Clock) {
        self.steps = 24;
        self.time_pending = false;
        self.message = match clock.minutes() {
            0 => "Time has expired!".into(),
            1 => match clock.within_minute() / 12 {
                0 | 1 => {
                    self.steps = 12;
                    " 1 second left".into()
                }
                seconds => format!("{seconds:>2} seconds left"),
            },
            minutes => format!("{minutes:>2} minutes left"),
        };
    }

    /// Advance once per simulation step. Time reminders use the campaign
    /// clock and stay still when it is stopped.
    pub fn step(&mut self, game: &Game) {
        if self.level != game.number || (self.dead && game.status == Status::Playing) {
            let crossing = self.level == 12 && game.number == 13;
            self.enter(game);
            if crossing {
                self.steps = 0;
                self.time_pending = false;
            }
            return;
        }
        self.dead = game.status == Status::Dead;
        if self.dead {
            self.time_pending = false;
        }
        self.advance(game.clock);
    }

    fn advance(&mut self, clock: Clock) {
        if clock != self.clock {
            let minutes = clock.minutes();
            if minutes != self.clock.minutes() {
                if minutes < 5 || minutes.is_multiple_of(5) {
                    self.time_pending = true;
                }
            } else if minutes == 1 && clock.within_minute().is_multiple_of(12) {
                self.time_pending = true;
                self.steps = 0;
            }
            self.clock = clock;
        }
        if self.steps == 0 && self.time_pending {
            self.display_time(clock);
        }
        // CODE 4 checks the pending request before CODE 3 retires the
        // current message. One blank step separates the level and the time.
        self.steps = self.steps.saturating_sub(1);
    }

    pub fn render(&self, screen: &mut Screen, data: &GameData, game: &Game, paused: bool) {
        let text = if paused {
            "Paused..."
        } else if game.show_retry_prompt() {
            "Press any key to continue"
        } else if self.steps != 0 {
            &self.message
        } else {
            return;
        };
        // The colour game's text rectangle occupies the middle 300 pixels
        // between the health indicators. QuickDraw uses bottom - 1 as baseline.
        data.font.center(screen, 399, text, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{data::fixture, screen::HEIGHT};

    fn strike() -> Vec<u8> {
        // A straddles a byte boundary. B is absent and uses the missing glyph.
        let mut bytes = Vec::new();
        for word in [0x9000u16, 65, 66, 4, 0xffff, 0, 3, 2, 11, 2, 0, 0, 1] {
            bytes.extend(word.to_be_bytes());
        }
        bytes.extend([0x01, 0x80, 0x00, 0xc0]);
        for x in [7u16, 9, 9, 10] {
            bytes.extend(x.to_be_bytes());
        }
        bytes.extend([0, 4, 255, 255, 1, 2]);
        bytes
    }

    #[test]
    fn mac_roman_symbols_use_the_games_custom_slots() {
        let font = Font {
            glyphs: (0..256)
                .map(|start| Glyph {
                    start,
                    ..Glyph::default()
                })
                .collect(),
            ..Font::default()
        };
        for (c, slot) in [('•', '@'), ('®', ']'), ('©', '^'), ('\u{a0}', ' ')] {
            assert_eq!(font.glyph(c).start, slot as usize);
            assert_eq!(font.glyph(slot).start, slot as usize);
        }
    }

    #[test]
    fn advances_ink_offsets_and_fallback_are_independent() {
        let font = Font::decode(&strike()).unwrap();
        assert_eq!(font.width("áB"), 6);
        let mut screen = Screen::new([[0; 3]; 256]);
        font.draw(&mut screen, 1, 2, "aB", 9);
        assert_eq!(screen.pixels[..6], [9, 9, 1, 1, 1, 1]);
        assert_eq!(screen.pixels[WIDTH..WIDTH + 6], [1, 9, 1, 1, 1, 9]);
    }

    #[test]
    fn a_wipe_can_reveal_part_of_a_letter() {
        let mut screen = Screen::new([[0; 3]; 256]);
        let font = Font::decode(&strike()).unwrap();
        let clip = Clip { bottom: 1, ..FULL };
        font.draw_clipped(&mut screen, 1, 2, "A", 9, clip);
        assert_eq!(screen.pixels[..2], [9, 9]);
        assert_eq!(screen.pixels[WIDTH..WIDTH + 2], [1, 1]);
        font.draw_clipped(&mut screen, 1, 2, "A", 9, FULL);
        assert_eq!(screen.pixels[WIDTH..WIDTH + 2], [1, 9]);
    }

    #[test]
    fn drawing_clips_at_all_four_edges() {
        let mut screen = Screen::new([[0; 3]; 256]);
        let font = Font::decode(&strike()).unwrap();
        font.draw(&mut screen, 0, 1, "A", 3);
        font.draw(&mut screen, 640, 401, "A", 4);
        assert_eq!(screen.pixels[0], 3);
        assert_eq!(screen.pixels[WIDTH * HEIGHT - 1], 4);
        assert_eq!(screen.pixels.iter().filter(|&&c| c != 1).count(), 2);
    }

    #[test]
    fn rejects_bad_tables_before_drawing() {
        let mut bytes = strike();
        for len in 0..bytes.len() {
            assert!(Font::decode(&bytes[..len]).is_err());
        }
        bytes[31] = 11;
        assert!(Font::decode(&bytes).is_err());
        bytes[31] = 7;
        bytes[37] = 17;
        assert!(Font::decode(&bytes).is_err());
        bytes[37] = 10;
        bytes[17] = 10;
        assert!(Font::decode(&bytes).is_err());
    }

    #[test]
    fn level_and_clock_messages_follow_the_game_counter() {
        let game = Game::new(&fixture(&[102])).unwrap();
        let mut hud = Hud::default();
        hud.enter(&game);
        assert_eq!(hud.message, "Level 1 ");
        for _ in 0..24 {
            hud.step(&game);
        }
        assert_eq!(hud.steps, 0);
        hud.step(&game);
        assert_eq!(hud.message, "60 minutes left");
        assert_eq!(hud.steps, 23);
        hud.saved();
        assert_eq!(hud.steps, 15);
        for _ in 0..15 {
            hud.step(&game);
        }
        assert_eq!(hud.steps, 0);
    }

    #[test]
    fn level_thirteen_shares_the_label_and_skips_it_on_the_live_crossing() {
        let mut game = Game::new(&fixture(&[102])).unwrap();
        let mut hud = Hud::default();
        game.number = 12;
        hud.enter(&game);
        game.number = 13;
        hud.step(&game);
        assert_eq!(hud.steps, 0);
        hud.enter(&game);
        assert_eq!(hud.message, "Level 12");
        game.number = 14;
        hud.step(&game);
        assert_eq!(hud.steps, 0);
    }

    #[test]
    fn final_countdown_uses_twelve_steps_per_second() {
        let mut hud = Hud::default();
        hud.advance(Clock::from_steps(56 * 719));
        assert_eq!(hud.steps, 0);
        hud.advance(Clock::from_steps(55 * 719));
        assert_eq!(hud.message, "55 minutes left");
        hud.advance(Clock::from_steps(721));
        hud.advance(Clock::from_steps(720));
        hud.advance(Clock::from_steps(719));
        assert!(hud.time_pending);
        hud.advance(Clock::from_steps(708));
        assert_eq!(hud.message, "59 seconds left");
        hud.advance(Clock::from_steps(24));
        assert_eq!(hud.message, " 2 seconds left");
        hud.advance(Clock::from_steps(12));
        assert_eq!(hud.message, " 1 second left");
        assert_eq!(hud.steps, 11);
        for n in (0..12).rev() {
            hud.advance(Clock::from_steps(n));
        }
        assert_eq!(hud.message, "Time has expired!");
    }
}
