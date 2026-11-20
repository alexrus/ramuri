import { listRepos, on, setSelection } from "../ipc";
import type { RepoInfo } from "../generated/RepoInfo";
import { snapshots, onSnapshotsChanged } from "./snapshots.svelte";
import {
  NONE,
  parseSelection,
  resolveSelection,
  sameSelection,
  type Selection,
} from "./selection-logic";

let current = $state<Selection>(NONE);
let repoList = $state<RepoInfo[]>([]);

export const selection = {
  get value(): Selection {
    return current;
  },
  get repos(): RepoInfo[] {
    return repoList;
  },
};

function reresolve() {
  const next = resolveSelection(current, repoList, snapshots.map);
  if (!sameSelection(next, current)) {
    current = next;
    void setSelection(next).catch(() => {});
  }
}

export async function select(sel: Selection): Promise<void> {
  const resolved = resolveSelection(sel, repoList, snapshots.map);
  current = resolved;
  await setSelection(resolved);
}

/**
 * Call after `initSnapshots`. `lastSelection` is `settings.ui.lastSelection`;
 * it is resolved once repos and snapshots are loaded.
 */
export async function initSelection(lastSelection: unknown): Promise<void> {
  let eventSeen = false;
  await on("repos-changed", (repos) => {
    eventSeen = true;
    repoList = repos;
    reresolve();
  });
  onSnapshotsChanged(reresolve);
  const listed = await listRepos();
  // a repos-changed event that landed meanwhile is newer
  if (!eventSeen) repoList = listed;
  const restored = resolveSelection(parseSelection(lastSelection), repoList, snapshots.map);
  current = restored;
  // Core was started with the raw last repo; tell it the resolved selection.
  if (!sameSelection(restored, parseSelection(lastSelection))) {
    void setSelection(restored).catch(() => {});
  }
}
