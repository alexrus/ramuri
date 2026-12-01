import type { RepoActivity } from "../generated/RepoActivity";
import type { RepoId } from "../generated/RepoId";
import type { RepoInfo } from "../generated/RepoInfo";

/** Drop ids of removed repos, append new repos in `repos` order. Linked worktrees (children) never appear. */
export function normalizeOrder(order: RepoId[], all: RepoInfo[]): RepoId[] {
  const repos = all.filter((r) => r.parent === null);
  const known = new Set(repos.map((r) => r.id));
  const seen = new Set<RepoId>();
  const out: RepoId[] = [];
  for (const id of order) {
    if (known.has(id) && !seen.has(id)) {
      seen.add(id);
      out.push(id);
    }
  }
  for (const r of repos) {
    if (!seen.has(r.id)) {
      seen.add(r.id);
      out.push(r.id);
    }
  }
  return out;
}

/** Split repos into active / inactive, both in global order. Unknown activity counts as active. */
export function orderedSections(
  all: RepoInfo[],
  order: RepoId[],
  activityOf: (id: RepoId) => RepoActivity | undefined,
): { active: RepoInfo[]; inactive: RepoInfo[] } {
  const repos = all.filter((r) => r.parent === null);
  const byId = new Map(repos.map((r) => [r.id, r]));
  const active: RepoInfo[] = [];
  const inactive: RepoInfo[] = [];
  for (const id of normalizeOrder(order, repos)) {
    const repo = byId.get(id)!;
    (activityOf(id)?.kind === "inactive" ? inactive : active).push(repo);
  }
  return { active, inactive };
}

/**
 * Move `moved` to position `k` of its section. It lands right before the section's current k-th
 * repo (section without `moved`) in the global list, or right after the section's last when k is
 * past the end.
 */
export function reorder(order: RepoId[], section: RepoId[], moved: RepoId, k: number): RepoId[] {
  return insertAt(order, section, [moved], k);
}

/**
 * Place `ids` (as a block, in the given order) at position `k` of `section`. Same rule as
 * `reorder`: before the section's k-th id (section without `ids`) in the global list, after its
 * last when k is past the end, at the very end when the section is empty. `ids` may or may not
 * already be in `order`.
 */
export function insertAt(order: RepoId[], section: RepoId[], ids: RepoId[], k: number): RepoId[] {
  const drop = new Set(ids);
  const rest = order.filter((id) => !drop.has(id));
  const sec = section.filter((id) => !drop.has(id));
  if (sec.length === 0) return [...rest, ...ids];
  const i = k < sec.length ? rest.indexOf(sec[Math.max(0, k)]) : rest.indexOf(sec[sec.length - 1]) + 1;
  return [...rest.slice(0, i), ...ids, ...rest.slice(i)];
}

/** Ids whose agent rows the sidebar renders: each active card and its linked worktrees. */
export function activeCardRepoIds(
  all: RepoInfo[],
  order: RepoId[],
  activityOf: (id: RepoId) => RepoActivity | undefined,
): RepoId[] {
  const active = new Set(orderedSections(all, order, activityOf).active.map((r) => r.id));
  return all.filter((r) => active.has(r.parent ?? r.id)).map((r) => r.id);
}
