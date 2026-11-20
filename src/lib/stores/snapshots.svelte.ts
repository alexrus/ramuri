import { SvelteMap } from "svelte/reactivity";
import { getSnapshots, on } from "../ipc";
import type { RepoId } from "../generated/RepoId";
import type { RepoSnapshot } from "../generated/RepoSnapshot";
import { applySnapshot } from "./snapshot-logic";

const map = new SvelteMap<RepoId, RepoSnapshot>();

export const snapshots = {
  /** Newest snapshot per repo; may hold ids not (yet) in the repo list. */
  map: map as Map<RepoId, RepoSnapshot>,
  get(id: RepoId): RepoSnapshot | undefined {
    return map.get(id);
  },
};

/** Listeners added after the store applies a snapshot (e.g. selection re-resolve). */
const subscribers = new Set<() => void>();
export function onSnapshotsChanged(fn: () => void): () => void {
  subscribers.add(fn);
  return () => subscribers.delete(fn);
}

function apply(s: RepoSnapshot) {
  if (applySnapshot(map, s)) subscribers.forEach((fn) => fn());
}

/** Listen first, then fetch: an event landing before `get_snapshots` resolves wins. */
export async function initSnapshots(): Promise<void> {
  await on("repo-snapshot", apply);
  const all = await getSnapshots();
  all.forEach(apply);
}
