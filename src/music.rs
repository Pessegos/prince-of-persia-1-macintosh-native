//! The Mac music driver sequences one MIDI track in blocks of 370 mono samples.
//! Keep its clock and voice allocation independent of the host audio callback.
use crate::{audio::Sound, resource::Resources};
use std::collections::BTreeMap;

const BLOCK: usize = 370;
const RATE_NUM: u64 = 244800;
const RATE_DEN: u64 = 11;
const MAX_VOICES: usize = 8;

#[derive(Debug, Default)]
pub struct Music {
    songs: BTreeMap<i16, Song>,
    instruments: BTreeMap<u8, Instrument>,
}

#[derive(Debug)]
struct Instrument {
    sample: i16,
    transpose: i16,
    interpolate: bool,
}

#[derive(Debug)]
struct Song {
    half_rate: bool,
    voices: usize,
    release: u8,
    interpolate: bool,
    events: Vec<Event>,
    blocks: u32,
}

#[derive(Debug, Clone, Copy)]
struct Event {
    block: u32,
    channel: u8,
    program: u8,
    note: u8,
    on: bool,
}

impl Music {
    pub fn decode(app: &Resources<'_>) -> Result<Self, String> {
        let mut songs = BTreeMap::new();
        let mut instruments = BTreeMap::new();
        for (&(kind, id), &bytes) in app {
            match &kind {
                b"INST" => {
                    let program = u8::try_from(id).map_err(|_| "Invalid program")?;
                    if bytes.len() != 22 {
                        return Err(format!("Invalid INST {id}"));
                    }
                    let sample = i16::from_be_bytes([bytes[0], bytes[1]]);
                    let key = u16::from_be_bytes([bytes[2], bytes[3]]);
                    if key > 127 || !app.contains_key(&(*b"snd ", sample)) {
                        return Err(format!("Invalid instrument key or sample in INST {id}"));
                    }
                    instruments.insert(
                        program,
                        Instrument {
                            sample,
                            transpose: if key == 0 { 0 } else { 60 - key as i16 },
                            interpolate: bytes[6] & 0x80 == 0,
                        },
                    );
                }
                b"SONG" => {
                    let song =
                        Song::decode(id, bytes, app).map_err(|msg| format!("SONG {id}: {msg}"))?;
                    songs.insert(id, song);
                }
                _ => {}
            }
        }
        for (id, song) in &songs {
            if song
                .events
                .iter()
                .any(|e| e.on && !instruments.contains_key(&e.program))
            {
                return Err(format!("Missing instrument for SONG {id}"));
            }
        }
        Ok(Self { songs, instruments })
    }

    // The full arrangement is selected by default. Allow an explicit SONG ID
    // for the reduced arrangement, which can use a different MIDI track.
    fn arrangement(cue: i16) -> i16 {
        match cue {
            24..=57 => 2000 + cue,
            5024..=5057 => cue - 3000,
            _ => cue,
        }
    }

    /// Seconds until the end marker, including leading and trailing rests.
    pub fn duration(&self, cue: i16) -> Option<f64> {
        let song = self.songs.get(&Self::arrangement(cue))?;
        Some(f64::from(song.blocks) * (BLOCK as u64 * RATE_DEN) as f64 / RATE_NUM as f64)
    }

    pub fn start(&self, cue: i16, output_rate: u32) -> Option<Player> {
        let song = Self::arrangement(cue);
        self.songs.get(&song)?;
        if u64::from(output_rate) * RATE_DEN * (BLOCK as u64) < RATE_NUM {
            return None;
        }
        Some(Player {
            song,
            denominator: u64::from(output_rate) * RATE_DEN,
            phase: 0,
            block: 0,
            event: 0,
            buffer: [128; BLOCK],
            voices: [None; MAX_VOICES],
            ready: false,
            looping: false,
            done: false,
        })
    }
}

// MIDI delta times use a variable number of seven-bit groups, most significant first.
fn vlq(data: &mut &[u8]) -> Result<u32, &'static str> {
    let mut value = 0;
    for _ in 0..4 {
        let (&byte, rest) = data.split_first().ok_or("Missing MIDI length")?;
        *data = rest;
        value = value << 7 | u32::from(byte & 127);
        if byte < 128 {
            return Ok(value);
        }
    }
    Err("MIDI length overflow")
}

