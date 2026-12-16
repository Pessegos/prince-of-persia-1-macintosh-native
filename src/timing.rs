//! The Mac paces the simulation with TickCount. Its campaign clock counts
//! simulation steps independently of both TickCount and screen refresh.
use std::time::Duration;

#[derive(Default)]
pub struct Pacer {
    last_tick: u64,
}

impl Pacer {
    pub fn ready(&mut self, elapsed: Duration, sword_drawn: bool) -> bool {
        let tick = elapsed.as_nanos() * 60 / 1_000_000_000;
        self.ready_tick(tick as u64, sword_drawn)
    }

    pub fn ready_tick(&mut self, tick: u64, sword_drawn: bool) -> bool {
        // The wait loop continues while elapsed ticks <= 5 (6 in combat).
        let step = if sword_drawn { 7 } else { 6 };
        if tick < self.last_tick + step {
            return false;
        }
        // A slow frame sets a new baseline. Never run a burst of catch-up steps.
        self.last_tick = tick;
        true
    }
}

const STEPS_PER_MINUTE: u16 = 719;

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
            assert_eq!(pacer.ready(Duration::from_millis(ms), combat), expected);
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
