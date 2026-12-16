//! Animation tables in the Macintosh 1.0 application's DATA and ZERO resources.
//! The program uses offsets relative to the end of its global data (A5).
//! Keep those offsets as indices and interpret only the animation commands.

const GLOBAL_SIZE: usize = 0x69e8;
const PRINCE: usize = GLOBAL_SIZE - 0x556c;
const GUARD: usize = GLOBAL_SIZE - 0x4fc6;
const SCRIPT: usize = GLOBAL_SIZE - 0x0c7e;
const POINTERS: usize = GLOBAL_SIZE - 0x031c;
const SEQUENCES: usize = GLOBAL_SIZE - 0x0074;
const FRAME_BYTES: usize = 6;

#[derive(Clone, Debug)]
pub struct Animations {
    globals: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Frame {
    /// Index into the decoded shape table, including its unused slot zero.
    pub sprite: usize,
    /// Logical drawing bank. The Prince's normal bank is 2 (SHPD 400).
    pub bank: u8,
    pub sword: u8,
    pub dx: i8,
    pub dy: i8,
    pub flags: u8,
}

impl Frame {
    /// Registration point in the 640 by 400 colour display. The horizontal
    /// offset changes sign on a turn. Round to the original grid before
    /// doubling the coordinates for the colour graphics.
    pub fn anchor(self, x: i16, y: i16, left: bool) -> (i16, i16) {
        let dx = i16::from(self.dx);
        let x = if left { x - dx } else { x + dx };
        let adjust = i16::from((self.flags & 0x80 != 0) == left);
        let logical_x = 2 * x - 116 + adjust;
        (logical_x * 8 / 7 * 2, (y + i16::from(self.dy)) * 2)
    }

    /// Horizontal reference for column and edge tests, in simulation units.
    pub fn foot_x(self, x: i16, left: bool) -> i16 {
        let offset = i16::from(self.dx) - i16::from(self.flags & 31);
        if left { x - offset } else { x + offset }
    }
}

impl Animations {
    /// Fixed-size tables addressed relative to A5 in Macintosh 1.0.
    pub(crate) fn table(&self, distance_from_end: usize, len: usize) -> &[u8] {
        &self.globals[GLOBAL_SIZE - distance_from_end..][..len]
    }

    /// Sword shape and signed registration offsets for a character pose.
    pub fn sword(&self, pose: Frame) -> Option<(usize, i16, i16)> {
        if pose.sword == 0 || pose.sword > 63 {
            return None;
        }
        let entry = self.table(0x4ccc - 4 * usize::from(pose.sword), 4);
        (entry[0] != 255).then_some((
            usize::from(entry[0]) + 1,
            2 * i16::from(entry[1] as i8),
            2 * i16::from(entry[2] as i8),
        ))
    }

    pub fn parse(data: &[u8], zero: &[u8]) -> Result<Self, String> {
        let (words, data_tail) = data.as_chunks::<2>();
        let (counts, zero_tail) = zero.as_chunks::<2>();
        if !data_tail.is_empty() || !zero_tail.is_empty() {
            return Err("Odd DATA or ZERO length".into());
        }
        let mut globals = Vec::with_capacity(GLOBAL_SIZE);
        let mut runs = counts.iter();
        for word in words {
            globals.extend_from_slice(word);
            // Each zero word in DATA emits two zero bytes. ZERO gives the
            // number of *additional bytes* in that run, in big-endian order.
            if *word == [0, 0] {
                let run = runs.next().ok_or("Missing ZERO count")?;
                let count = u16::from_be_bytes(*run);
                globals.resize(globals.len() + usize::from(count), 0);
            }
            if globals.len() > GLOBAL_SIZE {
                return Err("DATA exceeds the Macintosh 1.0 global area".into());
            }
        }
        if globals.len() != GLOBAL_SIZE || runs.len() != 0 {
            return Err("Invalid DATA or ZERO length".into());
        }
        Ok(Self { globals })
    }