impl Song {
    fn decode(song_id: i16, bytes: &[u8], app: &Resources<'_>) -> Result<Self, &'static str> {
        if bytes.len() != 18 {
            return Err("Invalid song header");
        }
        let word = |i: usize| u16::from_be_bytes([bytes[i], bytes[i + 1]]);
        let id = word(0) as i16;
        let voices = usize::from(word(8));
        if !matches!(voices, 4 | 8) || word(10) != word(8) || word(6) != 0 {
            return Err("Unsupported voice count, gain or transposition");
        }
        let midi = app.get(&(*b"MIDI", id)).ok_or("Missing MIDI track")?;
        let (header, mut track) = midi.split_at_checked(22).ok_or("Missing MIDI header")?;
        if &header[..12] != b"MThd\0\0\0\x06\0\0\0\x01"
            || &header[14..18] != b"MTrk"
            || u32::from_be_bytes(header[18..22].try_into().unwrap()) as usize != track.len()
        {
            return Err("Expected one format 0 MIDI track");
        }
        let division = u16::from_be_bytes([header[12], header[13]]);
        if !(1..=0x7fff).contains(&division) {
            return Err("Invalid MIDI division");
        }

        // MDRV first truncates the number of blocks per quarter note, then
        // calculates the ticks per block in units of 1/64 of a MIDI tick.
        let interval = match word(4) {
            0 => 16667,
            t => u32::from(t),
        };
        let step = |tempo: u32| {
            (u32::from(division) * 64)
                .checked_div(tempo / interval)
                .filter(|&n| n != 0)
                .map(i64::from)
                .ok_or("Invalid MIDI tempo")
        };
        let mut increment = step(500000)?;
        let mut carry = 0i64;
        let mut block = 0i64;
        let mut running = 0u8;
        let mut programs: [u8; 16] = std::array::from_fn(|i| i as u8);
        let mut events = Vec::new();
        loop {
            let delta = vlq(&mut track)?;
            if delta != 0 {
                carry += i64::from(delta) * 64;
                if carry >= 0 {
                    let advance = carry / increment + 1;
                    block += advance;
                    carry -= advance * increment;
                    if block > 36000 {
                        return Err("MIDI track too long");
                    }
                }
            }
            let (&byte, rest) = track.split_first().ok_or("Missing MIDI event")?;
            if byte >= 128 {
                running = byte;
                track = rest;
            }
            if running == 0xff {
                let (&kind, rest) = track.split_first().ok_or("Missing MIDI meta event")?;
                track = rest;
                let len = vlq(&mut track)? as usize;
                let (payload, rest) = track
                    .split_at_checked(len)
                    .ok_or("Truncated MIDI meta event")?;
                track = rest;
                running = 0;
                match (kind, payload) {
                    (0x2f, []) if track.is_empty() && block > 0 => break,
                    (0x51, [a, b, c]) => increment = step(u32::from_be_bytes([0, *a, *b, *c]))?,
                    (0x2f | 0x51, _) => return Err("Invalid MIDI tempo or track end"),
                    _ => {}
                }
                continue;
            }
            let channel = running & 15;
            let program = &mut programs[usize::from(channel)];
            match (running >> 4, track) {
                (0xc, [value @ 0..=127, rest @ ..]) => {
                    *program = *value;
                    track = rest;
                }
                (0x8 | 0x9, [note @ 0..=127, velocity @ 0..=127, rest @ ..]) => {
                    events.push(Event {
                        block: block as u32,
                        channel,
                        program: *program,
                        note: *note,
                        on: running >> 4 == 9 && *velocity != 0,
                    });
                    track = rest;
                }
                _ => return Err("Unsupported or incomplete MIDI event"),
            }
        }
        Ok(Self {
            half_rate: (1000..2000).contains(&song_id),
            voices,
            release: bytes[13] & 63,
            interpolate: bytes[12] & 0x20 != 0,
            events,
            blocks: block as u32,
        })
    }
}

#[derive(Debug, Clone, Copy)]
struct Voice {
    event: Event,
    phase: u64,
    release: Option<u8>,
}

// Measured semitone ratios of MDRV 22, converted to its 16.16 sample step.
// The instrument's base key plays at the driver rate regardless of snd rate.
fn pitch(key: i16, half_rate: bool) -> u64 {
    const SCALE: [u64; 12] = [539, 571, 605, 641, 679, 719, 762, 807, 855, 906, 960, 1017];
    let key = key.clamp(0, 127) as usize;
    ((SCALE[key % 12] * 97271) << (key / 12 + usize::from(half_rate))) / (50 << 9)
}

impl Voice {
    fn render(&mut self, song: &Song, inst: &Instrument, sound: &Sound, sum: &mut [i32]) -> bool {
        let step = pitch(
            i16::from(self.event.note) + 60 - i16::from(sound.base_note) + inst.transpose,
            song.half_rate,
        );
        // The driver marks the last release block inactive before mixing it.
        // This takes the loop branch again for that one block.
        let sustain = sound
            .loop_range
            .as_ref()
            .filter(|r| self.release.unwrap_or(0) == 0 && r.len() >= 100);
        let end = sound.samples.len().saturating_sub(1);
        let reach = (self.phase >> 16) as usize + ((step * sum.len() as u64) >> 16) as usize;
        // At the end of a one-shot sample MDRV switches to whole samples
        // for the entire block, even if the song uses interpolation.
        let last = sustain.is_none() && reach >= end;
        for out in sum {
            let mut index = (self.phase >> 16) as usize;
            if let Some(range) = sustain
                && index >= range.end
            {
                self.phase -= (range.len() as u64) << 16;
                index -= range.len();
            }
            let Some(&[a, b]) = sound
                .samples
                .get(index..)
                .and_then(|s| s.first_chunk::<2>())
            else {
                return false;
            };
            let sample = if song.interpolate
                && inst.interpolate
                && !last
                && !sustain.is_some_and(|range| reach >= range.end && index + 1 == range.end)
            {
                let f = ((self.phase >> 8) & 255) as i32;
                ((i32::from(a) * (256 - f) + 127) >> 8) + ((i32::from(b) * f + 128) >> 8)
            } else {
                i32::from(a)
            };
            *out += sample - 128;
            self.phase += step;
        }
        if let Some(left) = &mut self.release {
            if *left == 0 {
                return false;
            }
            *left -= 1;
        }
        !last
    }
}

#[derive(Debug, Clone)]
pub struct Player {
    song: i16,
    denominator: u64,
    phase: u64,
    block: u32,
    event: usize,
    buffer: [u8; BLOCK],
    voices: [Option<Voice>; MAX_VOICES],
    ready: bool,
    looping: bool,
    done: bool,
}

impl Player {
    pub fn finished(&self) -> bool {
        self.done
    }
    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    fn trigger(&mut self, event: Event, song: &Song) {
        let voices = &mut self.voices[..song.voices];
        let matches = |v: &Voice| v.event.note == event.note && v.event.channel == event.channel;
        if !event.on {
            for voice in voices.iter_mut().flatten().filter(|v| matches(v)) {
                voice.release = Some(song.release);
            }
            return;
        }
        let slot = voices
            .iter()
            .position(|v| {
                v.is_some_and(|v| {
                    v.release.is_some() && matches(&v) && v.event.program == event.program
                })
            })
            .or_else(|| voices.iter().position(Option::is_none))
            .or_else(|| {
                voices
                    .iter()
                    .position(|v| v.is_some_and(|v| v.release.is_some()))
            });
        if let Some(i) = slot {
            voices[i] = Some(Voice {
                event,
                phase: 0,
                release: None,
            });
        }
    }

