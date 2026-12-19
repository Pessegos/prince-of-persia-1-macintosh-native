//! One shared Macintosh output channel. The game arbitrates requests once per
//! simulation step. The audio callback only advances the selected recording.
//! With `overlap`, that channel only keeps the game's time and every effect is
//! heard at its own step.
use crate::{audio::Sound, data::GameData, music::Player};

pub const RATE: u32 = 48_000;
pub const STOP: i16 = -1;
pub const OPEN_EXIT: i16 = -2;
const TICK: u64 = RATE as u64 / 60;
const CUES: usize = 58;

#[derive(Clone, Copy, Debug)]
struct Cue {
    id: i16,
    priority: u8,
    interruptible: bool,
}

impl Cue {
    fn lookup(data: &GameData, id: i16) -> Option<Self> {
        // CODE 4 changes two global table entries just before requesting
        // sound 15. Closing the entrance plays the same sample once.
        if matches!(id, 5015 | OPEN_EXIT) {
            return Some(Self {
                id: 5015,
                priority: if id == OPEN_EXIT { 1 } else { 110 },
                interruptible: id != OPEN_EXIT,
            });
        }
        let index = usize::try_from(id.checked_sub(5000)?).ok()?;
        if index >= CUES {
            return None;
        }
        let globals = &data.animations;
        Some(Self {
            id,
            priority: globals.table(0x470e, CUES)[index],
            interruptible: globals.table(0x4748, CUES)[index] != 0,
        })
    }

    /// Whether it takes the one pending slot. Lower numbers have priority,
    /// with the last request winning ties.
    fn replaces(self, pending: Option<Self>) -> bool {
        pending.is_none_or(|old| self.priority <= old.priority)
    }

    fn music(self) -> bool {
        matches!(self.id, 5024..=5037 | 5039..=5043 | 5050 | 5052..=5057)
    }
}

#[derive(Debug)]
struct Effect {
    cue: Cue,
    position: u64,
    rate: u64,
    end: usize,
    repeat: usize,
    repeats: u8,
    busy_frames: u64,
}

impl Effect {
    fn new(cue: Cue, sound: &Sound) -> Option<Self> {
        // CODE 2 takes just the integer word of the 16.16 rate. It counts
        // down whole ticks per queued buffer independently of the audio tail.
        let rate = u64::from(sound.rate as u16);
        if rate == 0 || sound.samples.is_empty() {
            return None;
        }
        let mut end = sound.samples.len();
        let mut repeat = 0;
        let mut repeats = 0;
        if cue.id == 5015
            && !cue.interruptible
            && let Some(range) = &sound.loop_range
            && !range.is_empty()
            && range.end <= end
        {
            // The exit gate queues the attack once and the sustain twelve
            // more times. The end of the animation can stop it earlier.
            end = range.end;
            repeat = range.len();
            repeats = 12;
        }
        let ticks = |count: usize| count as u64 * 60 / rate;
        Some(Self {
            cue,
            position: 0,
            rate,
            end,
            repeat,
            repeats,
            busy_frames: (ticks(end) + ticks(repeat) * u64::from(repeats)) * TICK,
        })
    }

    /// Whether the next cue may cut it short instead of waiting for its end.
    fn yields_to(&self, next: Cue) -> bool {
        self.busy_frames == 0 || (self.cue.interruptible && next.priority <= self.cue.priority)
    }

    fn mix(&mut self, sound: &Sound, out: &mut [f32]) -> bool {
        if self.end > sound.samples.len() {
            return false;
        }
        let denominator = u64::from(RATE);
        self.busy_frames = self.busy_frames.saturating_sub(out.len() as u64);
        for dst in out {
            let i = (self.position / denominator) as usize;
            let next = if i + 1 < self.end {
                i + 1
            } else if self.repeats != 0 {
                self.end - self.repeat
            } else {
                i
            };
            let a = f32::from(sound.samples[i]);
            let b = f32::from(sound.samples[next]);
            let t = (self.position % denominator) as f32 / RATE as f32;
            *dst += (a + (b - a) * t - 128.0) / 128.0;
            self.position += self.rate;
            while self.position >= self.end as u64 * denominator {
                if self.repeats == 0 {
                    return false;
                }
                self.position -= self.repeat as u64 * denominator;
                self.repeats -= 1;
            }
        }
        true
    }
}

