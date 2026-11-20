import { SvelteMap } from "svelte/reactivity";
import { getActivity, on } from "../ipc";
import type { RepoActivity } from "../generated/RepoActivity";
import type { RepoActivityEntry } from "../generated/RepoActivityEntry";
import type { RepoId } from "../generated/RepoId";

const map = new SvelteMap<RepoId, RepoActivity>();

export const activity = {
  /** `undefined` until the repo's first entry arrives. */
  get(repoId: RepoId): RepoActivity | undefined {
    return map.get(repoId);
  },
};

/** Listen first, then fetch: an event that landed before `get_activity` resolves wins. */
export async function initActivity(): Promise<void> {
  const seen = new Set<RepoId>();
  await on("repo-activity", (e) => {
    seen.add(e.repoId);
    map.set(e.repoId, e.activity);
  });
  const all: RepoActivityEntry[] = await getActivity();
  for (const e of all) if (!seen.has(e.repoId)) map.set(e.repoId, e.activity);
}
