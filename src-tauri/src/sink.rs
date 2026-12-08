//! Forwards core events to every window.

use ramuri_core::agents::notify::{notice_body, wait_body};
use ramuri_core::{CoreEvent, EventSink};
use serde_json::json;
use tauri::{AppHandle, Emitter, Runtime};
use tauri_plugin_notification::NotificationExt;

/// [`EventSink`] that emits each [`CoreEvent`] variant's payload under its own
/// event name, to every window.
///
/// `emit` may run while the core holds internal locks: it only calls
/// `app.emit`, never back into the core.
pub struct TauriSink<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> TauriSink<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self { app }
    }
}

impl<R: Runtime> EventSink for TauriSink<R> {
    fn emit(&self, e: CoreEvent) {
        let app = &self.app;
        let result = match e {
            CoreEvent::RepoSnapshot(s) => app.emit("repo-snapshot", s),
            CoreEvent::GitJob(j) => app.emit("git-job", j),
            CoreEvent::Command(c) => app.emit("command", c),
            CoreEvent::GeneratorJob(e) => app.emit("generator-job", e),
            CoreEvent::SettingsChanged(s) => app.emit("settings-changed", s),
            CoreEvent::RepoStateChanged { repo_id, state } => app.emit(
                "repo-state-changed",
                json!({ "repoId": repo_id, "state": state }),
            ),
            CoreEvent::ReposAdded(r) => app.emit("repos-added", r),
            CoreEvent::ReposChanged(list) => app.emit("repos-changed", list),
            CoreEvent::RepoActivity(a) => app.emit("repo-activity", a),
            CoreEvent::GitHubAuth(a) => app.emit("github-auth", a),
            CoreEvent::GitHubStatus(s) => app.emit("github-status", s),
            CoreEvent::CommitChecks { repo_id, changes } => app.emit(
                "commit-checks",
                json!({ "repoId": repo_id, "changes": changes }),
            ),
            CoreEvent::OpenPrs { repo_id, list } => {
                app.emit("open-prs", json!({ "repoId": repo_id, "list": list }))
            }
            CoreEvent::GitHubHealth(h) => app.emit("github-health", h),
            CoreEvent::TerminalsChanged(list) => app.emit("terminals-changed", list),
            CoreEvent::ContainersChanged(list) => app.emit("containers-changed", list),
            CoreEvent::AgentsChanged(list) => app.emit("agents-changed", list),
            CoreEvent::AgentCacheExpiring(n) => {
                let shown = app
                    .notification()
                    .builder()
                    .title(&n.title)
                    .body(notice_body(&n))
                    .show();
                if let Err(err) = shown {
                    eprintln!("Ramuri: notification failed: {err}");
                }
                Ok(())
            }
            CoreEvent::AgentWaiting(n) => {
                let shown = app
                    .notification()
                    .builder()
                    .title(&n.title)
                    .body(wait_body(&n))
                    .show();
                if let Err(err) = shown {
                    eprintln!("Ramuri: notification failed: {err}");
                }
                Ok(())
            }
            CoreEvent::Fatal { message } => app.emit("fatal-error", json!({ "message": message })),
        };
        if let Err(err) = result {
            eprintln!("Ramuri: failed to emit core event: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ramuri_core::{
        ChecksState, GitHubAuth, GitHubHealth, GitHubRepoStatus, OpenPrList, RepoGitHubState,
        RepoId,
    };
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};
    use tauri::test::{mock_builder, mock_context, noop_assets};
    use tauri::Listener;

    #[test]
    fn github_events_mapped() {
        let app = mock_builder()
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let names = [
            "github-auth",
            "github-status",
            "commit-checks",
            "open-prs",
            "github-health",
        ];
        for name in names {
            let seen = seen.clone();
            app.listen(name, move |e| {
                seen.lock()
                    .unwrap()
                    .push((name.to_string(), e.payload().to_string()));
            });
        }
        let sink = TauriSink::new(app.handle().clone());
        sink.emit(CoreEvent::GitHubAuth(GitHubAuth::SignedOut));
        sink.emit(CoreEvent::GitHubStatus(GitHubRepoStatus {
            repo_id: RepoId(4),
            fetched_at: None,
            state: RepoGitHubState::Ok,
            stale: false,
            repo: None,
            branches: BTreeMap::new(),
        }));
        sink.emit(CoreEvent::CommitChecks {
            repo_id: RepoId(4),
            changes: BTreeMap::from([("abc".to_string(), ChecksState::Passed)]),
        });
        sink.emit(CoreEvent::OpenPrs {
            repo_id: RepoId(4),
            list: serde_json::from_value::<OpenPrList>(json!({
                "fetchedAt": "2026-11-20T10:00:00Z",
                "stale": false,
                "viewerLogin": "me",
                "prs": [],
                "truncated": false
            }))
            .expect("open pr list"),
        });
        sink.emit(CoreEvent::GitHubHealth(GitHubHealth {
            last_success_at: None,
            last_error: None,
            paused_until: None,
        }));
        let seen = seen.lock().unwrap();
        let got: Vec<&str> = seen.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(got, names);
        assert!(seen[2].1.contains("\"repoId\":4") && seen[2].1.contains("\"changes\""));
        assert!(seen[3].1.contains("\"repoId\":4") && seen[3].1.contains("\"list\""));
    }

    #[test]
    fn containers_event_mapped() {
        let app = mock_builder()
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink_seen = seen.clone();
        app.listen("containers-changed", move |e| {
            sink_seen.lock().unwrap().push(e.payload().to_string());
        });
        let sink = TauriSink::new(app.handle().clone());
        sink.emit(CoreEvent::ContainersChanged(
            ramuri_core::docker::ContainerList {
                rev: 3,
                groups: Vec::new(),
            },
        ));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains("\"rev\":3") && seen[0].contains("\"groups\":[]"));
    }

    #[test]
    fn agents_changed_event_name() {
        let app = mock_builder()
            .build(mock_context(noop_assets()))
            .expect("mock app");
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink_seen = seen.clone();
        app.listen("agents-changed", move |e| {
            sink_seen.lock().unwrap().push(e.payload().to_string());
        });
        let sink = TauriSink::new(app.handle().clone());
        sink.emit(CoreEvent::AgentsChanged(ramuri_core::agents::AgentList {
            rev: 5,
            agents: Vec::new(),
        }));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains("\"rev\":5") && seen[0].contains("\"agents\":[]"));
    }
}
