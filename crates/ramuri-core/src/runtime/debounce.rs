//! Per-repo event debouncer.
//!
//! A burst of watcher events settles after `quiet` without a new event, but a
//! scan never waits longer than `max` after the first event of the burst.
//! The values come from [`crate::runtime::tuning`].

use std::time::Duration;

use tokio::time::Instant;

/// Tracks one burst of events and computes when it should fire.
#[derive(Clone, Debug)]
pub struct Debouncer {
    quiet: Duration,
    max: Duration,
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Debouncer {
    pub fn new(quiet: Duration, max: Duration) -> Self {
        Debouncer {
            quiet,
            max,
            first: None,
            last: None,
        }
    }

    /// Records an event that happened at `now`.
    pub fn event(&mut self, now: Instant) {
        self.first.get_or_insert(now);
        self.last = Some(now);
    }

    /// When the current burst should fire: the earlier of last event + quiet
    /// and first event + max. `None` when no event is pending.
    pub fn deadline(&self) -> Option<Instant> {
        let (first, last) = (self.first?, self.last?);
        Some((last + self.quiet).min(first + self.max))
    }

    /// Forgets the current burst (call after firing).
    pub fn reset(&mut self) {
        self.first = None;
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::tuning::{DEBOUNCE_MAX, DEBOUNCE_QUIET};
    use tokio::time::sleep_until;

    fn debouncer() -> Debouncer {
        Debouncer::new(DEBOUNCE_QUIET, DEBOUNCE_MAX)
    }

    #[tokio::test(start_paused = true)]
    async fn fires_after_quiet() {
        let mut d = debouncer();
        let start = Instant::now();
        d.event(start);
        let deadline = d.deadline().expect("pending event has a deadline");
        sleep_until(deadline).await;
        assert_eq!(Instant::now() - start, Duration::from_millis(60));
    }

    #[tokio::test(start_paused = true)]
    async fn burst_capped_at_max() {
        let mut d = debouncer();
        let start = Instant::now();
        let mut next_event = start;
        let fired = loop {
            match d.deadline() {
                Some(deadline) if deadline <= next_event => {
                    sleep_until(deadline).await;
                    break Instant::now();
                }
                _ => {
                    sleep_until(next_event).await;
                    d.event(Instant::now());
                    next_event += Duration::from_millis(30);
                }
            }
        };
        assert_eq!(fired - start, Duration::from_millis(250));
    }

    #[tokio::test(start_paused = true)]
    async fn no_event_no_deadline() {
        let mut d = debouncer();
        assert_eq!(d.deadline(), None);
        d.event(Instant::now());
        assert!(d.deadline().is_some());
        d.reset();
        assert_eq!(d.deadline(), None);
    }
}
