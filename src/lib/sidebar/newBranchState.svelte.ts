import type { RepoId } from "../generated/RepoId";

/** `switch`: a new branch in the checkout (under the active row); `worktree`: a new branch in a new worktree. */
export type NewBranchMode = "switch" | "worktree";

let current = $state<{ repoId: RepoId; from: string | null; mode: NewBranchMode } | null>(null);

/** Which card shows the inline new-branch field, from which branch (`null` = the active one), and for what. */
export const newBranch = {
  get value() {
    return current;
  },
  open(repoId: RepoId, from: string | null, mode: NewBranchMode = "switch") {
    current = { repoId, from, mode };
  },
  close() {
    current = null;
  },
};
