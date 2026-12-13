use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rustix::time::{ClockId, clock_gettime};

static BUDGET_TESTS: Mutex<()> = Mutex::new(());

pub fn budget_guard() -> MutexGuard<'static, ()> {
    BUDGET_TESTS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn process_cpu() -> Duration {
    let spec = clock_gettime(ClockId::ProcessCPUTime);
    Duration::new(
        u64::try_from(spec.tv_sec).unwrap_or(0),
        u32::try_from(spec.tv_nsec).unwrap_or(0),
    )
}

#[derive(Clone, Copy)]
pub struct MachineTime {
    started: Duration,
}

impl MachineTime {
    #[must_use]
    pub fn now() -> Self {
        Self {
            started: process_cpu(),
        }
    }

    #[must_use]
    pub fn elapsed(&self) -> Duration {
        process_cpu().saturating_sub(self.started)
    }
}
