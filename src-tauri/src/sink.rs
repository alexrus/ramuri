//! Forwards core events to every window.

use branchkite_core::{CoreEvent, EventSink};
use serde_json::json;
use tauri::{AppHandle, Emitter, Runtime};

/// [`EventSink`] that emits each [`CoreEvent`] variant's payload under its own
/// event name, to every window.
///
/// `emit` may run while the core holds internal locks: it only calls
/// `app.emit`, never back into the core.
pub struct TauriSink<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> EventSink for TauriSink<R> {
    fn emit(&self, e: CoreEvent) {
        let app = &self.0;
        let result = match e {
            CoreEvent::RepoSnapshot(s) => app.emit("repo-snapshot", s),
            CoreEvent::GitJob(j) => app.emit("git-job", j),
            CoreEvent::GeneratorJob(e) => app.emit("generator-job", e),
            CoreEvent::SettingsChanged(s) => app.emit("settings-changed", s),
            CoreEvent::RepoStateChanged { repo_id, state } => app.emit(
                "repo-state-changed",
                json!({ "repoId": repo_id, "state": state }),
            ),
            CoreEvent::ReposAdded(r) => app.emit("repos-added", r),
            CoreEvent::ReposChanged(list) => app.emit("repos-changed", list),
            CoreEvent::RepoActivity(a) => app.emit("repo-activity", a),
            CoreEvent::Fatal { message } => app.emit("fatal-error", json!({ "message": message })),
        };
        if let Err(err) = result {
            eprintln!("BranchKite: failed to emit core event: {err}");
        }
    }
}