/// What was heard when something cut it, on its way out.
#[derive(Debug)]
enum Cut {
    Effect(Effect),
    Music(Box<Player>),
}

#[derive(Debug)]
struct Ending {
    cut: Cut,
    length: usize,
    left: usize,
}

/// A cut effect takes 12 ms to go and cut music 300, as in the PoP2 port.
const EFFECT_RELEASE: usize = RATE as usize * 12 / 1000;
const MUSIC_RELEASE: usize = RATE as usize * 300 / 1000;

impl Ending {
    fn new(cut: Cut) -> Self {
        let length = match cut {
            Cut::Effect(_) => EFFECT_RELEASE,
            Cut::Music(_) => MUSIC_RELEASE,
        };
        Self {
            cut,
            length,
            left: length,
        }
    }

    /// Add its next samples and tell whether more are left.
    fn mix(&mut self, data: &GameData, music: &mut [f32], effects: &mut [f32]) -> bool {
        let count = self.left.min(effects.len());
        let mut part = vec![0.0; count];
        let (going, out) = match &mut self.cut {
            Cut::Effect(effect) => {
                let sound = data.sounds.get(&effect.cue.id);
                let going = sound.is_some_and(|sound| effect.mix(sound, &mut part));
                (going, effects)
            }
            Cut::Music(player) => {
                player.mix(&data.music, &data.sounds, &mut part);
                (!player.finished(), music)
            }
        };
        for (out, sample) in out.iter_mut().zip(part) {
            let angle = self.left as f32 / self.length as f32 * std::f32::consts::PI;
            *out += sample * (1.0 - angle.cos()) / 2.0;
            self.left -= 1;
        }
        going && self.left != 0
    }
}

#[derive(Debug, Default)]
pub struct Mixer {
    /// Play each effect at the step that asks for it, over any sound it would
    /// have to wait for. The Mac holds it until that sound ends, so a fall
    /// beside a slamming gate is heard almost half a second after the landing,
    /// or never if another request takes its place. The original channel still
    /// decides when the game goes on, so its timing is unchanged. What is cut
    /// short fades out instead of stopping dead.
    pub overlap: bool,
    // What is heard with `overlap`. Empty without it.
    voices: Vec<Effect>,
    mute_sounds: bool,
    mute_music: bool,
    pending: Option<Cue>,
    effect: Option<Effect>,
    cooldown: u64,
    music: Option<Player>,
    music_frames: u64,
    // CODE 2 -$69c2 and -$69c1. Music closes the effect channel, pause
    // closes it and remembers to reopen it when play resumes.
    closed: bool,
    reopen: bool,
    // Sounds cut short with `overlap`, fading out. The game takes no notice.
    endings: Vec<Ending>,
}

impl Mixer {
    pub fn set_enabled(&mut self, sounds: bool, music: bool) {
        // CODE 2, $1762 and $17ac. Disabling either item also discards
        // the pending request. Initialising a channel preserves that slot.
        if (!self.mute_sounds && !sounds) || (!self.mute_music && !music) {
            self.stop();
            self.endings.clear();
            self.closed = false;
        } else if (self.mute_sounds && sounds) || (self.mute_music && music) {
            self.stop_effect();
            self.music = None;
            self.endings.clear();
            self.closed = false;
        }
        self.mute_sounds = !sounds;
        self.mute_music = !music;
    }

    pub fn stop(&mut self) {
        self.pending = None;
        self.stop_effect();
        if let Some(music) = self.music.take().filter(|_| self.overlap) {
            self.endings.push(Ending::new(Cut::Music(Box::new(music))));
        }
    }

    fn stop_effect(&mut self) {
        self.effect = None;
        self.release(|_| true);
        self.cooldown = 0;
    }

    /// Let the voices `cut` chooses go.
    fn release(&mut self, cut: impl Fn(&Effect) -> bool) {
        let (gone, kept) = std::mem::take(&mut self.voices)
            .into_iter()
            .partition::<Vec<_>, _>(cut);
        self.voices = kept;
        let endings = gone.into_iter().map(|v| Ending::new(Cut::Effect(v)));
        self.endings.extend(endings);
    }

