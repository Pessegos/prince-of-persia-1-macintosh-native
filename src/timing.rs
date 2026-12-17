//! The Mac paces the simulation with TickCount. Its campaign clock counts
//! simulation steps independently of both TickCount and screen refresh.
use std::time::Duration;

/// The original pace, or the one-byte change some Mac players used to
/// match the PC version.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Speed {
    #[default]
    Macintosh,
    Dos,
}

impl Speed {
    /// Fewest ticks per picture. CODE 2 $00f2 waits while the elapsed ticks
    /// are at most 5, or 6 with the sword drawn. The faster copy changes its
    /// BLE to BLT, so each picture takes one tick less: 12 and 10 per second.
    pub fn ticks(self, sword_drawn: bool) -> u8 {
        6 + u8::from(sword_drawn) - u8::from(self == Self::Dos)
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::Macintosh => Self::Dos,
            Self::Dos => Self::Macintosh,
        }
    }
}

#[derive(Default)]
pub struct Pacer {
    last_tick: u64,
}

impl Pacer {
    pub fn ready(&mut self, elapsed: Duration, sword_drawn: bool, speed: Speed) -> bool {
        let tick = elapsed.as_nanos() * 60 / 1_000_000_000;
        self.ready_tick(tick as u64, sword_drawn, speed)
    }

    pub fn ready_tick(&mut self, tick: u64, sword_drawn: bool, speed: Speed) -> bool {
        let step = u64::from(speed.ticks(sword_drawn));
        if tick < self.last_tick + step {
            return false;
        }
        // A slow frame sets a new baseline. Never run a burst of catch-up steps.
        self.last_tick = tick;
        true
    }

    /// Take the next step now, unless the last one was a single tick ago.
    /// The pace starts again from here.
    pub fn hurry(&mut self, tick: u64) -> bool {
        if tick < self.last_tick + 2 {
            return false;
        }
        self.last_tick = tick;
        true
    }
}

pub(crate) const STEPS_PER_MINUTE: u16 = 719;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Clock {
    remaining: u16,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            remaining: 60 * STEPS_PER_MINUTE,
        }
    }
}

impl Clock {
    pub fn from_steps(remaining: u16) -> Self {
        Self { remaining }
    }

    pub fn steps(self) -> u16 {
        self.remaining
    }

    pub fn within_minute(self) -> u16 {
        match self.remaining {
            0 => 0,
            n => (n - 1) % STEPS_PER_MINUTE + 1,
        }
    }

    pub fn minutes(self) -> u16 {
        self.remaining.div_ceil(STEPS_PER_MINUTE)
    }

    pub fn expired(self) -> bool {
        self.remaining == 0
    }

    pub fn advance(&mut self, level: u8, alive: bool, jaffar_defeated: bool) {
        // The title demonstration has its own game clock. It counts
        // down even though the time is never shown on the title screen.
        if alive && level <= 13 && !(level == 13 && jaffar_defeated) {
            self.remaining = self.remaining.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waits_for_six_or_seven_ticks_without_catching_up() {
        let mut pacer = Pacer::default();
        for (ms, combat, expected) in [
            (99, false, false),
            (100, false, true),
            (200, true, false),
            (217, true, true),
            (1100, false, true),
            (1101, false, false),
        ] {
            assert_eq!(
                pacer.ready(Duration::from_millis(ms), combat, Speed::Macintosh),
                expected
            );
        }
    }

    #[test]
    fn a_hurried_step_needs_two_ticks_and_restarts_the_pace() {
        let mut pacer = Pacer::default();
        assert!(pacer.ready_tick(6, false, Speed::Macintosh));
        assert!(!pacer.hurry(7));
        assert!(pacer.hurry(8));
        assert!(!pacer.ready_tick(13, false, Speed::Macintosh));
        assert!(pacer.ready_tick(14, false, Speed::Macintosh));
    }

    #[test]
    fn dos_speed_takes_one_tick_less_per_step() {
        let mut pacer = Pacer::default();
        for (tick, combat, expected) in [
            (4, false, false),
            (5, false, true),
            (10, true, false),
            (11, true, true),
            (15, false, false),
            (16, false, true),
        ] {
            assert_eq!(pacer.ready_tick(tick, combat, Speed::Dos), expected);
        }
    }

    #[test]
    fn the_demo_counts_down_until_the_prince_falls() {
        let mut clock = Clock::default();
        clock.advance(0, true, false);
        clock.advance(0, false, false);
        assert_eq!(clock.within_minute(), 718);
    }

    #[test]
    fn clock_stops_on_death_victory_and_timeout() {
        let mut clock = Clock::default();
        for _ in 0..718 {
            clock.advance(1, true, false);
        }
        clock.advance(1, false, false);
        clock.advance(13, true, true);
        clock.advance(14, true, false);
        assert_eq!(clock.minutes(), 60);
        clock.advance(13, true, false);
        assert_eq!(clock.minutes(), 59);
        for _ in 0..60 * 719 {
            clock.advance(2, true, false);
        }
        assert!(clock.expired());
    }
}
