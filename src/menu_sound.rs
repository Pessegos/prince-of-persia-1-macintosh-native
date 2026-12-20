//! The menus' own sounds, as in the PoP2 port: a quiet plucked string, like a
//! santur's, when the choice moves and when something is pressed, a run of
//! notes when a new chapter opens, and a volume heard while it is being set.
//! They have channels of their own, so the paused game's sound stays as it was.
use crate::menu::Slider;
use pop1mac::{
    data::GameData,
    mixer::{Mixer, RATE},
    preferences::Preferences,
};
use sdl3::audio::AudioStreamOwner;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Note {
    /// Another choice, under the pointer or by the keys.
    Hover,
    /// Something pressed.
    Click,
    /// A chapter just opened in the Cutscene Viewer.
    Reveal,
}

/// D5, E flat 5, F sharp 5, G5 and A5, the scale the series' music leans on.
const SCALE: [f64; 5] = [587.33, 622.25, 739.99, 783.99, 880.0];
/// Quickly crossing a page plays a note now and then, not a rattle.
const SPACING: Duration = Duration::from_millis(180);
/// What a volume is heard by: the small potion's melody and a sword clash.
const MELODY: i16 = 5033;
const CLASH: i16 = 5010;
/// The melody's run is over in half a second, but its last note rings for two
/// more: too long for an answer to a press. It dies away by `MELODY_END`.
const MELODY_END: f64 = 1.0;
const MELODY_FADE: f64 = 0.3;

impl Note {
    const fn seconds(self) -> f64 {
        match self {
            Self::Hover => 0.05,
            Self::Click => 0.07,
            Self::Reveal => 1.3,
        }
    }

    /// The loudest sample, of full scale. The game plays at up to a quarter.
    const fn peak(self) -> f64 {
        match self {
            Self::Hover => 0.0075,
            Self::Click => 0.015,
            Self::Reveal => 0.09,
        }
    }

    fn samples(self) -> Vec<f32> {
        let mut out = vec![0.0; samples(self.seconds())];
        let mut lay = |start: f64, part: &[f64], gain: f64| {
            for (out, v) in out.iter_mut().skip(samples(start)).zip(part) {
                *out += v * gain;
            }
        };
        let count = samples(self.seconds());
        match self {
            // One string, damped at once, and the fingertip heard on it.
            Self::Hover => {
                lay(0.0, &tap(0.004, 1), 0.5);
                lay(0.0, &string(SCALE[4], count, 2, 0.96, 0.35), 1.0);
            }
            // The same touch a fifth lower and a little firmer.
            Self::Click => {
                lay(0.0, &tap(0.006, 3), 0.6);
                lay(0.0, &string(SCALE[0], count, 4, 0.955, 0.4), 1.0);
            }
            // Up the scale to the octave, which is struck twice more.
            Self::Reveal => {
                let octave = SCALE[0] * 2.0;
                let run = (0..).map(|i| f64::from(i) * 0.065).zip(SCALE);
                let run = run.map(|(start, pitch)| (start, pitch, 0.7));
                let end = [
                    (0.36, octave, 1.0),
                    (0.47, octave, 0.55),
                    (0.56, octave, 0.35),
                ];
                for (i, (start, pitch, gain)) in run.chain(end).enumerate() {
                    lay(start, &string(pitch, count, 5 + i as u32, 0.997, 0.3), gain);
                }
            }
        }
        // Start from silence without a click and die away to it.
        let attack = samples(0.002);
        for (i, v) in out.iter_mut().take(attack).enumerate() {
            *v *= i as f64 / (attack - 1) as f64;
        }
        for (v, gain) in out.iter_mut().rev().zip(rise(0.35 * self.seconds())) {
            *v *= gain;
        }
        let loudest = out
            .iter()
            .fold(f64::MIN_POSITIVE, |top, v| top.max(v.abs()));
        let level = self.peak() / loudest;
        out.into_iter().map(|v| (v * level) as f32).collect()
    }
}

fn samples(seconds: f64) -> usize {
    (seconds * f64::from(RATE)).round() as usize
}

