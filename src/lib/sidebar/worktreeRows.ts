import type { ChecksState } from "../generated/ChecksState";
import type { RepoData } from "../generated/RepoData";
import type { RepoId } from "../generated/RepoId";
import type { RepoInfo } from "../generated/RepoInfo";
import { cardRows } from "./cardRows";

export interface WorktreeRow {
  /** null while the child entry is not created yet. */
  repoId: RepoId | null;
  /** Last path component of root. */
  folder: string;
  root: string;
  /** Branch name, or "detached @ <7 chars>". */
  label: string;
  /** Branch name the child's branch selection uses ("HEAD" when detached). */
  selectName: string;
  added: number;
  removed: number;
  ahead: number;
  behind: number;
  /** LinkedWorktree.prunable: the folder is gone. */
  missing: boolean;
  checks: ChecksState;
}

const folderOf = (root: string) => root.replace(/\/+$/, "").split("/").pop() ?? root;

export function worktreeRows(
  parent: RepoData,
  children: RepoInfo[],
  dataOf: (id: RepoId) => RepoData | null,
  checksOf: (branch: string) => ChecksState,
): WorktreeRow[] {
  const rows = parent.linkedWorktrees.map((w): WorktreeRow => {
    const child = children.find((c) => c.root === w.root) ?? null;
    const childData = child ? dataOf(child.id) : null;
    const counts = childData ? cardRows(childData).active : { added: 0, removed: 0, ahead: 0, behind: 0 };
    const label = w.head.kind === "detached" ? `detached @ ${w.head.sha.slice(0, 7)}` : w.head.name;
    return {
      repoId: child?.id ?? null,
      folder: folderOf(w.root),
      root: w.root,
      label,
      selectName: w.head.kind === "detached" ? "HEAD" : label,
      added: counts.added,
      removed: counts.removed,
      ahead: counts.ahead,
      behind: counts.behind,
      missing: w.prunable,
      checks: w.head.kind === "branch" ? checksOf(label) : "none",
    };
  });
  return rows.sort((a, b) => (a.folder < b.folder ? -1 : a.folder > b.folder ? 1 : 0));
}
