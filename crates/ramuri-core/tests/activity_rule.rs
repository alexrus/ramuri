use std::sync::Arc;
use std::time::Duration as StdDuration;

use ramuri_core::activity::{compute_activity, ActivityInputs, ActivityReason, RepoActivity};
use ramuri_core::runtime::clock::{Clock, FakeClock};
use time::{Duration, OffsetDateTime};

fn t0() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap()
}

fn inputs() -> ActivityInputs {
    ActivityInputs {
        last_activity: None,
        manual_activated_at: None,
        manual_deactivated_at: None,
        terminal_running: false,
        container_running: false,
        container_started_at: None,
        agent_active: false,
    }
}

#[test]
fn recent_window() {
    let now = t0();
    let last = now - Duration::hours(47);
    let i = ActivityInputs {
        last_activity: Some(last),
        ..inputs()
    };
    assert_eq!(
        compute_activity(&i, now, 2),
        RepoActivity::Active {
            reasons: vec![ActivityReason::Recent],
            until: Some(last + Duration::hours(48)),
        }
    );
    let i = ActivityInputs {
        last_activity: Some(now - Duration::hours(49)),
        ..inputs()
    };
    assert_eq!(compute_activity(&i, now, 2), RepoActivity::Inactive);
}

#[test]
fn until_latest_expiry() {
    let now = t0();
    // N = 2 days: Recent until now + 10 h, Manual until now + 30 h.
    let i = ActivityInputs {
        last_activity: Some(now + Duration::hours(10) - Duration::days(2)),
        manual_activated_at: Some(now + Duration::hours(30) - Duration::days(2)),
        ..inputs()
    };
    assert_eq!(
        compute_activity(&i, now, 2),
        RepoActivity::Active {
            reasons: vec![ActivityReason::Recent, ActivityReason::Manual],
            until: Some(now + Duration::hours(30)),
        }
    );
    let i = ActivityInputs {
        terminal_running: true,
        ..i
    };
    assert_eq!(
        compute_activity(&i, now, 2),
        RepoActivity::Active {
            reasons: vec![
                ActivityReason::Recent,
                ActivityReason::Terminal,
                ActivityReason::Manual
            ],
            until: None,
        }
    );
}

#[test]
fn grace_boundary() {
    let now = t0();
    let d = now - Duration::minutes(1);
    let i = ActivityInputs {
        manual_deactivated_at: Some(d),
        last_activity: Some(d + Duration::seconds(10)),
        ..inputs()
    };
    assert_eq!(compute_activity(&i, now, 2), RepoActivity::Inactive);
    let i = ActivityInputs {
        last_activity: Some(d + Duration::seconds(11)),
        ..i
    };
    match compute_activity(&i, now, 2) {
        RepoActivity::Active { reasons, .. } => {
            assert_eq!(reasons, vec![ActivityReason::Recent])
        }
        other => panic!("expected Active, got {other:?}"),
    }
}

#[test]
fn deactivation_beats_terminal() {
    let now = t0();
    let d = now - Duration::minutes(5);
    let i = ActivityInputs {
        manual_deactivated_at: Some(d),
        last_activity: Some(d - Duration::hours(1)),
        terminal_running: true,
        ..inputs()
    };
    assert_eq!(compute_activity(&i, now, 2), RepoActivity::Inactive);
}

#[test]
fn container_running_is_reason_without_expiry() {
    let now = t0();
    let i = ActivityInputs {
        container_running: true,
        ..inputs()
    };
    assert_eq!(
        compute_activity(&i, now, 2),
        RepoActivity::Active {
            reasons: vec![ActivityReason::Container],
            until: None,
        }
    );
}

#[test]
fn deactivation_wins_over_running_container() {
    let now = t0();
    let d = now - Duration::minutes(5);
    let i = ActivityInputs {
        manual_deactivated_at: Some(d),
        last_activity: Some(d - Duration::hours(1)),
        container_running: true,
        ..inputs()
    };
    assert_eq!(compute_activity(&i, now, 2), RepoActivity::Inactive);
}

#[test]
fn container_start_after_deactivation_reactivates() {
    let now = t0();
    let d = now - Duration::minutes(5);
    let i = ActivityInputs {
        manual_deactivated_at: Some(d),
        last_activity: Some(d - Duration::days(3)),
        container_running: true,
        container_started_at: Some(d + Duration::seconds(11)),
        ..inputs()
    };
    assert_eq!(
        compute_activity(&i, now, 2),
        RepoActivity::Active {
            reasons: vec![ActivityReason::Container],
            until: None,
        }
    );
}

#[test]
fn container_start_inside_grace_does_not_reactivate() {
    let now = t0();
    let d = now - Duration::minutes(5);
    let i = ActivityInputs {
        manual_deactivated_at: Some(d),
        last_activity: Some(d - Duration::hours(1)),
        container_running: true,
        container_started_at: Some(d + Duration::seconds(5)),
        ..inputs()
    };
    assert_eq!(compute_activity(&i, now, 2), RepoActivity::Inactive);
}

#[tokio::test]
async fn fake_clock_wakes_sleepers() {
    let clock = FakeClock::new(t0());
    let c: Arc<dyn Clock> = clock.clone();
    let target = t0() + Duration::seconds(5);
    let mut task = tokio::spawn(async move { c.sleep_until(target).await });
    tokio::task::yield_now().await;

    clock.advance(Duration::seconds(4));
    assert!(
        tokio::time::timeout(StdDuration::from_millis(50), &mut task)
            .await
            .is_err()
    );

    clock.advance(Duration::seconds(2));
    tokio::time::timeout(StdDuration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
}

#[test]
fn agent_active_keeps_repo_active_without_expiry() {
    let i = ActivityInputs {
        agent_active: true,
        ..inputs()
    };
    assert_eq!(
        compute_activity(&i, t0(), 7),
        RepoActivity::Active {
            reasons: vec![ActivityReason::Agent],
            until: None
        }
    );
}