    /// Select a sequence by its game ID. Subsequent branches use the
    /// pointer table directly, without passing through this mapping again.
    pub fn start(&self, sequence: u8) -> Result<Cursor, String> {
        let index = self
            .globals
            .get(SEQUENCES + usize::from(sequence))
            .ok_or("Invalid sequence number")?;
        self.branch(*index)
    }

    fn branch(&self, index: u8) -> Result<Cursor, String> {
        let entry = POINTERS + 4 * usize::from(index);
        if index == 0 || entry >= SEQUENCES {
            return Err("Invalid sequence branch".into());
        }
        let offset = i32::from_be_bytes(self.globals[entry..entry + 4].try_into().unwrap());
        let next = GLOBAL_SIZE
            .checked_add_signed(offset as isize)
            .filter(|pos| (SCRIPT..POINTERS).contains(pos))
            .ok_or("Sequence pointer outside animation data")?;
        Ok(Cursor { next })
    }

    /// Prince animation frame. A missing image is explicitly encoded as FF.
    pub fn frame(&self, id: u8) -> Option<Frame> {
        self.geometry(PRINCE, id)
    }

    pub fn guard_frame(&self, id: u8) -> Option<Frame> {
        let index = match id {
            102..=106 => id - 79,
            149..=189 => id - 149,
            _ => return None,
        };
        self.geometry(GUARD, index)
    }

