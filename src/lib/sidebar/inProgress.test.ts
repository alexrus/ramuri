import { describe, expect, it } from "vitest";
import type { ChecksState } from "../generated/ChecksState";
import type { LocalBranch } from "../generated/LocalBranch";
import type { RepoData } from "../generated/RepoData";
import type { BranchGitHub } from "../stores/github.svelte";
import { allBranchesCount, inProgressRows } from "./inProgress";

let t = 0;
const br = (name: string, o: Partial<LocalBranch> = {}): LocalBranch => ({
  name,
  tipSha: "a".repeat(40),
  tipTime: new Date(2026, 0, 1, 0, 0, ++t).toISOString(),
  isHead: false,
  upstream: null,
  upstreamConfigured: false,
  mergedIntoBase: false,
  checkedOutIn: null,
  ...o,
});
const data = (locals: LocalBranch[], remotes: RepoData["remoteBranches"] = []): RepoData => ({
  head: { kind: "branch", name: "head" },
  operation: { kind: "none" },
  base: { name: "main", source: { kind: "auto" } },
  localBranches: locals,
  remoteBranches: remotes,
  worktree: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0, linesAdded: 0, linesRemoved: 0, changedPaths: 0 },
  stashCount: 0,
  linkedWorktrees: [],
  lastActivity: null,
});
const noGh = () => null;
const opts = (o: Partial<Parameters<typeof inProgressRows>[1]> = {}) => ({
  grouping: true,
  collapsedFolders: [],
  branch: noGh,
  expanded: false,
  ...o,
});
const names = (r: ReturnType<typeof inProgressRows>) =>
  r.rows.map((x) => (x.kind === "branch" ? x.branch.name : `${x.prefix}/`));

describe("inProgress", () => {
  it("in_progress_filters", () => {
    const d = data([
      br("main"),
      br("head", { isHead: true }),
      br("merged", { mergedIntoBase: true }),
      br("prmerged"),
      br("fresh", { mergedIntoBase: false }),
      br("older", { tipTime: "2020-01-01T00:00:00.000Z" }),
      br("newest", { tipTime: "2030-01-01T00:00:00.000Z" }),
    ]);
    const gh = (n: string): BranchGitHub | null =>
      n === "prmerged" ? { pr: null, checks: "none", merged: true } : null;
    const r = inProgressRows(d, opts({ branch: gh, grouping: false }));
    expect(names(r)).toEqual(["newest", "fresh", "older"]);
    expect(r.total).toBe(3);
  });

  it("first_slash_only", () => {
    const d = data([br("a/b/c")]);
    const r = inProgressRows(d, opts());
    expect(r.rows[0]).toMatchObject({ kind: "folder", prefix: "a", count: 1 });
    expect(r.rows[1]).toMatchObject({ kind: "branch", label: "b/c", indent: true });
    const off = inProgressRows(d, opts({ grouping: false }));
    expect(off.rows).toHaveLength(1);
    expect(off.rows[0]).toMatchObject({ kind: "branch", label: "a/b/c", indent: false });
  });

  it("cap_counts_folder_as_one", () => {
    const locals = [
      ...Array.from({ length: 3 }, (_, i) => br(`z${i}`, { tipTime: `2026-01-01T00:00:0${i}Z` })),
      ...Array.from({ length: 5 }, (_, i) => br(`f/m${i}`, { tipTime: `2026-02-01T00:00:0${i}Z` })),
      ...Array.from({ length: 7 }, (_, i) => br(`p${i}`, { tipTime: `2026-03-01T00:00:0${i}Z` })),
    ];
    const d = data(locals);
    const r = inProgressRows(d, opts());
    const top = r.rows.filter((x) => x.kind === "folder" || !x.indent);
    expect(top).toHaveLength(8);
    expect(r.rows.filter((x) => x.kind === "folder")).toHaveLength(1);
    expect(r.rows).toHaveLength(7 + 1 + 5);
    expect(r.hiddenCount).toBe(3);
    const all = inProgressRows(d, opts({ expanded: true }));
    expect(all.hiddenCount).toBe(0);
    expect(all.rows).toHaveLength(7 + 1 + 5 + 3);
  });

  const worst = (states: ChecksState[]) => {
    const d = data(states.map((_, i) => br(`f/${i}`)));
    const gh = (n: string): BranchGitHub => ({ pr: null, checks: states[Number(n.split("/")[1])], merged: false });
    const r = inProgressRows(d, opts({ branch: gh, collapsedFolders: ["f"] }));
    expect(r.rows).toHaveLength(1);
    return r.rows[0];
  };

  it("collapsed_folder_worst_state", () => {
    expect(worst(["passed", "running", "failed"])).toMatchObject({ collapsed: true, worst: "failed" });
    expect(worst(["passed", "running"])).toMatchObject({ worst: "running" });
    expect(worst(["none", "none"])).toMatchObject({ worst: null });
  });

  it("expanded_folder_has_no_worst", () => {
    const d = data([br("f/a")]);
    expect(inProgressRows(d, opts()).rows[0]).toMatchObject({ collapsed: false, worst: null });
  });

  it("all_branches_count", () => {
    const rb = (hasLocal: boolean) => ({ remote: "origin", name: "x", tipSha: "", tipTime: "", hasLocal });
    expect(allBranchesCount(data([br("a"), br("b"), br("c")], [rb(true), rb(false)]))).toBe(4);
  });
});

describe("inProgressRows worktrees", () => {
  it("in_progress_excludes_checked_out_in", () => {
    const d = data([br("a"), br("b", { checkedOutIn: "/w/b" }), br("c")]);
    expect(names(inProgressRows(d, opts()))).toEqual(["c", "a"]);
  });
});

describe("inProgressRows worst", () => {
  const ghOf = (m: Record<string, ChecksState>) => (n: string): BranchGitHub | null =>
    m[n] ? { pr: null, checks: m[n], merged: false } : null;

  it("covers branches past the cap", () => {
    const list = Array.from({ length: 9 }, (_, i) => br(`b${i}`));
    // b0 is the oldest, so it is the one hidden behind "Show more".
    const r = inProgressRows(data(list), opts({ branch: ghOf({ b0: "failed" }) }), 8);
    expect(r.hiddenCount).toBe(1);
    expect(r.worst).toBe("failed");
  });

  it("covers branches inside a collapsed folder", () => {
    const r = inProgressRows(
      data([br("feat/a"), br("solo")]),
      opts({ collapsedFolders: ["feat"], branch: ghOf({ "feat/a": "failed" }) }),
    );
    expect(r.worst).toBe("failed");
  });

  it("running beats passed, none when no checks", () => {
    expect(inProgressRows(data([br("a"), br("b")]), opts({ branch: ghOf({ a: "running", b: "passed" }) })).worst).toBe("running");
    expect(inProgressRows(data([br("a")]), opts()).worst).toBe("none");
  });
});
