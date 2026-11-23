//! Every number the GitHub integration depends on lives here.

use std::time::Duration;

/// Fast cadence: a Running branch, a young unfinished History SHA, or a recent push.
pub const FAST: Duration = Duration::from_secs(45);

/// Normal cadence when auto-fetch is Off.
pub const OFF_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// Fast cadence lasts this long after a push from BranchKite.
pub const AFTER_PUSH_FAST: Duration = Duration::from_secs(10 * 60);

/// Selecting a repo whose status is older than this polls it at once.
pub const SELECT_STALE: Duration = Duration::from_secs(60);

/// While not signed in, the token is re-read this often.
pub const AUTH_RECHECK: Duration = Duration::from_secs(5 * 60);

/// GitHub requests in flight at once, across repos.
pub const MAX_IN_FLIGHT: usize = 2;

/// Longest one GraphQL request may take.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Under this share of the rate limit left, fast cadence is suspended.
pub const LOW_RATE: f64 = 0.10;

/// A commit younger than this with no final checks state keeps being polled.
pub const YOUNG_SHA: Duration = Duration::from_secs(30 * 60);

/// Head refs per `branch_prs` request.
pub const BRANCH_CHUNK: usize = 50;

/// Longest `gh auth token` may run before we treat the user as signed out.
pub const GH_TIMEOUT: Duration = Duration::from_secs(10);
