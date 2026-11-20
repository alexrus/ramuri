import type { RepoData } from "../generated/RepoData";

/**
 * Existing `prefix/` of local branches (first slash only) that start with `typed`, ranked by
 * member count, then name. A prefix equal to what is already typed is not suggested.
 */
export function prefixSuggestions(data: RepoData, typed: string): string[] {
  const counts = new Map<string, number>();
  for (const b of data.localBranches) {
    const i = b.name.indexOf("/");
    if (i <= 0) continue;
    const prefix = b.name.slice(0, i + 1);
    if (prefix.startsWith(typed) && prefix !== typed) counts.set(prefix, (counts.get(prefix) ?? 0) + 1);
  }
  return [...counts.entries()]
    .sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
    .map(([p]) => p);
}
