import { describe, expect, it } from "vitest";
import type { LocalBranch } from "../generated/LocalBranch";
import type { RepoData } from "../generated/RepoData";
import { cardRows } from "./cardRows";

const lb = (name: string, ahead = 0, behind = 0): LocalBranch => ({
  name,
  tipSha: "b".repeat(40),
  tipTime: "2026-01-01T00:00:00Z",
  isHead: false,
  upstream: { refName: `refs/remotes/origin/${name}`, ahead, behind },
  upstreamConfigured: true,
  mergedIntoBase: false,
  checkedOutIn: null,
});
const data = (o: Partial<RepoData> = {}): RepoData => ({
  head: { kind: "branch", name: "feat" },
  operation: { kind: "none" },
  base: { name: "main", source: { kind: "auto" } },
  localBranches: [lb("main", 0, 2), lb("feat", 3, 1)],
  remoteBranches: [],
  worktree: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0, linesAdded: 5, linesRemoved: 2, changedPaths: 1 },
  stashCount: 0,
  linkedWorktrees: [],
  lastActivity: null,
  ...o,
});

describe("cardRows", () => {
  it("rows_base_and_active", () => {
    const r = cardRows(data());
    expect(r.base).toEqual({ name: "main", ahead: 0, behind: 2 });
    expect(r.active).toEqual({
      label: "feat",
      title: "feat",
      badges: [],
      isBase: false,
      added: 5,
      removed: 2,
      ahead: 3,
      behind: 1,
      canNewBranch: true,
      selectName: "feat",
    });
  });

  it("rows_base_equals_active_merged", () => {
    const r = cardRows(data({ head: { kind: "branch", name: "main" } }));
    expect(r.base).toBeNull();
    expect(r.active.badges).toEqual([]);
    expect(r.active.isBase).toBe(true);
    expect(r.active.behind).toBe(2);
  });

  it("rows_no_base_when_unknown", () => {
    expect(cardRows(data({ base: null })).base).toBeNull();
    expect(cardRows(data({ base: { name: "gone", source: { kind: "auto" } } })).base).toBeNull();
  });

  it("rows_detached_and_unborn", () => {
    const sha = "1234567890abcdef";
    const d = cardRows(data({ head: { kind: "detached", sha } })).active;
    expect(d).toMatchObject({ label: "1234567", title: sha, badges: ["detached"], isBase: false, canNewBranch: false, selectName: "HEAD", ahead: 0, behind: 0 });
    const u = cardRows(data({ head: { kind: "unborn", name: "main" }, localBranches: [] })).active;
    expect(u).toMatchObject({ label: "main", ahead: 0, behind: 0, added: 0, removed: 0, selectName: "main", canNewBranch: false, isBase: false });
  });

  it("merging_badge", () => {
    const r = cardRows(data({ operation: { kind: "merge" } })).active;
    expect(r.badges).toEqual(["merging"]);
  });

  it("base_active_while_merging", () => {
    const r = cardRows(data({ head: { kind: "branch", name: "main" }, operation: { kind: "merge" } })).active;
    expect(r.badges).toEqual(["merging"]);
    expect(r.isBase).toBe(true);
  });

  it("unborn_not_base", () => {
    const u = cardRows(data({ head: { kind: "unborn", name: "main" }, localBranches: [] })).active;
    expect(u.isBase).toBe(false);
    expect(u.badges).toEqual([]);
  });
});
