import { SvelteMap } from "svelte/reactivity";
import { getRepoState, on, updateRepoState } from "../ipc";
import type { RepoId } from "../generated/RepoId";
import type { RepoState } from "../generated/RepoState";
import { selection } from "./selection.svelte";

const map = new SvelteMap<RepoId, RepoState>();
/** Ids with an event applied or a load in flight, so a late load never overwrites. */
const fresh = new Set<RepoId>();
const loading = new Set<RepoId>();

export const repoStates = {
  get(repoId: RepoId): RepoState | undefined {
    return map.get(repoId);
  },
};

/** RFC 7386 merge patch; the result also arrives via `repo-state-changed`. */
export async function patchRepoState(repoId: RepoId, patch: unknown): Promise<void> {
  const next = await updateRepoState(repoId, patch);
  map.set(repoId, next);
}

async function load(repoId: RepoId) {
  if (map.has(repoId) || loading.has(repoId)) return;
  loading.add(repoId);
  try {
    const state = await getRepoState(repoId);
    // a repo-state-changed event that landed meanwhile is newer
    if (state && !fresh.has(repoId)) map.set(repoId, state);
  } finally {
    loading.delete(repoId);
  }
}

/** Call after `initSelection`: loads the state of every repo in `selection.repos`. */
export async function initRepoStates(): Promise<void> {
  await on("repo-state-changed", ({ repoId, state }) => {
    fresh.add(repoId);
    map.set(repoId, state);
  });
  $effect.root(() => {
    $effect(() => {
      for (const repo of selection.repos) void load(repo.id);
    });
  });
}
