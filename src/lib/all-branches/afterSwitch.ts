import type { RepoId } from "../generated/RepoId";
import { onSnapshotsChanged, snapshots } from "../stores/snapshots.svelte";

/**
 * Resolves on the first snapshot whose head is the branch `name`, or after `timeoutMs`. Selecting a
 * branch the snapshot does not list yet would fall back to the repo, so callers wait first.
 */
export function waitForHead(repoId: RepoId, name: string, timeoutMs = 5000): Promise<void> {
  return new Promise((resolve) => {
    let off = () => {};
    let timer: ReturnType<typeof setTimeout> | undefined;
    const done = () => {
      clearTimeout(timer);
      off();
      resolve();
    };
    const check = () => {
      const head = snapshots.get(repoId)?.data?.head;
      if (head?.kind === "branch" && head.name === name) done();
    };
    off = onSnapshotsChanged(check);
    timer = setTimeout(done, timeoutMs);
    check();
  });
}
