//! Per-repo file watcher (spec: Watching and scanning, Activity signal).
//!
//! One `notify` watcher per repo, recursive, on the work tree plus the git
//! dir and the common dir when they lie outside it. The notify callback maps
//! each event to an [`FsBatch`] (a few flags) and hands it to the repo actor
//! over a bounded channel with `try_send`. A full channel merges the flags
//! into [`WatchShared::overflow`], which the actor drains with every batch it
//! receives, so no flag is ever lost.
//!
//! Path filter (plan's call):
//! - Inside the git dir (or the common dir): `objects/**`, `*.lock` and
//!   `logs/**` except `logs/HEAD` are ignored. Every other path is relevant
//!   (a scan), but not activity on its own.
//! - Work-tree paths ignored by git (gix exclude stack, rebuilt at every
//!   scan, so a `.gitignore` change takes effect with the scan it triggers)
//!   are dropped.
//! - Any other work-tree path is relevant and counts as activity.
//!
//! Compose (spec "When to re-discover"): a compose file, or a folder that
//! appeared holding a base compose file, sets `COMPOSE` (re-discover); a
//! folder that may be gone sets `COMPOSE_GONE` (prune, no walk).

use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::docker::discover::{is_compose_related, BASE_NAMES};
use notify::event::{CreateKind, EventKind, ModifyKind};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc;

/// Capacity of the watcher-to-actor channel. Overflow is lossless (see
/// [`WatchShared::overflow`]), so this only bounds memory.
pub const FS_CHANNEL_CAPACITY: usize = 64;

/// What one notify callback saw, as flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FsBatch(u8);

impl FsBatch {
    /// A path that warrants a (debounced) scan.
    pub const RELEVANT: u8 = 1;
    /// A non-ignored work-tree path changed.
    pub const ACTIVITY: u8 = 1 << 1;
    /// The work-tree root is gone.
    pub const ROOT_REMOVED: u8 = 1 << 2;
    /// The watcher reported an error or lost events: reconcile the repo.
    pub const RESCAN: u8 = 1 << 3;
    /// A work-tree path that may add or change a compose project: a compose
    /// file, or a folder that appeared holding one. Re-discovers the repo.
    pub const COMPOSE: u8 = 1 << 4;
    /// A work-tree folder may be gone: drops discovered projects whose
    /// folder or base file no longer exists, without a walk.
    pub const COMPOSE_GONE: u8 = 1 << 5;

    pub fn from_bits(bits: u8) -> FsBatch {
        FsBatch(bits)
    }

    pub fn bits(self) -> u8 {
        self.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn relevant(self) -> bool {
        self.0 & Self::RELEVANT != 0
    }

    pub fn activity(self) -> bool {
        self.0 & Self::ACTIVITY != 0
    }

    pub fn root_removed(self) -> bool {
        self.0 & Self::ROOT_REMOVED != 0
    }

    pub fn rescan(self) -> bool {
        self.0 & Self::RESCAN != 0
    }

    pub fn compose(self) -> bool {
        self.0 & Self::COMPOSE != 0
    }

    pub fn compose_gone(self) -> bool {
        self.0 & Self::COMPOSE_GONE != 0
    }
}

/// What the actor's compose hook is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposeFs {
    /// `FsBatch::COMPOSE`: discover the repo again.
    Changed,
    /// `FsBatch::COMPOSE_GONE`: drop projects whose folder or file is gone.
    Gone,
}

/// State shared between a repo actor, its scans and its watcher callback.
#[derive(Default)]
pub struct WatchShared {
    /// Gitignore matcher, rebuilt at every scan. `None` until the first
    /// scan built one; without it no work-tree path is dropped.
    matcher: Mutex<Option<IgnoreMatcher>>,
    /// Flags of batches that did not fit in the channel. The actor drains
    /// them with every batch it receives.
    overflow: AtomicU8,
    /// Roots of nested linked worktrees, relative to the work-tree root.
    /// Their files belong to the child repo: never relevant to this one.
    excluded: Mutex<Vec<PathBuf>>,
}

impl WatchShared {
    pub fn new() -> WatchShared {
        WatchShared::default()
    }

