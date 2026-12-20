use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

static BUDGET_TESTS: Mutex<()> = Mutex::new(());

pub fn budget_guard() -> MutexGuard<'static, ()> {
    BUDGET_TESTS.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(not(windows))]
fn process_cpu() -> Duration {
    let spec = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    Duration::new(
        u64::try_from(spec.tv_sec).unwrap_or(0),
        u32::try_from(spec.tv_nsec).unwrap_or(0),
    )
}

#[cfg(not(windows))]
#[derive(Clone, Copy)]
pub struct MachineTime {
    started: Duration,
}

#[cfg(not(windows))]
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

#[cfg(windows)]
#[derive(Clone, Copy)]
pub struct MachineTime {
    started: std::time::Instant,
}

#[cfg(windows)]
impl MachineTime {
    #[must_use]
    pub fn now() -> Self {
        Self {
            started: std::time::Instant::now(),
        }
    }

    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }
}
