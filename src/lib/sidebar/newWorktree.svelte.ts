import { SvelteSet } from "svelte/reactivity";
import { waitForBranch } from "../all-branches/afterSwitch";
import type { NewWorktree } from "../generated/NewWorktree";
import type { RepoId } from "../generated/RepoId";
import { addWorktree } from "../ipc";
import { onReposChanged, select, selection } from "../stores/selection.svelte";
import { childByRoot } from "../stores/worktrees";

/** Parents with a worktree create in flight. */
const busy = new SvelteSet<RepoId>();

export const worktreeBusy = {
  has(parent: RepoId): boolean {
    return busy.has(parent);
  },
};

/**
 * Resolves with the id of `parent`'s child entry at `root` once the repo list has it, or `null`
 * after `timeoutMs` (the watcher may be slow, or git left the worktree half-written).
 */
export function waitForChild(parent: RepoId, root: string, timeoutMs = 15000): Promise<RepoId | null> {
  return new Promise((resolve) => {
    let off = () => {};
    let timer: ReturnType<typeof setTimeout> | undefined;
    const done = (id: RepoId | null) => {
      clearTimeout(timer);
      off();
      resolve(id);
    };
    const check = () => {
      const child = childByRoot(selection.repos, parent, root);
      if (child) done(child.id);
    };
    off = onReposChanged(check);
    timer = setTimeout(() => done(null), timeoutMs);
    check();
  });
}

/**
 * Creates a worktree of main checkout `parent` and selects its branch once the child entry and
 * its snapshot exist. Git's error goes to `onError`; on a timeout the selection is left alone.
 */
export async function createWorktree(parent: RepoId, spec: NewWorktree, onError: (message: string) => void): Promise<void> {
  busy.add(parent);
  try {
    let root: string;
    try {
      root = await addWorktree(parent, spec);
    } catch (e) {
      onError(String(e));
      return;
    }
    const child = await waitForChild(parent, root);
    if (child === null) return;
    // Selecting a branch the snapshot does not list yet would fall back to the repo.
    await waitForBranch(child, spec.name);
    await select({ kind: "branch", repoId: child, name: spec.name });
  } finally {
    busy.delete(parent);
  }
}