    fn geometry(&self, base: usize, id: u8) -> Option<Frame> {
        let pos = base + FRAME_BYTES * usize::from(id);
        if base == PRINCE && pos >= GUARD {
            return None;
        }
        let record = &self.globals[pos..pos + FRAME_BYTES];
        (record[0] != 0xff).then(|| Frame {
            sprite: usize::from(record[0]) + 1,
            bank: 2 + (record[1] >> 6),
            sword: record[1] & 63,
            dx: record[2] as i8,
            dy: record[3] as i8,
            flags: record[4],
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    /// Signed displacement in the current facing direction.
    MoveX(i8),
    MoveY(i8),
    Flip,
    Up,
    Down,
    Action(u8),
    Fall(i8, i8),
    Sound(u8),
    Shake(i8),
    NextLevel,
    Item(u8),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Step {
    pub frame: u8,
    pub commands: Vec<Command>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cursor {
    next: usize,
}

impl Cursor {
    fn byte(&mut self, animations: &Animations) -> Result<u8, String> {
        if self.next >= POINTERS {
            return Err("Truncated animation sequence".into());
        }
        let value = animations.globals[self.next];
        self.next += 1;
        Ok(value)
    }

    /// Execute through the next frame, preserving command order. A turn
    /// between two displacements affects the second displacement only.
    pub fn step(&mut self, animations: &Animations, feather: bool) -> Result<Step, String> {
        let mut cursor = *self;
        let mut commands = Vec::new();
        // Without a frame boundary, revisiting a bytecode position must loop.
        for _ in SCRIPT..POINTERS {
            let command = match cursor.byte(animations)? {
                opcode @ (0xff | 0xf7) => {
                    let branch = cursor.byte(animations)?;
                    if opcode == 0xff || feather {
                        cursor = animations.branch(branch)?;
                    }
                    continue;
                }
                0xfe => Command::Flip,
                0xfd => Command::Up,
                0xfc => Command::Down,
                0xfb => Command::MoveX(cursor.byte(animations)? as i8),
                0xfa => Command::MoveY(cursor.byte(animations)? as i8),
                0xf9 => Command::Action(cursor.byte(animations)?),
                0xf8 => Command::Fall(
                    cursor.byte(animations)? as i8,
                    cursor.byte(animations)? as i8,
                ),
                0xf6 => continue,
                0xf5 => Command::Shake(1),
                0xf4 => Command::Shake(-1),
                0xf3 => Command::Item(cursor.byte(animations)?),
                0xf2 => Command::Sound(cursor.byte(animations)?),
                0xf1 => Command::NextLevel,
                frame => {
                    *self = cursor;
                    return Ok(Step { frame, commands });
                }
            };
            commands.push(command);
        }
        Err("Animation loop without a frame".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Command::*;

    fn fixture(script: &[u8]) -> Animations {
        let mut globals = vec![0; GLOBAL_SIZE];
        globals[SCRIPT..SCRIPT + script.len()].copy_from_slice(script);
        globals[SEQUENCES + 1] = 2;
        for (index, offset) in [(2, 0), (3, 10)] {
            let at = POINTERS + index * 4;
            let relative = (SCRIPT + offset) as i32 - GLOBAL_SIZE as i32;
            globals[at..at + 4].copy_from_slice(&relative.to_be_bytes());
        }
        Animations { globals }
    }

    #[test]
    fn zero_run_lengths_are_additional_bytes() {
        let data = [1, 2, 0, 0, 3, 4];
        let count = (GLOBAL_SIZE as u16 - 6).to_be_bytes();
        let parsed = Animations::parse(&data, &count).unwrap();
        assert_eq!(&parsed.globals[..3], &[1, 2, 0]);
        assert_eq!(&parsed.globals[GLOBAL_SIZE - 3..], &[0, 3, 4]);
        for invalid in [
            &[][..],
            &[1],
            &[0, 2],
            &[0xff, 0xff],
            &[count[0], count[1], 0],
        ] {
            assert!(Animations::parse(&data, invalid).is_err());
        }
        assert!(Animations::parse(&data[..5], &count).is_err());
    }

    #[test]
    fn interprets_signed_commands_and_conditional_branches() {
        let anim = fixture(&[
            0xf9, 2, 0xfb, 5, 0xfe, 0xfb, 0xff, 0xf7, 3, 7, 0xf8, 0xfd, 6, 0xfa, 0xfc, 0xf0, 0xff,
            2,
        ]);
        let mut normal = anim.start(1).unwrap();
        let mut floating = normal;
        let first = normal.step(&anim, false).unwrap();
        assert_eq!(first.frame, 7);
        assert_eq!(first.commands, [Action(2), MoveX(5), Flip, MoveX(-1)]);
        let second = normal.step(&anim, false).unwrap();
        assert_eq!(second.frame, 240);
        assert_eq!(second.commands, [Fall(-3, 6), MoveY(-4)]);
        assert_eq!(normal.step(&anim, false).unwrap(), first);
        let alternate = floating.step(&anim, true).unwrap();
        assert_eq!(alternate.frame, 240);
        assert_eq!(
            alternate.commands,
            [first.commands, second.commands].concat()
        );
    }

    #[test]
    fn bad_sequences_fail_without_advancing_the_cursor() {
        let mut anim = fixture(&[0xff, 2]);
        assert!(anim.start(255).is_err());
        assert!(anim.start(0).is_err());
        let mut cursor = anim.start(1).unwrap();
        let saved = cursor;
        assert!(cursor.step(&anim, false).is_err());
        assert_eq!(cursor, saved);
        anim.globals[SCRIPT + 1] = 255;
        assert!(cursor.step(&anim, false).is_err());
        anim.globals[POINTERS - 1] = 0xfb;
        assert!(Cursor { next: POINTERS - 1 }.step(&anim, false).is_err());
    }

    #[test]
    fn applies_registration_and_foot_offsets_in_both_directions() {
        let mut anim = fixture(&[]);
        anim.globals[PRINCE..PRINCE + 6].copy_from_slice(&[4, 0x43, 2, 0xff, 0x85, 0]);
        anim.globals[PRINCE + 6] = 0xff;
        let frame = anim.frame(0).unwrap();
        assert_eq!((frame.sprite, frame.bank, frame.sword), (5, 3, 3));
        assert_eq!(frame.anchor(70, 50, false), (64, 98));
        assert_eq!(frame.anchor(70, 50, true), (48, 98));
        assert_eq!(frame.foot_x(70, false), 67);
        assert_eq!(frame.foot_x(70, true), 73);
        assert_eq!(anim.frame(1), None);
        assert_eq!(anim.frame(241), None);
    }
}
