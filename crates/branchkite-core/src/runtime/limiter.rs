//! Global scan limiter.
//!
//! At most `capacity` scans run at once. Waiting requests are served with the
//! selected repo first, then in FIFO order. A semaphore cannot re-order its
//! waiters, so this is a mutex-guarded queue of oneshot senders plus a count.
//!
//! "At most one pending scan per repo" is the repo actor's job, not this one's.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::oneshot;

use crate::ids::RepoId;

/// Shared limiter. Cheap to share via `Arc`; all methods take `&self`.
#[derive(Debug)]
pub struct ScanLimiter {
    state: Arc<Mutex<State>>,
}

#[derive(Debug)]
struct State {
    capacity: usize,
    held: usize,
    selected: Option<RepoId>,
    waiters: VecDeque<(RepoId, oneshot::Sender<ScanPermit>)>,
}

/// A held scan slot. Dropping it hands the slot to the next waiter.
#[derive(Debug)]
pub struct ScanPermit {
    state: Option<Arc<Mutex<State>>>,
}

impl ScanLimiter {
    pub fn new(capacity: usize) -> Self {
        ScanLimiter {
            state: Arc::new(Mutex::new(State {
                capacity,
                held: 0,
                selected: None,
                waiters: VecDeque::new(),
            })),
        }
    }

    /// Waits for a scan slot for `repo`.
    ///
    /// Cancel-safe: if this future is dropped while waiting, the slot it would
    /// have received goes to the next waiter instead.
    pub async fn acquire(&self, repo: RepoId) -> ScanPermit {
        let rx = {
            let mut state = lock(&self.state);
            if state.held < state.capacity && state.waiters.is_empty() {
                state.held += 1;
                return ScanPermit {
                    state: Some(self.state.clone()),
                };
            }
            let (tx, rx) = oneshot::channel();
            state.waiters.push_back((repo, tx));
            rx
        };
        // The sender is only dropped unsent when this receiver is gone, and
        // the shared state outlives this call, so the receive cannot fail.
        rx.await
            .expect("scan limiter dropped a live waiter without a permit")
    }

    /// Sets the repo whose waiting request goes first. Waiters are picked at
    /// grant time, so this takes effect on the next released slot.
    pub fn set_selected(&self, repo: Option<RepoId>) {
        lock(&self.state).selected = repo;
    }
}

impl Drop for ScanPermit {
    fn drop(&mut self) {
        let Some(shared) = self.state.take() else {
            return;
        };
        let mut state = lock(&shared);
        loop {
            let next = state
                .selected
                .and_then(|sel| state.waiters.iter().position(|(id, _)| *id == sel))
                .or(if state.waiters.is_empty() {
                    None
                } else {
                    Some(0)
                });
            let Some(index) = next else {
                state.held -= 1;
                return;
            };
            let (_, tx) = state.waiters.remove(index).expect("index is in range");
            // Hand the slot over without changing `held`.
            let permit = ScanPermit {
                state: Some(shared.clone()),
            };
            match tx.send(permit) {
                Ok(()) => return,
                // The waiter was cancelled: defuse the returned permit (its
                // drop would re-lock the state) and try the next waiter.
                Err(mut unsent) => {
                    unsent.state = None;
                }
            }
        }
    }
}

// Shared across repo actors and the Core facade.
const _: fn() = || {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ScanLimiter>();
    assert_send_sync::<ScanPermit>();
};

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    // The state stays consistent across a panic (no await or user code runs
    // under the lock), so a poisoned lock is safe to reuse.
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tuning::MAX_CONCURRENT_SCANS;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use tokio::sync::mpsc;
    use tokio::time::sleep;

    fn limiter() -> Arc<ScanLimiter> {
        Arc::new(ScanLimiter::new(MAX_CONCURRENT_SCANS))
    }

    /// Spawns one waiter per id, in order, each one queued before the next is
    /// spawned. Each sends `(id, permit)` once it gets a slot.
    async fn spawn_waiters(
        limiter: &Arc<ScanLimiter>,
        ids: &[u64],
    ) -> mpsc::UnboundedReceiver<(u64, ScanPermit)> {
        let (tx, rx) = mpsc::unbounded_channel();
        for &id in ids {
            let limiter = limiter.clone();
            let tx = tx.clone();
            tokio::spawn(async move {
                let permit = limiter.acquire(RepoId(id)).await;
                let _ = tx.send((id, permit));
            });
            sleep(Duration::from_millis(1)).await;
        }
        rx
    }

    #[tokio::test(start_paused = true)]
    async fn limiter_caps_at_two() {
        let limiter = limiter();
        let current = Arc::new(AtomicUsize::new(0));
        let high = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for id in 0..5 {
            let (limiter, current, high) = (limiter.clone(), current.clone(), high.clone());
            tasks.push(tokio::spawn(async move {
                let _permit = limiter.acquire(RepoId(id)).await;
                let now = current.fetch_add(1, Ordering::SeqCst) + 1;
                high.fetch_max(now, Ordering::SeqCst);
                sleep(Duration::from_millis(10)).await;
                current.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(high.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn selected_jumps_queue() {
        let limiter = limiter();
        let p1 = limiter.acquire(RepoId(1)).await;
        let p2 = limiter.acquire(RepoId(2)).await;
        let mut rx = spawn_waiters(&limiter, &[10, 11, 12]).await;
        limiter.set_selected(Some(RepoId(12)));
        drop(p1);
        let (first, _p) = rx.recv().await.unwrap();
        assert_eq!(first, 12);
        drop(p2);
        let (second, _p) = rx.recv().await.unwrap();
        assert_eq!(second, 10);
    }

    #[tokio::test(start_paused = true)]
    async fn fifo_otherwise() {
        let limiter = limiter();
        let p1 = limiter.acquire(RepoId(1)).await;
        let p2 = limiter.acquire(RepoId(2)).await;
        let mut rx = spawn_waiters(&limiter, &[10, 11, 12]).await;
        drop(p1);
        let (first, p_first) = rx.recv().await.unwrap();
        drop(p2);
        let (second, _p) = rx.recv().await.unwrap();
        drop(p_first);
        let (third, _p) = rx.recv().await.unwrap();
        assert_eq!([first, second, third], [10, 11, 12]);
    }

    #[tokio::test(start_paused = true)]
    async fn cancelled_waiter_does_not_leak_slot() {
        let limiter = limiter();
        let p1 = limiter.acquire(RepoId(1)).await;
        let _p2 = limiter.acquire(RepoId(2)).await;
        // A waiter that gives up before getting a slot.
        let cancelled = {
            let limiter = limiter.clone();
            tokio::spawn(async move {
                let _ = limiter.acquire(RepoId(10)).await;
            })
        };
        sleep(Duration::from_millis(1)).await;
        let mut rx = spawn_waiters(&limiter, &[11]).await;
        cancelled.abort();
        let _ = cancelled.await;
        drop(p1);
        let (next, _p) = tokio::time::timeout(Duration::from_secs(1), rx.recv())
            .await
            .expect("slot was handed past the cancelled waiter")
            .unwrap();
        assert_eq!(next, 11);
    }
}
