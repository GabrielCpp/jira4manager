use std::time::Duration;

use super::messages::Timer;

pub const PAUSE: Duration = Duration::from_millis(300);

const PAUSE_TICKS: u64 = 1 << 62;

#[must_use]
pub fn is_tick(generation: u64) -> bool {
    generation & PAUSE_TICKS != 0
}

#[derive(Debug, Default)]
pub struct Pause {
    running: Option<u64>,
}

impl Pause {
    pub fn restart(&mut self, stamp: u64) -> Timer {
        self.running = Some(stamp);
        (PAUSE_TICKS | stamp, PAUSE)
    }

    pub fn ends(&mut self, generation: u64) -> bool {
        let due = self
            .running
            .is_some_and(|stamp| PAUSE_TICKS | stamp == generation);
        if due {
            self.running = None;
        }
        due
    }

    pub fn stop(&mut self) {
        self.running = None;
    }

    #[must_use]
    pub fn running(&self) -> bool {
        self.running.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_makes_the_earlier_stamp_stale_and_the_latest_ends_once() {
        let mut pause = Pause::default();
        let (first, duration) = pause.restart(1);
        let (second, _) = pause.restart(2);

        assert_eq!(duration, PAUSE);
        assert!(is_tick(first) && is_tick(second));
        assert!(!pause.ends(first));
        assert!(pause.ends(second));
        assert!(!pause.ends(second));
    }

    #[test]
    fn a_stopped_pause_ignores_its_timer() {
        let mut pause = Pause::default();
        let (tick, _) = pause.restart(7);
        pause.stop();

        assert!(!pause.ends(tick));
    }

    #[test]
    fn a_toast_stamp_is_not_a_pause_tick() {
        assert!(!is_tick(3));
        assert!(is_tick(PAUSE_TICKS | 3));
    }
}
