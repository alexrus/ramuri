//! Linked worktrees as auto-managed child entries (spec: Worktrees,
//! Detection / Ownership). The parent's scan publishes its linked worktree
//! list; [`WorktreeTee`] forwards it to a task in `Core`, which reconciles
//! the registry on the blocking pool ([`super::core::Inner::reconcile_children`]).

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::mpsc;

use crate::ids::RepoId;
use crate::registry::RepoInfo;
use crate::runtime::events::{CoreEvent, EventSink, SnapshotStatus};
use crate::snapshot::LinkedWorktree;

/// A parent's linked worktree list, as its last fresh scan read it.
pub(crate) type LinkedList = (RepoId, Vec<LinkedWorktree>);

/// What reconciling one parent's children changes.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ReconcilePlan {
    /// Roots to register as children (new, or adopted when already registered).
    pub add: Vec<PathBuf>,
    /// Children whose worktree is no longer listed.
    pub remove: Vec<RepoId>,
}

/// `add` = listed roots with no child at that root; a prunable entry (its
/// folder is gone) is never added, but keeps an existing child. `remove` =
/// children whose root is not listed.
pub(crate) fn plan_reconcile(listed: &[LinkedWorktree], children: &[RepoInfo]) -> ReconcilePlan {
    let add = listed
        .iter()
        .filter(|w| !w.prunable && !children.iter().any(|c| c.root == w.root))
        .map(|w| w.root.clone())
        .collect();
    let remove = children
        .iter()
        .filter(|c| !listed.iter().any(|w| w.root == c.root))
        .map(|c| c.id)
        .collect();
    ReconcilePlan { add, remove }
}

/// Forwards the linked worktree list of every fresh snapshot to the
/// reconcile task. Stale data (cached at startup, or kept on an error) is
/// not forwarded: it could re-add a removed worktree.
pub(crate) struct WorktreeTee {
    pub inner: Arc<dyn EventSink>,
    pub tx: mpsc::UnboundedSender<LinkedList>,
}

impl EventSink for WorktreeTee {
    fn emit(&self, e: CoreEvent) {
        if let CoreEvent::RepoSnapshot(s) = &e {
            if let (SnapshotStatus::Fresh, Some(data)) = (&s.status, &s.data) {
                // The task may have stopped; the event still goes on.
                let _ = self.tx.send((s.repo_id, data.linked_worktrees.clone()));
            }
        }
        self.inner.emit(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::Head;

    fn listed(root: &str, prunable: bool) -> LinkedWorktree {
        LinkedWorktree {
            root: PathBuf::from(root),
            head: Head::Branch { name: "b".into() },
            prunable,
            locked: false,
        }
    }

    fn child(id: u64, root: &str) -> RepoInfo {
        RepoInfo {
            id: RepoId(id),
            root: PathBuf::from(root),
            name: "c".into(),
            identity: None,
            parent: Some(RepoId(1)),
        }
    }

    #[test]
    fn plan_adds_new_and_removes_gone() {
        let plan = plan_reconcile(
            &[listed("/w/a", false), listed("/w/b", false)],
            &[child(2, "/w/a"), child(3, "/w/gone")],
        );
        assert_eq!(plan.add, [PathBuf::from("/w/b")]);
        assert_eq!(plan.remove, [RepoId(3)]);
    }

    #[test]
    fn plan_never_adds_prunable() {
        let plan = plan_reconcile(
            &[listed("/w/new", true), listed("/w/kept", true)],
            &[child(2, "/w/kept")],
        );
        assert!(plan.add.is_empty(), "{plan:?}");
        assert!(plan.remove.is_empty(), "a prunable entry keeps its child");
    }

    #[test]
    fn empty_list_removes_every_child() {
        let plan = plan_reconcile(&[], &[child(2, "/w/a"), child(3, "/w/b")]);
        assert!(plan.add.is_empty());
        assert_eq!(plan.remove, [RepoId(2), RepoId(3)]);
    }
}