    /// CODE 2, $2c46. Pause drops the playing sample. The music driver
    /// keeps its position until playback resumes. With `overlap` so does what
    /// is heard: only the channel that keeps the game's time is dropped.
    /// Return true when a sound was cut short.
    pub fn pause(&mut self) -> bool {
        let interrupted = self.effect.take().is_some() && !self.overlap;
        self.cooldown = 0;
        if !self.closed {
            self.closed = true;
            self.reopen = true;
        }
        interrupted
    }

    /// Pause for a single step. The game moves on in silence, so what was
    /// heard would no longer fit the picture and is dropped as well.
    pub fn pause_for_step(&mut self) -> bool {
        let heard = !self.voices.is_empty() || !self.endings.is_empty();
        self.voices.clear();
        self.endings.clear();
        self.pause() || heard
    }

    /// CODE 2, $2c74. Reopen the effect channel closed by the last pause,
    /// even if a single step has since started music.
    pub fn resume(&mut self) {
        if self.reopen {
            self.closed = false;
            self.reopen = false;
        }
    }

    /// CODE 2, $2b50. An open effect channel answers for itself alone,
    /// so music started during a single step plays on unnoticed.
    pub fn busy(&self) -> bool {
        if !self.mute_sounds && !self.closed {
            self.effect.as_ref().is_some_and(|s| s.busy_frames != 0)
        } else {
            self.music.is_some()
        }
    }

    /// Whether the shared channel is playing music rather than an effect.
    pub fn music_playing(&self) -> bool {
        self.music.is_some()
    }

    pub fn music_ticks(&self) -> u32 {
        if self.music.is_some() {
            (self.music_frames / TICK) as u32
        } else {
            0
        }
    }

    /// Queue the sounds for one gameplay step, even if the list is empty.
    pub fn trigger(&mut self, data: &GameData, cues: &[i16]) {
        let mut chosen = None;
        for &id in cues {
            if id == STOP {
                self.stop();
                chosen = None;
            } else if let Some(cue) = Cue::lookup(data, id) {
                self.queue(cue);
                if cue.replaces(chosen) {
                    chosen = Some(cue);
                }
            }
        }
        if let Some(cue) = self.take_pending() {
            self.start(data, cue, false);
        }
        if let Some(cue) = chosen {
            self.voice(data, cue);
        }
    }

    // CODE 3 keeps a single pending request. The music driver clears the queue.
    fn queue(&mut self, cue: Cue) {
        if self.music.is_none() && cue.replaces(self.pending) {
            self.pending = Some(cue);
        }
    }

    /// Start an effect now. It cuts the sounds the Mac lets it cut and plays
    /// over those it would wait for. Music still has the channel to itself.
    fn voice(&mut self, data: &GameData, cue: Cue) {
        if self.overlap
            && !self.mute_sounds
            && !cue.music()
            && self.music.is_none()
            && let Some(sound) = data.sounds.get(&cue.id)
            && let Some(effect) = Effect::new(cue, sound)
        {
            self.release(|voice| voice.yields_to(cue));
            self.voices.push(effect);
        }
    }

    fn take_pending(&mut self) -> Option<Cue> {
        let next = self.pending?;
        if let Some(active) = &self.effect
            && !active.yields_to(next)
        {
            return None;
        }
        self.pending.take()
    }

    /// Direct playback for title cards and cutscenes, using the full score.
    pub fn play(&mut self, data: &GameData, id: i16) {
        if let Some(cue) = Cue::lookup(data, id) {
            self.start(data, cue, true);
            self.release(|_| true);
            self.voice(data, cue);
        }
    }

