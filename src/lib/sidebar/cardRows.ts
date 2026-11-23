import type { RepoData } from "../generated/RepoData";

export interface BaseRow {
  name: string;
  ahead: number;
  behind: number;
}

export interface ActiveRow {
  label: string;
  title: string;
  badges: ("merging" | "detached")[];
  /** The checked-out branch is the repo's base branch. */
  isBase: boolean;
  added: number;
  removed: number;
  ahead: number;
  behind: number;
  canNewBranch: boolean;
  selectName: string;
}

export function cardRows(data: RepoData): { base: BaseRow | null; active: ActiveRow } {
  const counts = (name: string) => {
    const u = data.localBranches.find((b) => b.name === name)?.upstream;
    return { ahead: u?.ahead ?? 0, behind: u?.behind ?? 0 };
  };
  const merging = data.operation.kind !== "none";
  const { head, worktree } = data;
  const lines = { added: worktree.linesAdded, removed: worktree.linesRemoved };

  let active: ActiveRow;
  if (head.kind === "detached") {
    active = {
      label: head.sha.slice(0, 7),
      title: head.sha,
      badges: merging ? ["merging", "detached"] : ["detached"],
      isBase: false,
      ...lines,
      ahead: 0,
      behind: 0,
      canNewBranch: false,
      selectName: "HEAD",
    };
  } else if (head.kind === "unborn") {
    active = {
      label: head.name,
      title: head.name,
      badges: merging ? ["merging"] : [],
      isBase: false,
      added: 0,
      removed: 0,
      ahead: 0,
      behind: 0,
      canNewBranch: false,
      selectName: head.name,
    };
  } else {
    const isBase = data.base?.name === head.name;
    active = {
      label: head.name,
      title: head.name,
      badges: merging ? ["merging"] : [],
      isBase,
      ...lines,
      ...counts(head.name),
      canNewBranch: true,
      selectName: head.name,
    };
  }

  const baseName = data.base?.name;
  const baseIsLocal = baseName !== undefined && data.localBranches.some((b) => b.name === baseName);
  const baseIsActive = head.kind === "branch" && head.name === baseName;
  const base = baseName !== undefined && baseIsLocal && !baseIsActive ? { name: baseName, ...counts(baseName) } : null;
  return { base, active };
}
