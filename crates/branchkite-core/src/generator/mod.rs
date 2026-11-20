//! Commit message generator (spec 3: Generator): detects the user's `claude`
//! / `codex` CLI, builds a prompt from the staged changes and runs the CLI as
//! a cancellable per-repo job outside the write queue. It never commits; the
//! message replaces the field through a `GeneratorJob` event.

mod api;
pub mod detect;
pub mod prompt;
pub mod run;

pub use detect::GeneratorAvailability;
