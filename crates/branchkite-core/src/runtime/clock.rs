//! Injectable clock: real time in production, controllable time in tests.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use time::OffsetDateTime;
use tokio::sync::oneshot;

/// Boxed unit future, so `Clock` stays object safe.
pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Source of "now" and of sleeping until a point in time.
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> OffsetDateTime;
    /// Resolves once `now() >= t`.
    fn sleep_until(&self, t: OffsetDateTime) -> BoxFuture<()>;
}

/// Wall-clock implementation backed by `tokio::time::sleep`.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }

    fn sleep_until(&self, t: OffsetDateTime) -> BoxFuture<()> {
        let wait = (t - OffsetDateTime::now_utc()).max(time::Duration::ZERO);
        // `unsigned_abs` is safe here: `wait` is never negative.
        let wait = wait.unsigned_abs();
        Box::pin(tokio::time::sleep(wait))
    }
}

struct FakeState {
    now: OffsetDateTime,
    sleepers: Vec<(OffsetDateTime, oneshot::Sender<()>)>,
}

/// Test clock: time only moves through `advance` / `jump`.
pub struct FakeClock {
    state: Mutex<FakeState>,
}

impl FakeClock {
    pub fn new(start: OffsetDateTime) -> Arc<FakeClock> {
        Arc::new(FakeClock {
            state: Mutex::new(FakeState {
                now: start,
                sleepers: Vec::new(),
            }),
        })
    }

    /// Moves time forward and wakes every sleeper whose target has passed.
    pub fn advance(&self, d: time::Duration) {
        let mut s = self.state.lock().unwrap();
        s.now += d;
        let now = s.now;
        let (due, pending): (Vec<_>, Vec<_>) = std::mem::take(&mut s.sleepers)
            .into_iter()
            .partition(|(t, _)| *t <= now);
        s.sleepers = pending;
        drop(s);
        for (_, tx) in due {
            let _ = tx.send(());
        }
    }

    /// Moves time forward without waking any sleeper (simulates a machine
    /// suspend: timers do not fire, the wall clock just jumps).
    pub fn jump(&self, d: time::Duration) {
        self.state.lock().unwrap().now += d;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> OffsetDateTime {
        self.state.lock().unwrap().now
    }

    fn sleep_until(&self, t: OffsetDateTime) -> BoxFuture<()> {
        let mut s = self.state.lock().unwrap();
        if t <= s.now {
            return Box::pin(std::future::ready(()));
        }
        let (tx, rx) = oneshot::channel();
        s.sleepers.push((t, tx));
        Box::pin(async move {
            let _ = rx.await;
        })
    }
}