    /// Takes the flags of batches that did not fit in the channel.
    pub fn take_overflow(&self) -> FsBatch {
        FsBatch(self.overflow.swap(0, Ordering::AcqRel))
    }

    /// Replaces the nested linked-worktree roots (relative to the work-tree
    /// root) whose paths the watcher drops.
    pub fn set_excluded(&self, rel_roots: Vec<PathBuf>) {
        *lock(&self.excluded) = rel_roots;
    }

    fn is_excluded(&self, rel: &Path) -> bool {
        lock(&self.excluded).iter().any(|r| rel.starts_with(r))
    }

    fn set_matcher(&self, matcher: IgnoreMatcher) {
        *lock(&self.matcher) = Some(matcher);
    }

    fn is_ignored(&self, rel: &Path, is_dir: bool) -> bool {
        lock(&self.matcher)
            .as_mut()
            .is_some_and(|m| m.is_ignored(rel, is_dir))
    }
}

/// Canonical directories of one repo, resolved with gix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoDirs {
    pub root: PathBuf,
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
}

impl RepoDirs {
    /// Resolves the git dir and common dir of the repo opened at `root`.
    pub fn resolve(root: &Path, repo: &gix::Repository) -> io::Result<RepoDirs> {
        Ok(RepoDirs {
            root: root.canonicalize()?,
            git_dir: repo.git_dir().canonicalize()?,
            common_dir: repo.common_dir().canonicalize()?,
        })
    }

    /// Directories to watch recursively: the root, plus the git dir and the
    /// common dir when they lie outside everything already watched.
    pub fn watch_roots(&self) -> Vec<&Path> {
        let mut roots: Vec<&Path> = vec![&self.root];
        // The common dir first: a linked worktree's git dir lies inside it.
        for dir in [&self.common_dir, &self.git_dir] {
            if !roots.iter().any(|r| dir.starts_with(r)) {
                roots.push(dir);
            }
        }
        roots
    }
}

/// Answers "is this work-tree path ignored by git?" (gix exclude stack).
pub struct IgnoreMatcher {
    stack: gix::worktree::Stack,
}

impl IgnoreMatcher {
    /// Builds the exclude stack of `repo` (`.gitignore` files, `info/exclude`,
    /// `core.excludesFile`). Blocking: reads the index.
    pub fn build(repo: &gix::Repository) -> Option<IgnoreMatcher> {
        let index = repo.index_or_empty().ok()?;
        let state: &gix::index::State = &index;
        let stack = repo
            .excludes(
                state,
                None,
                gix::worktree::stack::state::ignore::Source::WorktreeThenIdMappingIfNotSkipped,
            )
            .ok()?
            .detach();
        Some(IgnoreMatcher { stack })
    }

    /// `rel` is relative to the work-tree root. An excluded ancestor
    /// directory excludes the path too. Lookup errors count as not ignored.
    pub fn is_ignored(&mut self, rel: &Path, is_dir: bool) -> bool {
        let mode = is_dir.then_some(gix::index::entry::Mode::DIR);
        // Ignore files are read from the work tree only: no object lookups.
        self.stack
            .at_path(rel, mode, &gix::objs::find::Never)
            .is_ok_and(|p| p.is_excluded())
    }
}

/// What [`prepare`] found: `None` fields when the repo cannot be opened or
/// the watcher cannot start (the next scan tries again).
#[derive(Default)]
pub struct Prepared {
    pub dirs: Option<RepoDirs>,
    pub watcher: Option<RecommendedWatcher>,
}

/// Opens the repo at `root`, resolves its [`RepoDirs`], rebuilds the shared
/// ignore matcher and, when `start` is set, starts a watcher. Blocking
/// (gix); runs at the start of every scan.
pub fn prepare(
    root: &Path,
    shared: &Arc<WatchShared>,
    tx: &mpsc::Sender<FsBatch>,
    start: bool,
) -> Prepared {
    let Ok(repo) = gix::open(root) else {
        return Prepared::default();
    };
    if let Some(matcher) = IgnoreMatcher::build(&repo) {
        shared.set_matcher(matcher);
    }
    let dirs = RepoDirs::resolve(root, &repo).ok();
    let watcher = match (&dirs, start) {
        (Some(dirs), true) => start_watcher(dirs, shared.clone(), tx.clone()).ok(),
        _ => None,
    };
    Prepared { dirs, watcher }
}

