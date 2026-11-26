import type { RepoId } from "../generated/RepoId";
import { openInEditor, openSettings, revealRepo } from "../ipc";
import { errText } from "../merge/conflict";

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
