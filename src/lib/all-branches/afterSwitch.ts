import type { RepoData } from "../generated/RepoData";
import type { RepoId } from "../generated/RepoId";
import { onSnapshotsChanged, snapshots } from "../stores/snapshots.svelte";

/**
 * Resolves on the first snapshot whose head is the branch `name`, or after `timeoutMs`. Selecting a
 * branch the snapshot does not list yet would fall back to the repo, so callers wait first.
 */
export function waitForHead(repoId: RepoId, name: string, timeoutMs = 5000): Promise<void> {
  return waitFor(repoId, (d) => d.head.kind === "branch" && d.head.name === name, timeoutMs);
}

/** Resolves on the first snapshot that lists local branch `name` (after a rename), or after `timeoutMs`. */
export function waitForBranch(repoId: RepoId, name: string, timeoutMs = 5000): Promise<void> {
  return waitFor(repoId, (d) => d.localBranches?.some((b) => b.name === name) ?? false, timeoutMs);
}

function waitFor(repoId: RepoId, ready: (data: RepoData) => boolean, timeoutMs: number): Promise<void> {
  return new Promise((resolve) => {
    let off = () => {};
    let timer: ReturnType<typeof setTimeout> | undefined;
    const done = () => {
      clearTimeout(timer);
      off();
      resolve();
    };
    const check = () => {
      const data = snapshots.get(repoId)?.data;
      if (data && ready(data)) done();
    };
    off = onSnapshotsChanged(check);
    timer = setTimeout(done, timeoutMs);
    check();
  });
}
