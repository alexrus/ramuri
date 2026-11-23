//! Pure polling cadence: which repos are polled, when they are due next,
//! and how the rate limit slows or pauses polling.

use std::time::Duration;

use time::OffsetDateTime;

use super::client::RateInfo;
use super::model::GitHubRepoStatus;
use super::service::PollTarget;
use super::tuning;
use crate::providers::ChecksState;

/// The normal cadence: the auto-fetch interval, or `OFF_INTERVAL` when it is Off (0).
pub fn normal_interval(interval_min: u32) -> Duration {
    if interval_min == 0 {
        tuning::OFF_INTERVAL
    } else {
        Duration::from_secs(u64::from(interval_min) * 60)
    }
}

/// True while any branch is Running, a young unfinished History SHA is
/// shown, or a push from BranchKite was less than `AFTER_PUSH_FAST` ago.
pub fn wants_fast(
    status: &GitHubRepoStatus,
    history_young_unfinished: bool,
    push_fast_until: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> bool {
    status
        .branches
        .values()
        .any(|b| b.checks == ChecksState::Running)
        || history_young_unfinished
        || push_fast_until.is_some_and(|t| now < t)
}

/// When a repo polled at `last_poll` is due again.
pub fn next_due(
    last_poll: OffsetDateTime,
    interval: Duration,
    fast: bool,
    fast_allowed: bool,
) -> OffsetDateTime {
    if fast && fast_allowed {
        last_poll + tuning::FAST.min(interval)
    } else {
        last_poll + interval
    }
}

/// Active repos and the selected one are polled.
pub fn polled(target: &PollTarget) -> bool {
    target.active || target.selected
}

/// What the rate limit allows right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RateGate {
    /// The budget is under `LOW_RATE` until then.
    low_until: Option<OffsetDateTime>,
    /// No request at all until then.
    paused_until: Option<OffsetDateTime>,
}

impl RateGate {
    /// Records the budget from a response.
    pub fn observe(&mut self, rate: &RateInfo) {
        let low = f64::from(rate.remaining) < tuning::LOW_RATE * f64::from(rate.limit);
        self.low_until = low.then_some(rate.reset_at);
    }

    /// Pauses every request until `t` (keeps a later pause).
    pub fn pause_until(&mut self, t: OffsetDateTime) {
        self.paused_until = Some(self.paused_until.map_or(t, |p| p.max(t)));
    }

    /// False while the budget is low and its reset has not come.
    pub fn fast_allowed(&self, now: OffsetDateTime) -> bool {
        !self.low_until.is_some_and(|t| now < t)
    }

    /// The end of the current pause, if any.
    pub fn paused(&self, now: OffsetDateTime) -> Option<OffsetDateTime> {
        self.paused_until.filter(|t| now < *t)
    }

    /// When `fast_allowed` turns true again, if it is false now.
    pub fn low_until(&self, now: OffsetDateTime) -> Option<OffsetDateTime> {
        self.low_until.filter(|t| now < *t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::RepoId;
    use std::collections::BTreeMap;

    fn t0() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
    }

    fn mins(n: u64) -> Duration {
        Duration::from_secs(n * 60)
    }

    #[test]
    fn normal_cadence_and_off_is_5min() {
        assert_eq!(normal_interval(10), mins(10));
        assert_eq!(normal_interval(0), mins(5));
    }

    #[test]
    fn low_rate_limit_suspends_fast() {
        let reset = t0() + mins(20);
        let mut gate = RateGate::default();
        assert!(gate.fast_allowed(t0()));
        gate.observe(&RateInfo {
            limit: 5000,
            remaining: 400,
            reset_at: reset,
            cost: 1,
        });
        assert!(!gate.fast_allowed(t0()));
        assert!(!gate.fast_allowed(reset - time::Duration::seconds(1)));
        assert!(gate.fast_allowed(reset));
        assert_eq!(gate.paused(t0()), None);
        gate.observe(&RateInfo {
            limit: 5000,
            remaining: 500,
            reset_at: reset,
            cost: 1,
        });
        assert!(gate.fast_allowed(t0()));
    }

    #[test]
    fn pause_keeps_the_later_end() {
        let mut gate = RateGate::default();
        gate.pause_until(t0() + mins(2));
        gate.pause_until(t0() + mins(1));
        assert_eq!(gate.paused(t0()), Some(t0() + mins(2)));
        assert_eq!(gate.paused(t0() + mins(2)), None);
    }

    #[test]
    fn polled_only_active_or_selected() {
        let t = |active, selected| PollTarget {
            id: RepoId(1),
            data: None,
            active,
            selected,
        };
        assert!(polled(&t(true, false)));
        assert!(polled(&t(false, true)));
        assert!(polled(&t(true, true)));
        assert!(!polled(&t(false, false)));
    }

    #[test]
    fn fast_triggers_and_due() {
        let mut status = GitHubRepoStatus {
            repo_id: RepoId(1),
            fetched_at: None,
            state: super::super::model::RepoGitHubState::Ok,
            stale: false,
            repo: None,
            branches: BTreeMap::new(),
        };
        assert!(!wants_fast(&status, false, None, t0()));
        assert!(wants_fast(&status, true, None, t0()));
        assert!(wants_fast(&status, false, Some(t0() + mins(1)), t0()));
        assert!(!wants_fast(&status, false, Some(t0()), t0()));
        status.branches.insert(
            "f".into(),
            super::super::model::BranchGitHub {
                pr: None,
                checks: ChecksState::Running,
                merged: false,
            },
        );
        assert!(wants_fast(&status, false, None, t0()));
        assert_eq!(next_due(t0(), mins(5), true, true), t0() + tuning::FAST);
        assert_eq!(next_due(t0(), mins(5), true, false), t0() + mins(5));
        assert_eq!(next_due(t0(), mins(5), false, true), t0() + mins(5));
    }
}
