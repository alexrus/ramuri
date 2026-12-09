//! On-demand read queries, run through `RepoHandle::query` (blocking pool).

pub mod branch_name;
pub mod files;
pub mod worktree_files;

pub use branch_name::{check_name, sanitize, NameCheck};
pub use files::{
    file_view, list_files, FileContent, FileListing, FileView, GutterMark, LastCommit, MarkKind,
};
pub use worktree_files::{worktree_files, FileStatus, LineCounts, WorktreeFile, WorktreeFiles};
