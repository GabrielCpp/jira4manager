use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use futures::channel::oneshot;
use futures::future::BoxFuture;

use crate::ports::Clock;

struct Sleeper {
    deadline: Duration,
    wake: oneshot::Sender<()>,
}

#[derive(Default)]
struct State {
    now: Duration,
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
}
