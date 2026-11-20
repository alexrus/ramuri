import type { RepoId } from "../generated/RepoId";
import type { RepoSnapshot } from "../generated/RepoSnapshot";

/** Keeps the newest snapshot per repo. Returns false when `s` was dropped. */
export function applySnapshot(map: Map<RepoId, RepoSnapshot>, s: RepoSnapshot): boolean {
  const held = map.get(s.repoId);
  if (held && s.version <= held.version) return false;
  map.set(s.repoId, s);
  return true;
}