/// Starts a recursive watcher on the repo's [`RepoDirs::watch_roots`]. Each
/// notify callback becomes one [`FsBatch`] sent on `tx` (empty ones are
/// skipped).
pub fn start_watcher(
    dirs: &RepoDirs,
    shared: Arc<WatchShared>,
    tx: mpsc::Sender<FsBatch>,
) -> notify::Result<RecommendedWatcher> {
    let callback_dirs = dirs.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        let batch = match res {
            Ok(event) => classify_event(&callback_dirs, &shared, &event),
            Err(_) => FsBatch(FsBatch::RESCAN),
        };
        // The root check is a single stat, cheap next to the event itself.
        let batch = if callback_dirs.root.exists() {
            batch
        } else {
            FsBatch(FsBatch::ROOT_REMOVED)
        };
        deliver(&shared, &tx, batch);
    })?;
    for root in dirs.watch_roots() {
        watcher.watch(root, RecursiveMode::Recursive)?;
    }
    Ok(watcher)
}

/// Sends `batch`. On a full channel, merges its flags into the overflow
/// field, then sends an empty wake-up batch: if that one does not fit
/// either, the queued batches wake the actor, and it reads the overflow
/// after the flags were stored.
fn deliver(shared: &WatchShared, tx: &mpsc::Sender<FsBatch>, batch: FsBatch) {
    if batch.is_empty() {
        return;
    }
    if let Err(mpsc::error::TrySendError::Full(batch)) = tx.try_send(batch) {
        shared.overflow.fetch_or(batch.bits(), Ordering::AcqRel);
        let _ = tx.try_send(FsBatch::default());
    }
    // A closed channel means the actor is gone: nothing to do.
}

fn classify_event(dirs: &RepoDirs, shared: &WatchShared, event: &Event) -> FsBatch {
    let mut bits = 0;
    if event.need_rescan() {
        bits |= FsBatch::RESCAN;
    }
    if matches!(event.kind, EventKind::Access(_)) {
        return FsBatch(bits);
    }
    let removal = matches!(
        event.kind,
        EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
    );
    for (i, path) in event.paths.iter().enumerate() {
        if path == &dirs.root {
            if removal {
                // Missing roots are caught by the caller's exists() check;
                // a root replaced in place is reconciled.
                bits |= FsBatch::RESCAN;
            }
            continue;
        }
        let class = classify_path(dirs, shared, path);
        bits |= class.bits();
        // ACTIVITY means a non-ignored, non-excluded work-tree path.
        if class.activity() {
            bits |= compose_bits(event, i, path);
        }
    }
    FsBatch(bits)
}

/// `COMPOSE` / `COMPOSE_GONE` for the `i`th path of `event` (a non-ignored
/// work-tree path). A compose file re-discovers; a folder that appeared
/// re-discovers only when it holds a base compose file; a folder that may
/// be gone only prunes. Plain files never walk the repo.
fn compose_bits(event: &Event, i: usize, path: &Path) -> u8 {
    use notify::event::{RemoveKind, RenameMode};
    if path.file_name().is_some_and(is_compose_related) {
        return FsBatch::COMPOSE;
    }
    let holds_compose = || {
        path.is_dir()
            && BASE_NAMES
                .iter()
                .any(|n| path.join(n).symlink_metadata().is_ok())
    };
    // A removed or renamed-away path cannot be probed: judge by the event
    // kind, and by the extension when the kind does not say (folders
    // rarely have one).
    let maybe_dir = || path.extension().is_none();
    let gone = |yes: bool| if yes { FsBatch::COMPOSE_GONE } else { 0 };
    match event.kind {
        EventKind::Create(CreateKind::Folder | CreateKind::Any | CreateKind::Other) => {
            if holds_compose() {
                FsBatch::COMPOSE
            } else {
                0
            }
        }
        EventKind::Remove(RemoveKind::File) => 0,
        EventKind::Remove(RemoveKind::Folder) => gone(!path.exists()),
        EventKind::Remove(_) => gone(!path.exists() && maybe_dir()),
        EventKind::Modify(ModifyKind::Name(mode)) => {
            if path.exists() {
                if holds_compose() {
                    FsBatch::COMPOSE
                } else {
                    0
                }
            } else if mode == RenameMode::Both && i == 0 {
                // Paired rename: the destination tells what moved.
                gone(event.paths.get(1).is_none_or(|to| to.is_dir()))
            } else {
                gone(maybe_dir())
            }
        }
        _ => 0,
    }
}