    fn start(&mut self, data: &GameData, cue: Cue, full: bool) {
        if cue.music() {
            let arrangement = cue.id - if full { 3000 } else { 4000 };
            if !self.mute_music
                && let Some(player) = data.music.start(arrangement, RATE)
            {
                self.stop();
                self.music = Some(player);
                self.music_frames = 0;
                self.closed = true;
            }
        } else if !self.mute_sounds
            && self.music.is_none()
            && let Some(sound) = data.sounds.get(&cue.id)
            && let Some(effect) = Effect::new(cue, sound)
            && (effect.repeats != 0 || self.cooldown == 0)
        {
            // Ordinary effects are spaced at least three Macintosh ticks apart.
            self.cooldown = if effect.repeats != 0 { 0 } else { 3 * TICK };
            self.effect = Some(effect);
            self.closed = false;
        }
    }

    /// Add the next samples, with music and effects at full level.
    pub fn mix(&mut self, data: &GameData, out: &mut [f32]) {
        self.mix_at(data, [1.0, 1.0], out);
    }

    /// The same with a level for the music and another for the effects: one
    /// may still be fading as the other starts.
    pub fn mix_at(&mut self, data: &GameData, levels: [f32; 2], out: &mut [f32]) {
        let mut music = vec![0.0; out.len()];
        let mut effects = vec![0.0; out.len()];
        self.endings
            .retain_mut(|ending| ending.mix(data, &mut music, &mut effects));
        self.mix_current(data, &mut music, &mut effects);
        for ((out, music), effect) in out.iter_mut().zip(music).zip(effects) {
            *out += music * levels[0] + effect * levels[1];
        }
    }