/// The gains of a sound dying away over `seconds`, from its last sample back.
fn rise(seconds: f64) -> impl Iterator<Item = f64> {
    let count = samples(seconds);
    (0..count).map(move |i| (i as f64 / (count - 1) as f64).powi(2))
}

/// Noise between -1 and 1, the same every time.
fn noise(seed: u32) -> impl Iterator<Item = f64> {
    let mut state = seed.wrapping_mul(0x9e37_79b9) | 1;
    std::iter::repeat_with(move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        f64::from(state) / f64::from(u32::MAX) * 2.0 - 1.0
    })
}

/// Average each sample with the one before it, in a ring.
fn soften(ring: &mut [f64]) {
    let mut before = ring[ring.len() - 1];
    for v in ring {
        before = std::mem::replace(v, (*v + before) / 2.0);
    }
}

/// One plucked string (Karplus and Strong's): its shape as the finger leaves
/// it goes round a loop one period long and is softened a little each turn,
/// so the note starts clear and dies away dull. `pick` near 0 is a soft
/// pluck, near 1 a hard, bright one.
fn string(pitch: f64, count: usize, seed: u32, damping: f64, pick: f64) -> Vec<f64> {
    let period = (f64::from(RATE) / pitch).round() as usize;
    // Pulled aside a fifth of the way along, with a real pluck's roughness.
    let mut turn: Vec<f64> = noise(seed)
        .take(period)
        .enumerate()
        .map(|(i, rough)| {
            let at = i as f64 / period as f64;
            (at / 0.2).min((1.0 - at) / 0.8) + rough * 0.25 * pick
        })
        .collect();
    for _ in 0..((1.0 - pick) * 6.0).round().max(1.0) as usize {
        soften(&mut turn);
    }
    let mean = turn.iter().sum::<f64>() / period as f64;
    turn.iter_mut().for_each(|v| *v -= mean);
    // A whole number of samples a turn is slightly out of tune, and the
    // averaging adds half a sample: read the loop at the speed that is right.
    let speed = pitch * (period as f64 + 0.5) / f64::from(RATE);
    let mut string = Vec::with_capacity(count + 2 * period);
    while string.len() < (count as f64 * speed) as usize + 2 {
        string.extend_from_slice(&turn);
        soften(&mut turn);
        turn.iter_mut().for_each(|v| *v *= damping);
    }
    (0..count)
        .map(|i| {
            let at = i as f64 * speed;
            let (whole, part) = (at as usize, at.fract());
            string[whole] + (string[whole + 1] - string[whole]) * part
        })
        .collect()
}

/// A fingertip on the instrument: a few milliseconds of dull noise.
fn tap(seconds: f64, seed: u32) -> Vec<f64> {
    let count = samples(seconds);
    let mut tap: Vec<f64> = noise(seed).take(count).collect();
    for _ in 0..4 {
        soften(&mut tap);
    }
    for (i, v) in tap.iter_mut().enumerate() {
        *v *= (-5.0 * i as f64 / count as f64).exp();
    }
    tap
}

/// What one press of a volume is heard by, at the game's own loudness.
fn sample(slider: Slider, data: &GameData) -> Vec<f32> {
    let cue = match slider {
        Slider::Master => return Note::Hover.samples(),
        Slider::Music => MELODY,
        Slider::Sound => CLASH,
    };
    let mut mixer = Mixer::default();
    mixer.play(data, cue);
    let mut out = Vec::new();
    while mixer.busy() && out.len() < RATE as usize * 5 {
        let start = out.len();
        out.resize(start + RATE as usize / 60, 0.0);
        mixer.mix(data, &mut out[start..]);
    }
    if slider == Slider::Music {
        shorten(&mut out);
    }
    out
}

/// Let the melody go once its last note has been heard.
fn shorten(melody: &mut Vec<f32>) {
    let end = samples(MELODY_END);
    if melody.len() > end {
        melody.truncate(end);
        for (v, gain) in melody.iter_mut().rev().zip(rise(MELODY_FADE)) {
            *v *= gain as f32;
        }
    }
}