/// Flags for one changed path.
fn classify_path(dirs: &RepoDirs, shared: &WatchShared, path: &Path) -> FsBatch {
    for git in [&dirs.git_dir, &dirs.common_dir] {
        if let Ok(rel) = path.strip_prefix(git) {
            return if git_path_relevant(rel) {
                FsBatch(FsBatch::RELEVANT)
            } else {
                FsBatch::default()
            };
        }
    }
    let Ok(rel) = path.strip_prefix(&dirs.root) else {
        return FsBatch::default();
    };
    // A `.git` that is not our git dir: a gitfile or a nested repo's dir.
    if rel.components().next() == Some(Component::Normal(".git".as_ref())) {
        return FsBatch::default();
    }
    if shared.is_excluded(rel) || shared.is_ignored(rel, path.is_dir()) {
        return FsBatch::default();
    }
    FsBatch(FsBatch::RELEVANT | FsBatch::ACTIVITY)
}

/// `rel` is relative to the git dir or the common dir.
fn git_path_relevant(rel: &Path) -> bool {
    if rel
        .file_name()
        .is_some_and(|n| n.to_string_lossy().ends_with(".lock"))
    {
        return false;
    }
    let mut parts = rel.components();
    match parts.next() {
        // Another linked worktree's admin dir: only its existence and the
        // files that change what it is count; its index and logs are noise.
        Some(Component::Normal(first)) if first == "worktrees" => {
            let _name = parts.next();
            match parts.next() {
                None => true,
                Some(Component::Normal(f)) if parts.next().is_none() => {
                    f == "HEAD" || f == "gitdir" || f == "locked"
                }
                Some(_) => false,
            }
        }
        Some(Component::Normal(first)) if first == "objects" => false,
        Some(Component::Normal(first)) if first == "logs" => rel == Path::new("logs/HEAD"),
        _ => true,
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // The matcher is rebuilt at every scan; a panic mid-lookup leaves at
    // worst a stale cache inside it.
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirs() -> RepoDirs {
        RepoDirs {
            root: PathBuf::from("/r"),
            git_dir: PathBuf::from("/r/.git"),
            common_dir: PathBuf::from("/r/.git"),
        }
    }

    fn event(kind: EventKind, path: &str) -> Event {
        Event::new(kind).add_path(PathBuf::from(path))
    }

    fn modify(path: &str) -> Event {
        event(EventKind::Modify(ModifyKind::Any), path)
    }

    #[test]
    fn classify_marks_compose_files() {
        let shared = WatchShared::new();
        let d = dirs();
        for p in ["/r/infra/compose.yaml", "/r/.env"] {
            let b = classify_event(&d, &shared, &modify(p));
            assert!(b.compose(), "{p}");
        }
        let b = classify_event(&d, &shared, &modify("/r/src/main.rs"));
        assert!(!b.compose());
        assert!(b.activity());
    }

    fn rename(path: &str) -> Event {
        event(
            EventKind::Modify(ModifyKind::Name(notify::event::RenameMode::Any)),
            path,
        )
    }

    fn remove(kind: notify::event::RemoveKind, path: &str) -> Event {
        event(EventKind::Remove(kind), path)
    }

    /// Dirs rooted at a temp folder holding `infra/compose.yaml`, `empty/`
    /// and `src/a.rs`.
    fn tmp_dirs() -> (tempfile::TempDir, RepoDirs) {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("infra")).unwrap();
        std::fs::write(root.join("infra/compose.yaml"), "").unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "").unwrap();
        let d = RepoDirs {
            root: root.clone(),
            git_dir: root.join(".git"),
            common_dir: root.join(".git"),
        };
        (tmp, d)
    }

    fn at(d: &RepoDirs, rel: &str) -> String {
        d.root.join(rel).to_str().unwrap().to_owned()
    }

    #[test]
    fn classify_marks_gone_folder() {
        let shared = WatchShared::new();
        let b = classify_event(
            &dirs(),
            &shared,
            &remove(notify::event::RemoveKind::Folder, "/r/infra"),
        );
        assert!(b.compose_gone());
        assert!(!b.compose());
        // A folder created and gone again, or one without compose files: nothing.
        let b = classify_event(
            &dirs(),
            &shared,
            &event(EventKind::Create(CreateKind::Folder), "/r/new"),
        );
        assert!(!b.compose() && !b.compose_gone());
    }

    #[test]
    fn classify_marks_new_folder_with_compose() {
        let shared = WatchShared::new();
        let (_tmp, d) = tmp_dirs();
        for e in [
            rename(&at(&d, "infra")),
            event(EventKind::Create(CreateKind::Folder), &at(&d, "infra")),
        ] {
            let b = classify_event(&d, &shared, &e);
            assert!(b.compose(), "{e:?}");
            assert!(!b.compose_gone(), "{e:?}");
        }
        for e in [
            rename(&at(&d, "empty")),
            event(EventKind::Create(CreateKind::Folder), &at(&d, "empty")),
        ] {
            let b = classify_event(&d, &shared, &e);
            assert!(!b.compose() && !b.compose_gone(), "{e:?}");
            assert!(b.activity());
        }
    }

    #[test]
    fn classify_plain_file_delete_or_rename_is_not_compose() {
        let shared = WatchShared::new();
        let (_tmp, d) = tmp_dirs();
        let gone = at(&d, "src/b.rs");
        let both = Event::new(EventKind::Modify(ModifyKind::Name(
            notify::event::RenameMode::Both,
        )))
        .add_path(PathBuf::from(&gone))
        .add_path(d.root.join("src/a.rs"));
        for e in [
            remove(notify::event::RemoveKind::File, &gone),
            remove(notify::event::RemoveKind::Any, &gone),
            rename(&gone),
            rename(&at(&d, "src/a.rs")),
            both,
        ] {
            let b = classify_event(&d, &shared, &e);
            assert!(!b.compose() && !b.compose_gone(), "{e:?}: {b:?}");
            assert!(b.activity(), "{e:?}");
        }
    }

    #[test]
    fn classify_removed_compose_file_rediscovers() {
        let shared = WatchShared::new();
        let b = classify_event(
            &dirs(),
            &shared,
            &remove(notify::event::RemoveKind::File, "/r/infra/compose.yaml"),
        );
        assert!(b.compose());
    }

    #[test]
    fn classify_excluded_compose_not_marked() {
        let shared = WatchShared::new();
        shared.set_excluded(vec![PathBuf::from("wt/a")]);
        let b = classify_event(&dirs(), &shared, &modify("/r/wt/a/compose.yaml"));
        assert_eq!(b, FsBatch::default());
    }

    #[test]
    fn classify_ignored_compose_not_marked() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let repo = gix::init(&root).unwrap();
        std::fs::write(root.join(".gitignore"), "node_modules\n").unwrap();
        let shared = WatchShared::new();
        shared.set_matcher(IgnoreMatcher::build(&repo).expect("matcher"));
        let d = RepoDirs {
            root: root.clone(),
            git_dir: root.join(".git"),
            common_dir: root.join(".git"),
        };
        let ignored = root.join("node_modules/x/compose.yaml");
        let b = classify_event(&d, &shared, &modify(ignored.to_str().unwrap()));
        assert_eq!(b, FsBatch::default());
        let kept = root.join("infra/compose.yaml");
        let b = classify_event(&d, &shared, &modify(kept.to_str().unwrap()));
        assert!(b.compose());
    }

    #[test]
    fn classify_marks_gone_rename() {
        let shared = WatchShared::new();
        let b = classify_event(&dirs(), &shared, &rename("/r/infra"));
        assert!(b.compose_gone());
        assert!(!b.compose());
    }

    #[test]
    fn git_dir_filter() {
        assert!(git_path_relevant(Path::new("HEAD")));
        assert!(git_path_relevant(Path::new("index")));
        assert!(git_path_relevant(Path::new("refs/heads/main")));
        assert!(git_path_relevant(Path::new("logs/HEAD")));
        assert!(git_path_relevant(Path::new("")));
        assert!(!git_path_relevant(Path::new("logs/refs/heads/main")));
        assert!(!git_path_relevant(Path::new("objects/ab/cdef")));
        assert!(!git_path_relevant(Path::new("index.lock")));
        assert!(!git_path_relevant(Path::new("refs/heads/main.lock")));
    }

    #[test]
    fn path_classes_without_matcher() {
        let shared = WatchShared::new();
        let d = dirs();
        let class = |p: &str| classify_path(&d, &shared, Path::new(p));
        assert_eq!(
            class("/r/src/a.rs"),
            FsBatch(FsBatch::RELEVANT | FsBatch::ACTIVITY)
        );
        assert_eq!(class("/r/.git/HEAD"), FsBatch(FsBatch::RELEVANT));
        assert_eq!(class("/r/.git/objects/ab/cd"), FsBatch::default());
        assert_eq!(class("/elsewhere/x"), FsBatch::default());
    }

    #[test]
    fn classify_drops_child_root_paths() {
        let shared = WatchShared::new();
        shared.set_excluded(vec![PathBuf::from("wt/a")]);
        let d = dirs();
        let class = |p: &str| classify_path(&d, &shared, Path::new(p));
        assert_eq!(class("/r/wt/a/src/x.rs"), FsBatch::default());
        assert_eq!(class("/r/wt/a"), FsBatch::default());
        assert_eq!(
            class("/r/wt/b.rs"),
            FsBatch(FsBatch::RELEVANT | FsBatch::ACTIVITY)
        );
        assert_eq!(
            class("/r/wt/ab/x.rs"),
            FsBatch(FsBatch::RELEVANT | FsBatch::ACTIVITY)
        );
    }

    #[test]
    fn worktrees_admin_paths_relevance() {
        for p in [
            "worktrees/a",
            "worktrees/a/HEAD",
            "worktrees/a/gitdir",
            "worktrees/a/locked",
        ] {
            assert!(git_path_relevant(Path::new(p)), "{p}");
        }
        for p in [
            "worktrees/a/index",
            "worktrees/a/logs/HEAD",
            "worktrees/a/ORIG_HEAD",
        ] {
            assert!(!git_path_relevant(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn own_git_dir_still_relevant() {
        let shared = WatchShared::new();
        let d = RepoDirs {
            root: PathBuf::from("/wt"),
            git_dir: PathBuf::from("/main/.git/worktrees/a"),
            common_dir: PathBuf::from("/main/.git"),
        };
        let class = |p: &str| classify_path(&d, &shared, Path::new(p));
        assert_eq!(
            class("/main/.git/worktrees/a/index"),
            FsBatch(FsBatch::RELEVANT)
        );
        assert_eq!(
            class("/main/.git/worktrees/a/logs/HEAD"),
            FsBatch(FsBatch::RELEVANT)
        );
        assert_eq!(class("/main/.git/worktrees/b/index"), FsBatch::default());
        assert_eq!(
            class("/main/.git/worktrees/b/HEAD"),
            FsBatch(FsBatch::RELEVANT)
        );
    }

    #[test]
    fn watch_roots_skip_nested_dirs() {
        assert_eq!(dirs().watch_roots(), vec![Path::new("/r")]);
        let linked = RepoDirs {
            root: PathBuf::from("/wt"),
            git_dir: PathBuf::from("/main/.git/worktrees/wt"),
            common_dir: PathBuf::from("/main/.git"),
        };
        assert_eq!(
            linked.watch_roots(),
            vec![Path::new("/wt"), Path::new("/main/.git")]
        );
    }

    #[test]
    fn overflow_is_lossless() {
        let shared = WatchShared::new();
        let (tx, mut rx) = mpsc::channel(1);
        deliver(&shared, &tx, FsBatch(FsBatch::RELEVANT));
        deliver(&shared, &tx, FsBatch(FsBatch::ACTIVITY));
        deliver(&shared, &tx, FsBatch(FsBatch::ROOT_REMOVED));
        assert_eq!(rx.try_recv().unwrap(), FsBatch(FsBatch::RELEVANT));
        assert_eq!(
            shared.take_overflow(),
            FsBatch(FsBatch::ACTIVITY | FsBatch::ROOT_REMOVED)
        );
        assert!(shared.take_overflow().is_empty());
    }
}
