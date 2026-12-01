//! Pure activity rule. No I/O, no clock: callers pass `now`.

use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

/// Activity right after a manual deactivation is ignored for this long, to
/// absorb file events from the terminals Deactivate just closed.
pub const DEACTIVATION_GRACE: Duration = Duration::seconds(10);

/// Why a repo is active.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum ActivityReason {
    Recent,
    Terminal,
    Container,
    Agent,
    Manual,
}

/// Activity state of one repo.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/lib/generated/"))]
pub enum RepoActivity {
    Active {
        reasons: Vec<ActivityReason>,
        /// Latest expiry of the time-based reasons; `None` while a terminal, container or agent runs.
        #[serde(with = "time::serde::rfc3339::option")]
        #[cfg_attr(feature = "ts", ts(type = "string | null"))]
        until: Option<OffsetDateTime>,
    },
    Inactive,
}

/// Per-repo inputs of the rule.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivityInputs {
    pub last_activity: Option<OffsetDateTime>,
    pub manual_activated_at: Option<OffsetDateTime>,
    pub manual_deactivated_at: Option<OffsetDateTime>,
    pub terminal_running: bool,
    /// A container of the repo is running.
    pub container_running: bool,
    /// Latest container `start` event. Only lifts a manual deactivation; it
    /// does not feed `Recent`.
    pub container_started_at: Option<OffsetDateTime>,
    /// An agent of the repo is working or waiting.
    pub agent_active: bool,
}

/// Whether a manual deactivation at `d` still holds: no activity (`latest`,
/// the later of the last activity and the last container start) beyond the
/// grace since `d`.
pub fn deactivation_holds(d: OffsetDateTime, latest: Option<OffsetDateTime>) -> bool {
    match latest {
        None => true,
        Some(last) => last <= d + DEACTIVATION_GRACE,
    }
}

/// Computes the activity of a repo at `now` with a window of `window_days`.
pub fn compute_activity(
    inputs: &ActivityInputs,
    now: OffsetDateTime,
    window_days: u32,
) -> RepoActivity {
    if let Some(d) = inputs.manual_deactivated_at {
        let latest = inputs.last_activity.max(inputs.container_started_at);
        if deactivation_holds(d, latest) {
            return RepoActivity::Inactive;
        }
    }

    let window = Duration::days(i64::from(window_days));
    let expiry = |t: Option<OffsetDateTime>| t.map(|t| t + window).filter(|end| now < *end);

    let recent = expiry(inputs.last_activity);
    let manual = expiry(inputs.manual_activated_at);

    let mut reasons = Vec::new();
    if recent.is_some() {
        reasons.push(ActivityReason::Recent);
    }
    if inputs.terminal_running {
        reasons.push(ActivityReason::Terminal);
    }
    if inputs.container_running {
        reasons.push(ActivityReason::Container);
    }
    if inputs.agent_active {
        reasons.push(ActivityReason::Agent);
    }
    if manual.is_some() {
        reasons.push(ActivityReason::Manual);
    }
    if reasons.is_empty() {
        return RepoActivity::Inactive;
    }

    let until = if inputs.terminal_running || inputs.container_running || inputs.agent_active {
        None
    } else {
        recent.max(manual)
    };
    RepoActivity::Active { reasons, until }
}
