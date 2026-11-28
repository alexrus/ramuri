import { describe, expect, it } from "vitest";
import type { Head } from "../generated/Head";
import type { RepoData } from "../generated/RepoData";
import type { RepoInfo } from "../generated/RepoInfo";
import { worktreeRows } from "./worktreeRows";

const data = (o: Partial<RepoData> = {}): RepoData => ({
  head: { kind: "branch", name: "main" },
  operation: { kind: "none" },
  base: { name: "main", source: { kind: "auto" } },
  localBranches: [],
  remoteBranches: [],
  worktree: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0, linesAdded: 0, linesRemoved: 0, changedPaths: 0 },
  stashCount: 0,
  linkedWorktrees: [],
  lastActivity: null,
  ...o,
});
const wt = (root: string, head: Head, prunable = false) => ({ root, head, prunable, locked: false });
const child = (id: number, root: string): RepoInfo => ({ id, root, name: root, identity: null, parent: 1 });
const none = () => null;

describe("worktreeRows", () => {
  it("rows_sorted_by_folder", () => {
    const parent = data({
      linkedWorktrees: [
        wt("/w/zeta", { kind: "branch", name: "z" }),
        wt("/w/Beta", { kind: "branch", name: "b" }),
        wt("/w/alpha", { kind: "branch", name: "a" }),
      ],
    });
    const rows = worktreeRows(parent, [], none, () => "none");
    expect(rows.map((r) => r.folder)).toEqual(["Beta", "alpha", "zeta"]);
    expect(rows[0].repoId).toBeNull();
  });

  it("detached_label", () => {
    const parent = data({ linkedWorktrees: [wt("/w/d", { kind: "detached", sha: "abcdef0123456789" })] });
    expect(worktreeRows(parent, [], none, () => "none")[0].label).toBe("detached @ abcdef0");
  });

  it("select_name_is_head_for_detached", () => {
    const parent = data({
      linkedWorktrees: [wt("/w/d", { kind: "detached", sha: "abcdef0123456789" }), wt("/w/b", { kind: "branch", name: "feat/x" })],
    });
    const rows = worktreeRows(parent, [], none, () => "none");
    expect(rows.map((r) => r.selectName)).toEqual(["feat/x", "HEAD"]);
  });

  it("missing_row_for_prunable", () => {
    const parent = data({ linkedWorktrees: [wt("/w/gone", { kind: "branch", name: "g" }, true)] });
    const rows = worktreeRows(parent, [], none, () => "none");
    expect(rows[0].missing).toBe(true);
    expect(rows[0].repoId).toBeNull();
  });

  it("row_counts_from_child_snapshot", () => {
    const parent = data({ linkedWorktrees: [wt("/w/a", { kind: "branch", name: "feat" })] });
    const childData = data({
      head: { kind: "branch", name: "feat" },
      worktree: { staged: 0, unstaged: 1, untracked: 0, conflicted: 0, linesAdded: 5, linesRemoved: 2, changedPaths: 1 },
      localBranches: [
        {
          name: "feat",
          tipSha: "a".repeat(40),
          tipTime: new Date().toISOString(),
          isHead: true,
          upstream: { refName: "refs/remotes/origin/feat", ahead: 3, behind: 1 },
          upstreamConfigured: true,
          mergedIntoBase: false,
          checkedOutIn: null,
        },
      ],
    });
    const rows = worktreeRows(parent, [child(7, "/w/a")], (id) => (id === 7 ? childData : null), (b) =>
      b === "feat" ? "failed" : "none",
    );
    expect(rows[0]).toMatchObject({ repoId: 7, added: 5, removed: 2, ahead: 3, behind: 1, checks: "failed" });
  });
});
