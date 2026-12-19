use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Wake, Waker};

const PARKED: u8 = 0;
const POLLING: u8 = 1;
const NOTIFIED: u8 = 2;
const SCHEDULED: u8 = 3;
const DONE: u8 = 4;

pub(crate) struct Busy(Arc<AtomicU64>);

impl Busy {
    pub(crate) fn new(outstanding: &Arc<AtomicU64>) -> Self {
        outstanding.fetch_add(1, Ordering::SeqCst);
        Self(Arc::clone(outstanding))
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Flag {
    state: AtomicU8,
    outstanding: Arc<AtomicU64>,
    task: Mutex<Option<Waker>>,
}

impl Flag {
    fn move_to(&self, next: impl FnMut(u8) -> Option<u8>) -> Result<u8, u8> {
        self.state
            .try_update(Ordering::SeqCst, Ordering::SeqCst, next)
    }

    fn start_poll(&self, task: &Waker) {
        *self.task.lock().unwrap_or_else(PoisonError::into_inner) = Some(task.clone());
        if self.state.swap(POLLING, Ordering::SeqCst) == PARKED {
            self.outstanding.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn park(&self) {
        let before = self.move_to(|state| match state {
            POLLING => Some(PARKED),
            NOTIFIED => Some(SCHEDULED),
            _ => None,
        });
        if before == Ok(POLLING) {
            self.outstanding.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn finish(&self) {
        if self.state.swap(DONE, Ordering::SeqCst) != PARKED {
            self.outstanding.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

impl Wake for Flag {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.outstanding.fetch_add(1, Ordering::SeqCst);
        let before = self.move_to(|state| match state {
            PARKED => Some(SCHEDULED),
            POLLING => Some(NOTIFIED),
            _ => None,
        });
        if before != Ok(PARKED) {
            self.outstanding.fetch_sub(1, Ordering::SeqCst);
        }
        let task = self
            .task
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(task) = task {
            task.wake();
        }
    }
}

struct FinishOnDrop(Arc<Flag>);

impl Drop for FinishOnDrop {
    fn drop(&mut self) {
        self.0.finish();
    }
}

pub(crate) struct Counted<F> {
    future: Pin<Box<F>>,
    flag: FinishOnDrop,
}

pub(crate) fn counted<F: Future>(outstanding: &Arc<AtomicU64>, future: F) -> Counted<F> {
    outstanding.fetch_add(1, Ordering::SeqCst);
    Counted {
        future: Box::pin(future),
        flag: FinishOnDrop(Arc::new(Flag {
            state: AtomicU8::new(SCHEDULED),
            outstanding: Arc::clone(outstanding),
            task: Mutex::new(None),
        })),
    }
}

impl<F: Future> Future for Counted<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.flag.0.start_poll(cx.waker());
        let waker = Waker::from(Arc::clone(&self.flag.0));
        let polled = self.future.as_mut().poll(&mut Context::from_waker(&waker));
        if polled.is_pending() {
            self.flag.0.park();
        }
        polled
    }
}

#[cfg(test)]
mod tests {
    use std::future::poll_fn;

    use futures::channel::oneshot;
    use futures::task::noop_waker_ref;

    use super::*;

    fn poll_once<F: Future>(task: &mut Counted<F>) -> Poll<F::Output> {
        Pin::new(task).poll(&mut Context::from_waker(noop_waker_ref()))
    }

    #[test]
    fn a_parked_task_is_not_counted_and_a_wake_counts_it_before_it_returns() {
        let outstanding = Arc::new(AtomicU64::new(0));
        let (answer, answered) = oneshot::channel::<()>();
        let mut task = counted(&outstanding, answered);
        assert_eq!(outstanding.load(Ordering::SeqCst), 1);

        assert!(poll_once(&mut task).is_pending());
        assert_eq!(outstanding.load(Ordering::SeqCst), 0);

        answer.send(()).unwrap();
        assert_eq!(outstanding.load(Ordering::SeqCst), 1);

        assert!(poll_once(&mut task).is_ready());
        drop(task);
        assert_eq!(outstanding.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_task_woken_while_it_is_polled_stays_counted_until_it_parks() {
        let outstanding = Arc::new(AtomicU64::new(0));
        let mut polls = 0;
        let mut task = counted(
            &outstanding,
            poll_fn(move |cx| {
                polls += 1;
                if polls == 1 {
                    cx.waker().wake_by_ref();
                }
                Poll::<()>::Pending
            }),
        );

        assert!(poll_once(&mut task).is_pending());
        assert_eq!(outstanding.load(Ordering::SeqCst), 1);

        assert!(poll_once(&mut task).is_pending());
        assert_eq!(outstanding.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_dropped_task_is_not_counted_whether_it_was_parked_or_not() {
        let outstanding = Arc::new(AtomicU64::new(0));
        let (_answer, answered) = oneshot::channel::<()>();
        let mut parked = counted(&outstanding, answered);
        let unpolled = counted(&outstanding, async {});
        assert!(poll_once(&mut parked).is_pending());

        drop(unpolled);
        assert_eq!(outstanding.load(Ordering::SeqCst), 0);
        drop(parked);
        assert_eq!(outstanding.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_counted_future_drops_before_outstanding_decrements() {
        struct DropProbe {
            outstanding: Arc<AtomicU64>,
            seen: Arc<AtomicU64>,
        }

        impl Drop for DropProbe {
            fn drop(&mut self) {
                self.seen
                    .store(self.outstanding.load(Ordering::SeqCst), Ordering::SeqCst);
            }
        }

        let outstanding = Arc::new(AtomicU64::new(0));
        let seen = Arc::new(AtomicU64::new(0));
        let probe = DropProbe {
            outstanding: Arc::clone(&outstanding),
            seen: Arc::clone(&seen),
        };
        let task = counted(&outstanding, async move {
            let _probe = probe;
        });

        drop(task);
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        assert_eq!(outstanding.load(Ordering::SeqCst), 0);
    }
}