    fn render(&mut self, song: &Song, music: &Music, sounds: &BTreeMap<i16, Sound>) {
        while let Some(&event) = song.events.get(self.event)
            && event.block == self.block
        {
            self.trigger(event, song);
            self.event += 1;
        }
        // MDRV 11 calculates half as many samples per update and repeats
        // each one twice. Its pitch table rounds after doubling the step.
        let repeat = if song.half_rate { 2 } else { 1 };
        let mut sum = [0; BLOCK];
        let sum = &mut sum[..BLOCK / repeat];
        for slot in &mut self.voices[..song.voices] {
            let Some(voice) = slot else { continue };
            let inst = &music.instruments[&voice.event.program];
            if !sounds
                .get(&inst.sample)
                .is_some_and(|s| voice.render(song, inst, s, sum))
            {
                *slot = None;
            }
        }
        for (out, value) in self.buffer.chunks_exact_mut(repeat).zip(sum) {
            out.fill((128 + value.div_euclid(song.voices as i32)) as u8);
        }
        self.ready = true;
    }

    /// Add this cue to the mono output, preserving previously mixed effects.
    pub fn mix(&mut self, music: &Music, sounds: &BTreeMap<i16, Sound>, output: &mut [f32]) {
        let Some(song) = music.songs.get(&self.song) else {
            self.done = true;
            return;
        };
        let block_length = self.denominator * BLOCK as u64;
        for out in output {
            if self.done {
                break;
            }
            if !self.ready {
                self.render(song, music, sounds);
            }
            let sample = self.buffer[(self.phase / self.denominator) as usize];
            *out += (f32::from(sample) - 128.0) / 128.0;
            self.phase += RATE_NUM;
            if self.phase >= block_length {
                self.phase -= block_length;
                self.ready = false;
                self.block += 1;
                if self.block == song.blocks {
                    if !self.looping {
                        self.done = true;
                        return;
                    }
                    self.block = 0;
                    self.event = 0;
                    self.voices.fill(None);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(track: &[u8]) -> Result<Music, String> {
        let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
        midi.extend((track.len() as u32).to_be_bytes());
        midi.extend(track);
        let mut inst = [0; 22];
        inst[1] = 2;
        let mut song = [0; 18];
        song[1] = 1;
        song[9] = 4;
        song[11] = 4;
        song[12] = 0x66;
        Music::decode(&Resources::from([
            ((*b"SONG", 2025), song.as_slice()),
            ((*b"SONG", 1025), song.as_slice()),
            ((*b"MIDI", 1), midi.as_slice()),
            ((*b"INST", 0), inst.as_slice()),
            ((*b"snd ", 2), &[][..]),
        ]))
    }

    fn tone() -> BTreeMap<i16, Sound> {
        BTreeMap::from([(
            2,
            Sound {
                samples: vec![192; 2048],
                rate: 11127.0,
                loop_range: None,
                base_note: 60,
            },
        )])
    }

    #[test]
    fn tempo_change_keeps_fractional_ticks_and_running_status_reuses_channel() {
        let music = fixture(&[
            0, 0xc1, 0, 0, 0x91, 60, 127, 17, 60, 0, 15, 0xff, 0x51, 3, 3, 0xd0, 0x90, 0x81, 0,
            0xff, 0x2f, 0,
        ])
        .unwrap();
        let song = &music.songs[&2025];
        assert_eq!(song.blocks, 6);
        assert_eq!(song.events.len(), 2);
        assert_eq!(song.events[0].channel, 1);
        assert_eq!(song.events[0].program, 0);
        assert!(!song.events[1].on);
        assert_eq!(song.events[1].block, 2);
        assert_eq!(music.duration(25), music.duration(5025));
        assert_eq!(music.duration(2025), Some(6.0 * 370.0 * 11.0 / 244800.0));
    }

    #[test]
    fn callbacks_preserve_phase_and_stop_exactly_at_track_end() {
        let music = fixture(&[0, 0x90, 60, 1, 17, 0xff, 0x2f, 0]).unwrap();
        let sounds = tone();
        let rate = 48000;
        let length = (music.duration(25).unwrap() * f64::from(rate)).ceil() as usize;
        let mut player = music.start(5025, rate).unwrap();
        let mut out = vec![0.25; length + 1];
        for chunk in out[..length - 1].chunks_mut(97) {
            player.mix(&music, &sounds, chunk);
        }
        assert!(!player.finished());
        player.mix(&music, &sounds, &mut out[length - 1..]);
        assert!(player.finished());
        assert!(out[..length].iter().all(|&x| x == 0.375));
        assert_eq!(out[length], 0.25);
        assert!(music.start(25, 0).is_none());
        assert!(music.start(26, rate).is_none());
    }

    #[test]
    fn looping_restarts_notes_and_accumulates_fractional_host_samples() {
        let music = fixture(&[0, 0x90, 60, 64, 17, 0xff, 0x2f, 0]).unwrap();
        let mut player = music.start(25, 44100).unwrap();
        let sounds = tone();
        let length = music.duration(25).unwrap() * 44100.0;
        let mut out = vec![0.0; (3.0 * length).ceil() as usize];
        player.set_looping(true);
        let (first, last) = out.split_at_mut((2.0 * length).ceil() as usize);
        player.mix(&music, &sounds, first);
        assert!(!player.finished());
        player.set_looping(false);
        player.mix(&music, &sounds, last);
        assert!(player.finished());
        assert!(out.iter().all(|&x| x == 0.125));
    }

    #[test]
    fn reduced_arrangement_doubles_each_sample_without_changing_track_length() {
        let music = fixture(&[0, 0x90, 60, 127, 17, 0xff, 0x2f, 0]).unwrap();
        let mut sounds = tone();
        sounds.get_mut(&2).unwrap().samples = [64, 128, 192, 128].repeat(BLOCK);
        let mut player = music.start(1025, 48000).unwrap();
        player.render(&music.songs[&1025], &music, &sounds);
        assert_eq!(player.buffer[..4], [112, 112, 144, 144]);
        assert_eq!(music.duration(1025), music.duration(2025));
        assert_eq!(pitch(61, true), 138854);
        assert_eq!(pitch(62, true), 147122);
        assert_eq!(pitch(66, true), 185301);
    }

    #[test]
    fn interpolation_stops_for_the_last_block_of_a_sample() {
        let music = fixture(&[0, 0x90, 48, 127, 17, 0xff, 0x2f, 0]).unwrap();
        let mut player = music.start(25, 48000).unwrap();
        let mut sounds = tone();
        sounds.get_mut(&2).unwrap().samples = [64, 192].repeat(BLOCK / 2);
        let song = &music.songs[&2025];
        player.render(song, &music, &sounds);
        assert_eq!(player.buffer[..4], [112, 128, 144, 128]);
        player.block += 1;
        player.render(song, &music, &sounds);
        assert_eq!(player.buffer[..4], [144, 144, 112, 112]);
        assert!(player.voices[0].is_none());
    }

    #[test]
    fn held_notes_loop_but_released_notes_play_the_tail() {
        let mut music = fixture(&[0, 0x90, 60, 127, 1, 0x80, 60, 0, 50, 0xff, 0x2f, 0]).unwrap();
        music.songs.get_mut(&2025).unwrap().release = 1;
        let mut player = music.start(25, 48000).unwrap();
        let mut sounds = tone();
        let sound = sounds.get_mut(&2).unwrap();
        sound.loop_range = Some(0..200);
        sound.samples[200..].fill(64);
        let song = &music.songs[&2025];
        player.render(song, &music, &sounds);
        assert_eq!(player.buffer, [144; BLOCK]);
        player.block += 1;
        player.render(song, &music, &sounds);
        assert_eq!(player.buffer[29], 144);
        assert_eq!(player.buffer[30], 112);
        player.block += 1;
        player.render(song, &music, &sounds);
        assert_eq!(player.buffer[0], 112);
        assert!(player.voices[0].is_none());
    }

    #[test]
    fn malformed_tracks_and_missing_instruments_are_rejected() {
        for track in [
            &[0x80, 0x80, 0x80, 0x80][..],
            &[0, 0xff, 0x51, 3, 0, 0, 0],
            &[0, 0xff, 0x51, 3, 1],
            &[0, 0x90, 60],
            &[0, 60, 64],
            &[0, 0x91, 60, 64, 1, 0xff, 0x2f, 0],
            &[0, 0xff, 0x2f, 0],
        ] {
            assert!(fixture(track).is_err());
        }
    }
}
