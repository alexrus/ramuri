import type { RepoId } from "../generated/RepoId";

let current = $state<RepoId | null>(null);

/** The worktree whose removal the user asked for; the confirm dialog reads it. */
export const removeWorktreeRequest = {
  get value() {
    return current;
  },
  set value(id: RepoId | null) {
    current = id;
  },
};

export function requestRemoveWorktree(repoId: RepoId): void {
  current = repoId;
}
