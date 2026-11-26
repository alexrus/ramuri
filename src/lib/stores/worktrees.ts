import type { RepoId } from "../generated/RepoId";
import type { RepoInfo } from "../generated/RepoInfo";

export function parentOf(repos: RepoInfo[], id: RepoId): RepoId | null {
  return repos.find((r) => r.id === id)?.parent ?? null;
}

export function childrenOf(repos: RepoInfo[], parent: RepoId): RepoInfo[] {
  return repos.filter((r) => r.parent === parent);
}

export function childByRoot(repos: RepoInfo[], parent: RepoId, root: string): RepoInfo | null {
  return childrenOf(repos, parent).find((r) => r.root === root) ?? null;
}

/** Id under which GitHub data lives: a child's parent, else the repo itself. */
export function ghRepoId(repos: RepoInfo[], id: RepoId): RepoId {
  return parentOf(repos, id) ?? id;
}