/// How loud a volume's sample is now, with the game's `sounds` and `music`
/// on or off: as loud as the game will play it.
pub fn loudness(slider: Slider, prefs: &Preferences, (sounds, music): (bool, bool)) -> f32 {
    match slider {
        _ if !prefs.menu_sounds => 0.0,
        Slider::Master => prefs.menu_gain(),
        Slider::Music if music => prefs.gain(true),
        Slider::Sound if sounds => prefs.gain(false),
        _ => 0.0,
    }
}

/// When a note may sound.
#[derive(Default)]
struct Pace(Option<Instant>);

impl Pace {
    fn admits(&mut self, note: Note, now: Instant) -> bool {
        let soon = self.0.is_some_and(|last| now < last + SPACING);
        if note == Note::Hover && soon {
            return false;
        }
        if note != Note::Reveal {
            self.0 = Some(now);
        }
        true
    }
}

struct Channels {
    /// A new note takes the place of the one still ringing.
    notes: AudioStreamOwner,
    reveal: AudioStreamOwner,
    sample: AudioStreamOwner,
}

/// The menus' sounds, silent without a sound device.
pub struct MenuSound {
    channels: Option<Channels>,
    notes: [Vec<f32>; 3],
    pace: Pace,
    /// The volume heard last, until another sound takes its place.
    heard: Option<Slider>,
    /// A key changed the sounds' volume, heard once it is let go.
    due: bool,
}

impl MenuSound {
    /// Open the three channels with `open`, or none of them.
    pub fn new(open: impl Fn() -> Option<AudioStreamOwner>) -> Self {
        let channels = || {
            Some(Channels {
                notes: open()?,
                reveal: open()?,
                sample: open()?,
            })
        };
        Self {
            channels: channels(),
            notes: [Note::Hover, Note::Click, Note::Reveal].map(Note::samples),
            pace: Pace::default(),
            heard: None,
            due: false,
        }
    }

    /// Play a note. It ends a volume's sample: the player moved on.
    pub fn play(&mut self, note: Note, prefs: &Preferences) {
        self.stop();
        let gain = prefs.menu_gain();
        if gain != 0.0
            && self.pace.admits(note, Instant::now())
            && let Some(channels) = &self.channels
        {
            let channel = match note {
                Note::Reveal => &channels.reveal,
                _ => &channels.notes,
            };
            send(channel, &self.notes[note as usize], gain);
        }
    }

    /// Let a volume be heard at `gain`. `again` starts its sample over, as a
    /// new press does; otherwise one still sounding only changes loudness.
    pub fn volume(&mut self, slider: Slider, again: bool, gain: f32, data: &GameData) {
        self.due = false;
        if gain == 0.0 {
            return self.stop();
        }
        if let Some(Channels {
            sample: channel, ..
        }) = &self.channels
        {
            let ended = channel.queued_bytes().is_ok_and(|bytes| bytes == 0);
            if again || ended || self.heard != Some(slider) {
                send(channel, &sample(slider, data), gain);
            } else {
                let _ = channel.set_gain(gain);
            }
        }
        self.heard = Some(slider);
    }

    /// The pointer drags a volume: only its loudness changes. The master's
    /// short note is the one heard again along the way.
    pub fn drag(&mut self, slider: Slider, gain: f32, data: &GameData) {
        if slider == Slider::Master {
            self.volume(slider, false, gain, data);
        } else if let Some(channels) = &self.channels {
            let _ = channels.sample.set_gain(gain);
        }
    }

    /// A key changed a volume. The clash is too short to follow a held key,
    /// so it waits until no key is `due` any more.
    pub fn key(&mut self, slider: Slider, gain: f32, data: &GameData) {
        if slider == Slider::Sound {
            self.stop();
            self.due = true;
        } else {
            self.volume(slider, false, gain, data);
        }
    }

    /// Whether the clash waits for the key to be let go.
    pub fn due(&self) -> bool {
        self.due
    }

    /// End a volume's sample.
    pub fn stop(&mut self) {
        self.due = false;
        if self.heard.take().is_some()
            && let Some(channels) = &self.channels
        {
            let _ = channels.sample.clear();
        }
    }

    /// End everything at once.
    pub fn hush(&mut self) {
        self.stop();
        if let Some(channels) = &self.channels {
            let _ = channels.notes.clear();
            let _ = channels.reveal.clear();
        }
    }
}

