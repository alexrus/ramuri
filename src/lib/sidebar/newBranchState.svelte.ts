import type { RepoId } from "../generated/RepoId";

let current = $state<{ repoId: RepoId; from: string | null } | null>(null);

/** Which card shows the inline new-branch field, and from which branch (`null` = the active one). */
export const newBranch = {
  get value() {
    return current;
  },
  open(repoId: RepoId, from: string | null) {
    current = { repoId, from };
  },
  close() {
    current = null;
  },
};
