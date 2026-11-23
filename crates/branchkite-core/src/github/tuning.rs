//! Every number the GitHub integration depends on lives here.

use std::time::Duration;

/// Longest `gh auth token` may run before we treat the user as signed out.
pub const GH_TIMEOUT: Duration = Duration::from_secs(10);

/// Head refs per `branch_prs` request.
pub const BRANCH_CHUNK: usize = 50;

/// A commit younger than this with no final checks state keeps being polled.
pub const YOUNG_SHA: Duration = Duration::from_secs(30 * 60);