/// Play samples on a channel in place of what it was playing. A device that
/// refuses them only leaves the menus silent.
fn send(channel: &AudioStreamOwner, samples: &[f32], gain: f32) {
    let _ = channel
        .clear()
        .and_then(|()| channel.set_gain(gain))
        .and_then(|()| channel.put_data_f32(samples))
        // Nothing follows: let the end out of SDL's converter.
        .and_then(|()| channel.flush());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    /// How much of `pitch` there is in some samples.
    fn strength(samples: &[f32], pitch: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in samples.iter().enumerate() {
            let angle = TAU * pitch * i as f64 / f64::from(RATE);
            re += f64::from(*v) * angle.cos();
            im += f64::from(*v) * angle.sin();
        }
        re.hypot(im)
    }

    #[test]
    fn the_notes_are_short_quiet_and_start_and_end_in_silence() {
        for note in [Note::Hover, Note::Click, Note::Reveal] {
            let heard = note.samples();
            assert_eq!(heard.len(), samples(note.seconds()));
            let loudest = heard.iter().fold(0.0f32, |top, v| top.max(v.abs()));
            assert!((f64::from(loudest) - note.peak()).abs() < 1e-6);
            assert_eq!((heard[0], heard[heard.len() - 1]), (0.0, 0.0));
        }
    }

    #[test]
    fn the_melody_dies_away_after_its_last_note() {
        let mut melody = vec![1.0; samples(2.3)];
        shorten(&mut melody);
        assert_eq!(melody.len(), samples(MELODY_END));
        let (whole, fade) = melody.split_at(samples(MELODY_END - MELODY_FADE));
        assert!(whole.iter().all(|&v| v == 1.0));
        assert!(fade.is_sorted_by(|a, b| a >= b));
        assert_eq!(fade.last(), Some(&0.0));
        // One that is short already stays as it is.
        let mut short = vec![1.0; samples(0.5)];
        shorten(&mut short);
        assert_eq!(short, vec![1.0; samples(0.5)]);
    }

    #[test]
    fn the_strings_are_in_tune() {
        for pitch in [SCALE[0], SCALE[4], SCALE[0] * 2.0] {
            let heard: Vec<f32> = string(pitch, samples(0.5), 7, 0.997, 0.3)
                .iter()
                .map(|&v| v as f32)
                .collect();
            // Within a tenth of a semitone.
            let off = 2f64.powf(0.1 / 12.0);
            let right = strength(&heard, pitch);
            assert!(right > strength(&heard, pitch * off), "{pitch} is flat");
            assert!(right > strength(&heard, pitch / off), "{pitch} is sharp");
        }
    }

    #[test]
    fn a_quick_crossing_is_heard_now_and_then_and_a_press_always() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut pace = Pace::default();
        assert!(pace.admits(Note::Hover, at(0)));
        assert!(!pace.admits(Note::Hover, at(100)));
        assert!(pace.admits(Note::Hover, at(180)));
        assert!(pace.admits(Note::Click, at(200)));
        assert!(pace.admits(Note::Click, at(210)));
        assert!(!pace.admits(Note::Hover, at(380)));
        assert!(pace.admits(Note::Reveal, at(385)));
        assert!(pace.admits(Note::Hover, at(390)));
    }

    #[test]
    fn a_volume_is_heard_as_loud_as_the_game_will_play_it() {
        let mut prefs = Preferences::default();
        prefs.volumes = [100, 50, 80];
        let sliders = [Slider::Master, Slider::Music, Slider::Sound];
        let all = |prefs: &Preferences, on| sliders.map(|slider| loudness(slider, prefs, on));
        let (music, sound) = (prefs.gain(true), prefs.gain(false));
        assert_eq!(all(&prefs, (true, true)), [1.0, music, sound]);
        // What the game leaves out is not heard here either.
        assert_eq!(all(&prefs, (false, true)), [1.0, music, 0.0]);
        assert_eq!(all(&prefs, (true, false)), [1.0, 0.0, sound]);
        prefs.menu_sounds = false;
        assert_eq!(all(&prefs, (true, true)), [0.0; 3]);
    }
}