    fn mix_current(&mut self, data: &GameData, music_out: &mut [f32], out: &mut [f32]) {
        self.cooldown = self.cooldown.saturating_sub(out.len() as u64);
        if let Some(music) = &mut self.music {
            music.mix(&data.music, &data.sounds, music_out);
            self.music_frames += out.len() as u64;
            if music.finished() {
                // CODE 2 $2c0e hands the channel back to the effects.
                self.music = None;
                self.closed = false;
            }
            return;
        }
        let play = |effect: &mut Effect, out: &mut [f32]| {
            let sound = data.sounds.get(&effect.cue.id);
            sound.is_some_and(|sound| effect.mix(sound, out))
        };
        if self.overlap {
            self.voices.retain_mut(|voice| play(voice, out));
            // The original channel runs on unheard to keep the game's time.
            let mut unheard = vec![0.0; out.len()];
            self.effect.take_if(|effect| !play(effect, &mut unheard));
        } else {
            self.effect.take_if(|effect| !play(effect, out));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{data, music::Music, resource::Resources};

    fn sample(rate: f64, samples: Vec<u8>) -> Sound {
        Sound {
            rate,
            samples,
            loop_range: None,
            base_note: 60,
        }
    }

    fn cue(id: i16, priority: u8, interruptible: bool) -> Cue {
        Cue {
            id,
            priority,
            interruptible,
        }
    }

    #[test]
    fn one_pending_slot_keeps_the_best_request_and_prefers_later_ties() {
        let mut mixer = Mixer::default();
        mixer.queue(cue(5005, 55, true));
        mixer.queue(cue(5006, 48, false));
        mixer.queue(cue(5007, 48, true));
        mixer.queue(cue(5008, 75, true));
        assert_eq!(mixer.take_pending().unwrap().id, 5007);
        assert!(mixer.take_pending().is_none());
    }

    #[test]
    fn priority_can_interrupt_an_effect_or_wait_for_busy_ticks() {
        let sound = sample(12000.75, vec![160; 1300]);
        let mut mixer = Mixer {
            effect: Effect::new(cue(5003, 40, true), &sound),
            ..Mixer::default()
        };
        mixer.queue(cue(5008, 41, true));
        assert!(mixer.take_pending().is_none());
        mixer.queue(cue(5009, 40, true));
        assert_eq!(mixer.take_pending().unwrap().id, 5009);
        mixer.queue(cue(5008, 41, true));
        let active = mixer.effect.as_mut().unwrap();
        assert_eq!(active.rate, 12000);
        assert!(active.mix(&sound, &mut [0.0; 4800]));
        assert!(!mixer.busy());
        assert_eq!(mixer.take_pending().unwrap().id, 5008);
    }

    #[test]
    fn overlap_starts_an_effect_over_the_one_it_waits_for_on_the_mac() {
        let mut data = data::fixture(&[]);
        data.sounds.insert(5015, sample(12000.0, vec![192; 2400]));
        data.sounds.insert(5017, sample(12000.0, vec![160; 800]));
        let step = |mixer: &mut Mixer, cues: &[i16]| {
            mixer.trigger(&data, cues);
            let mut out = [0.0; 4000];
            mixer.mix(&data, &mut out);
            (out[0], mixer.busy())
        };
        let (mut mac, mut mixer) = (Mixer::default(), Mixer::default());
        mixer.overlap = true;
        let (mut heard, mut expected) = (Vec::new(), Vec::new());
        for cues in [&[OPEN_EXIT][..], &[5017], &[], &[], &[], &[]] {
            let (original, busy) = step(&mut mac, cues);
            let (sound, still_busy) = step(&mut mixer, cues);
            // The game waits for the same steps either way.
            assert_eq!(still_busy, busy);
            heard.push(sound);
            expected.push(original);
        }
        // The Mac only lets the second sound in once the first has ended.
        assert_eq!(expected, [0.5, 0.5, 0.5, 0.25, 0.0, 0.0]);
        assert_eq!(heard, [0.5, 0.75, 0.5, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn overlap_still_cuts_what_the_mac_cuts_and_stops_with_the_channel() {
        let mut data = data::fixture(&[]);
        for id in [5000, 5001, 5015] {
            data.sounds.insert(id, sample(12000.0, vec![192; 2400]));
        }
        let mut mixer = Mixer {
            overlap: true,
            ..Mixer::default()
        };
        let voices = |mixer: &Mixer| mixer.voices.iter().map(|v| v.cue.id).collect::<Vec<_>>();
        mixer.trigger(&data, &[OPEN_EXIT]);
        mixer.voice(&data, cue(5001, 30, true));
        assert_eq!(voices(&mixer), [5015, 5001]);
        mixer.voice(&data, cue(5000, 20, false));
        assert_eq!(voices(&mixer), [5015, 5000]);
        mixer.voice(&data, cue(5001, 30, true));
        assert_eq!(voices(&mixer), [5015, 5000, 5001]);
        mixer.trigger(&data, &[STOP]);
        assert!(voices(&mixer).is_empty());
        mixer.trigger(&data, &[OPEN_EXIT]);
        assert!(mixer.pause_for_step() && voices(&mixer).is_empty());
        mixer.set_enabled(false, true);
        mixer.trigger(&data, &[5000]);
        assert!(voices(&mixer).is_empty());
    }

    #[test]
    fn what_is_cut_fades_out_under_its_own_level_and_frees_the_game_at_once() {
        let mut data = data::fixture(&[]);
        for id in [5000, 5001] {
            data.sounds.insert(id, sample(12000.0, vec![192; 2400]));
        }
        for overlap in [false, true] {
            let mut mixer = Mixer {
                overlap,
                ..Mixer::default()
            };
            mixer.trigger(&data, &[5000]);
            mixer.mix(&data, &mut [0.0; 800]);
            mixer.trigger(&data, &[STOP]);
            assert!(!mixer.busy());
            let mut out = [0.0; 800];
            // The effects have their own level, whatever the music's is.
            mixer.mix_at(&data, [0.0, 1.0], &mut out);
            if !overlap {
                assert_eq!(out, [0.0; 800]);
                continue;
            }
            assert_eq!(out[0], 0.5);
            assert!(out.is_sorted_by(|a, b| a >= b), "the level only falls");
            assert!(out[EFFECT_RELEASE - 1] < 0.001);
            assert_eq!(out[EFFECT_RELEASE..], [0.0; 800 - EFFECT_RELEASE]);
            // Turning the sound off or a single step leaves nothing behind.
            for silence in [
                |mixer: &mut Mixer| mixer.set_enabled(false, true),
                |mixer: &mut Mixer| assert!(mixer.pause_for_step()),
            ] {
                let mut mixer = Mixer {
                    overlap,
                    ..Mixer::default()
                };
                mixer.trigger(&data, &[5000]);
                mixer.trigger(&data, &[STOP]);
                silence(&mut mixer);
                let mut out = [0.0; 800];
                mixer.mix(&data, &mut out);
                assert_eq!(out, [0.0; 800]);
            }
        }
    }

    #[test]
    fn a_pause_keeps_what_is_heard_and_frees_the_game_as_the_mac_does() {
        let mut data = data::fixture(&[]);
        let ramp = (0..2400).map(|i| (i / 10) as u8).collect();
        data.sounds.insert(5015, sample(12000.0, ramp));
        data.sounds.insert(5017, sample(12000.0, vec![192; 2400]));
        let mix = |mixer: &mut Mixer| {
            let mut out = [0.0; 800];
            mixer.mix(&data, &mut out);
            out
        };
        let (mut mac, mut mixer) = (Mixer::default(), Mixer::default());
        let mut unpaused = Mixer::default();
        (mixer.overlap, unpaused.overlap) = (true, true);
        for mixer in [&mut mac, &mut mixer, &mut unpaused] {
            mixer.trigger(&data, &[5015]);
            mix(mixer);
        }
        // Nothing queued for the device has to go when the sound goes on.
        assert!(mac.pause() && !mixer.pause());
        assert!(!mac.busy() && !mixer.busy());
        mac.resume();
        mixer.resume();
        assert!(!mac.busy() && !mixer.busy());
        assert_eq!(mix(&mut mac), [0.0; 800]);
        assert_eq!(mix(&mut mixer), mix(&mut unpaused));
        // The next request finds the game's channel free, as on the Mac.
        mac.trigger(&data, &[5017]);
        mixer.trigger(&data, &[5017]);
        assert!(mac.busy() && mixer.busy());
        // A pause after another drops nothing; a single step does.
        assert!(!mixer.pause() && !mixer.pause());
        assert!(mixer.pause_for_step() && !mixer.pause_for_step());
        mixer.resume();
        assert_eq!(mix(&mut mixer), [0.0; 800]);
    }

    #[test]
    fn closing_plays_once_and_opening_queues_the_loop_twelve_times() {
        let mut data = data::fixture(&[]);
        let mut sound = sample(f64::from(RATE), vec![32, 64, 192, 224]);
        sound.loop_range = Some(1..3);
        data.sounds.insert(5015, sound);
        let mut mixer = Mixer::default();
        let mut out = [0.0; 28];
        mixer.trigger(&data, &[5015]);
        mixer.mix(&data, &mut out);
        assert_eq!(out[..5], [-0.75, -0.5, 0.5, 0.75, 0.0]);
        out.fill(0.0);
        mixer.trigger(&data, &[OPEN_EXIT]);
        mixer.mix(&data, &mut out);
        assert_eq!(out[0], -0.75);
        assert_eq!(out[1..27], [-0.5, 0.5].repeat(13));
        assert_eq!(out[27], 0.0);
        assert!(mixer.effect.is_none());
    }

    #[test]
    fn stop_interrupts_an_uninterruptible_effect_and_clears_the_queue() {
        let mut data = data::fixture(&[]);
        data.sounds.insert(5000, sample(24000.5, vec![64; 2400]));
        data.sounds.insert(5014, sample(24000.5, vec![192; 2400]));
        let mut mixer = Mixer::default();
        mixer.trigger(&data, &[5000]);
        mixer.trigger(&data, &[5014]);
        let mut out = [0.0; 3];
        mixer.mix(&data, &mut out);
        assert_eq!(out, [-0.5; 3]);
        mixer.trigger(&data, &[STOP, 5014]);
        assert!(mixer.pending.is_none());
        mixer.mix(&data, &mut out);
        assert_eq!(out, [0.0; 3]);
        mixer.set_enabled(false, true);
        mixer.trigger(&data, &[5000]);
        assert!(!mixer.busy());
    }

    #[test]
    fn only_disabling_a_channel_discards_the_queued_request() {
        let mut data = data::fixture(&[]);
        data.sounds.insert(5000, sample(12000.0, vec![192; 2400]));
        let mut mixer = Mixer::default();
        mixer.trigger(&data, &[5000]);
        mixer.trigger(&data, &[5000]);
        assert!(mixer.busy() && mixer.pending.is_some());
        mixer.set_enabled(true, false);
        assert!(!mixer.busy() && mixer.pending.is_none());
        mixer.trigger(&data, &[5000]);
        mixer.trigger(&data, &[5000]);
        assert!(mixer.pause());
        assert!(!mixer.busy() && mixer.pending.is_some());
        mixer.trigger(&data, &[]);
        mixer.trigger(&data, &[5000]);
        mixer.set_enabled(true, true);
        assert!(!mixer.busy() && mixer.pending.is_some());
        mixer.trigger(&data, &[]);
        assert!(mixer.busy());
    }

    #[test]
    fn callbacks_preserve_fractional_sample_position_and_retrigger_delay() {
        let mut data = data::fixture(&[]);
        data.sounds.insert(5001, sample(24000.8, vec![64, 192]));
        let mut mixer = Mixer::default();
        mixer.play(&data, 5001);
        let mut out = [0.0; 5];
        mixer.mix(&data, &mut out[..1]);
        mixer.mix(&data, &mut out[1..]);
        assert_eq!(out, [-0.5, 0.0, 0.5, 0.5, 0.0]);
        mixer.play(&data, 5001);
        assert!(mixer.effect.is_none());
        mixer.mix(&data, &mut [0.0; 2395]);
        mixer.play(&data, 5001);
        assert!(mixer.effect.is_some());
    }

    #[test]
    fn music_from_a_single_step_goes_unnoticed_once_play_resumes() {
        let mut data = data::fixture(&[]);
        let song = [0, 1, 0, 1, 0, 0, 0, 0, 0, 4, 0, 4, 0, 0, 0, 0, 0, 0];
        let midi = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x04\x11\xff\x2f\0";
        data.music = Music::decode(&Resources::from([
            ((*b"SONG", 1025), song.as_slice()),
            ((*b"MIDI", 1), midi.as_slice()),
        ]))
        .unwrap();
        data.sounds.insert(5000, sample(12000.0, vec![192; 2400]));
        let mut mixer = Mixer::default();
        mixer.trigger(&data, &[5000]);
        assert!(mixer.pause());
        mixer.trigger(&data, &[5025]);
        assert!(mixer.busy());
        mixer.resume();
        assert!(mixer.music.is_some() && !mixer.busy());
        // Without an effect channel to reopen, the music stays in charge.
        let mut mixer = Mixer::default();
        mixer.trigger(&data, &[5025]);
        assert!(!mixer.pause());
        mixer.resume();
        assert!(mixer.busy());
    }

    #[test]
    fn music_owns_the_channel_until_it_finishes_or_is_disabled() {
        let mut data = data::fixture(&[]);
        let song = [0, 1, 0, 1, 0, 0, 0, 0, 0, 4, 0, 4, 0, 0, 0, 0, 0, 0];
        let midi = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x04\x11\xff\x2f\0";
        data.music = Music::decode(&Resources::from([
            ((*b"SONG", 1025), song.as_slice()),
            ((*b"SONG", 2025), song.as_slice()),
            ((*b"MIDI", 1), midi.as_slice()),
        ]))
        .unwrap();
        data.sounds.insert(5000, sample(12000.0, vec![192; 2400]));
        let mut mixer = Mixer::default();
        mixer.trigger(&data, &[5025]);
        mixer.mix(&data, &mut [0.0; 800]);
        assert_eq!(mixer.music_ticks(), 1);
        assert!(!mixer.pause());
        assert_eq!(mixer.music_ticks(), 1);
        mixer.trigger(&data, &[5000]);
        let mut out = [0.0; 800];
        mixer.mix(&data, &mut out);
        assert_eq!(out, [0.0; 800]);
        mixer.trigger(&data, &[]);
        assert!(!mixer.busy());
        mixer.play(&data, 5025);
        assert!(mixer.busy());
        mixer.set_enabled(false, true);
        assert!(!mixer.busy());
        mixer.play(&data, 5025);
        assert!(mixer.busy());
        mixer.set_enabled(true, true);
        assert!(!mixer.busy());
        mixer.play(&data, 5025);
        assert!(mixer.busy());
        mixer.set_enabled(true, false);
        assert!(!mixer.busy());
        mixer.trigger(&data, &[5000]);
        assert!(mixer.busy());
    }
}
