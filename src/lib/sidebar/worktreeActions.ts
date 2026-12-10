import type { RepoId } from "../generated/RepoId";
import { openInEditor, revealRepo } from "../ipc";
import { openSettings } from "../stores/selection.svelte";
import { errText } from "../merge/conflict";
import { runningTerminals } from "../stores/terminals.svelte";

/**
 * Why "Remove worktree…" is disabled, or null when it is allowed: the worktree still has work
 * in it (a running terminal, or anything in Changes). Core re-checks; this only explains.
 */
export function removeBlockedReason(id: RepoId, changes: number): string | null {
  if (runningTerminals(id).length > 0) return "A terminal is running in this worktree";
  if (changes > 0) return "Commit or discard the changes first";
  return null;
}

export function revealWorktree(id: RepoId): void {
  void revealRepo(id).catch((e) => console.error("reveal_repo failed", e));
}

export async function openWorktreeInEditor(id: RepoId): Promise<void> {
  try {
    await openInEditor(id, ".");
  } catch (e) {
    // Same as the merge view: no editor configured sends the user to Settings.
    if (errText(e).includes("No external editor set")) void openSettings("tools");
    else console.error("open_in_editor failed", e);
  }
}
