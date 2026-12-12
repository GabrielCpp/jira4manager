use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use futures::channel::oneshot;
use futures::future::BoxFuture;
use jira_api::local_jira::FAKE_EPOCH;

use crate::clock::Clock;

struct Sleeper {
    deadline: Duration,
    wake: oneshot::Sender<()>,
}

#[derive(Default)]
struct State {
    now: Duration,
    base: Option<i64>,
    offsets: Vec<(i64, i64)>,
    registered: Vec<Duration>,
    sleepers: Vec<Sleeper>,
}

#[derive(Default)]
pub struct ManualClock {
    state: Mutex<State>,
}

impl ManualClock {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn advance(&self, by: Duration) {
        let due = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.now += by;
            let now = state.now;
            let (due, waiting): (Vec<Sleeper>, Vec<Sleeper>) = std::mem::take(&mut state.sleepers)
                .into_iter()
                .partition(|sleeper| sleeper.deadline <= now);
            state.sleepers = waiting;
            due
        };
        for sleeper in due {
            let _ = sleeper.wake.send(());
        }
    }

    pub fn set_now_unix(&self, unix: i64) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let advanced = i64::try_from(state.now.as_secs()).unwrap_or(0);
        state.base = Some(unix - advanced);
    }

    pub fn set_offsets(&self, offsets: &[(i64, i64)]) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.offsets = offsets.to_vec();
        state.offsets.sort_unstable();
    }

    #[must_use]
    pub fn registered(&self, duration: Duration) -> usize {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .registered
            .iter()
            .filter(|registered| **registered == duration)
            .count()
    }

    #[must_use]
    pub fn waiting_beyond(&self, by: Duration) -> usize {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let limit = state.now.saturating_add(by);
        state
            .sleepers
            .iter()
            .filter(|sleeper| !sleeper.wake.is_canceled() && sleeper.deadline > limit)
            .count()
    }

    #[must_use]
    pub fn sleeping(&self) -> usize {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sleepers
            .len()
    }
}

impl Clock for ManualClock {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        let (wake, woken) = oneshot::channel();
        {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let deadline = state.now + duration;
            state.registered.push(duration);
            state.sleepers.push(Sleeper { deadline, wake });
        }
        Box::pin(async move {
            let _ = woken.await;
        })
    }

    fn now_unix(&self) -> i64 {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let advanced = i64::try_from(state.now.as_secs()).unwrap_or(0);
        state.base.unwrap_or(FAKE_EPOCH) + advanced
    }

    fn offset_at(&self, unix: i64) -> i64 {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state
            .offsets
            .iter()
            .rev()
            .find(|(from, _)| *from <= unix)
            .map_or(0, |(_, offset)| *offset)
    }
}

#[derive(Default)]
struct Gate {
    shut: bool,
    held: usize,
}

pub struct GatedClock {
    inner: Arc<ManualClock>,
    gate: Mutex<Gate>,
    opened: Condvar,
}

impl GatedClock {
    #[must_use]
    pub fn new(inner: Arc<ManualClock>) -> Self {
        Self {
            inner,
            gate: Mutex::new(Gate::default()),
            opened: Condvar::new(),
        }
    }

    pub fn shut(&self) {
        self.gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .shut = true;
    }

    pub fn open(&self) {
        self.gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .shut = false;
        self.opened.notify_all();
    }

    #[must_use]
    pub fn held(&self) -> usize {
        self.gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .held
    }
}

impl Clock for GatedClock {
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        self.inner.sleep(duration)
    }

    fn now_unix(&self) -> i64 {
        let mut gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
        gate.held += 1;
        while gate.shut {
            gate = self
                .opened
                .wait(gate)
                .unwrap_or_else(PoisonError::into_inner);
        }
        gate.held -= 1;
        drop(gate);
        self.inner.now_unix()
    }

    fn offset_at(&self, unix: i64) -> i64 {
        self.inner.offset_at(unix)
    }
}
