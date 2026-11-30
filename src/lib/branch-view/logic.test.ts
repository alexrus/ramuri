import { describe, expect, it } from "vitest";
import { accept, defaultTab, emptyHistoryNote, headerTitle, historyKey, isCheckedOut } from "./logic";

const mk = (over: any = {}): any => ({
  head: { kind: "branch", name: "feat" },
  base: { name: "main", source: { kind: "auto" } },
  localBranches: [
    { name: "feat", tipSha: "f1", upstream: { refName: "refs/remotes/origin/feat", ahead: 0, behind: 0 } },
    { name: "main", tipSha: "m1", upstream: null },
    { name: "other", tipSha: "o1", upstream: null },
  ],
  remoteBranches: [
    { remote: "origin", name: "feat", tipSha: "rf1" },
    { remote: "origin", name: "main", tipSha: "rm1" },
  ],
  worktree: { changedPaths: 0 },
  ...over,
});

describe("branch view logic", () => {
  it("default_tab_changes_when_changed_paths", () => {
    const d = mk({ worktree: { changedPaths: 2 } });
    expect(defaultTab(d, "feat")).toBe("changes");
  });
  it("default_tab_history_when_clean", () => {
    expect(defaultTab(mk(), "feat")).toBe("history");
  });
  it("other_branch_history_only", () => {
    const d = mk({ worktree: { changedPaths: 2 } });
    expect(isCheckedOut(d, "other")).toBe(false);
    expect(defaultTab(d, "other")).toBe("history");
  });
  it("header_detached_shows_short_sha", () => {
    const d = mk({ head: { kind: "detached", sha: "abcdef0123456" } });
    expect(headerTitle("repo", d, "HEAD")).toBe("repo / abcdef0 (detached)");
    expect(isCheckedOut(d, "HEAD")).toBe(true);
  });
  it("stale_result_dropped", () => {
    expect(accept({ key: "a", version: 5 }, { key: "a", version: 4 })).toBe(false);
    expect(accept({ key: "a", version: 5 }, { key: "a", version: 5 })).toBe(true);
    expect(accept({ key: "a", version: 5 }, { key: "b", version: 1 })).toBe(true);
    expect(accept(null, { key: "a", version: 1 })).toBe(true);
  });
  it("history_key_ignores_unrelated_changes", () => {
    const a = historyKey(mk(), "feat");
    const d = mk();
    d.localBranches[2].tipSha = "o2";
    expect(historyKey(d, "feat")).toBe(a);
    d.localBranches[0].tipSha = "f2";
    expect(historyKey(d, "feat")).not.toBe(a);
  });
});

describe("emptyHistoryNote", () => {
  const empty: any = { groups: [], nextCursor: null };
  const some: any = {
    groups: [{ kind: "log", total: 1, commits: [{ sha: "x" }] }],
    nextCursor: null,
  };
  const sameTip = () => mk({ localBranches: [{ name: "feat", tipSha: "m1", upstream: null }, { name: "main", tipSha: "m1", upstream: null }] });

  it("same_commit_as_base", () => {
    expect(emptyHistoryNote(sameTip(), "feat", empty, false, null)).toEqual({ kind: "sameAsBase", base: "main" });
  });
  it("different_commit_means_already_in_base", () => {
    expect(emptyHistoryNote(mk(), "feat", empty, false, null)).toEqual({ kind: "inBase", base: "main" });
  });
  it("falls_back_to_origin_base_tip", () => {
    const d = mk({
      localBranches: [{ name: "feat", tipSha: "rm1", upstream: null }],
    });
    expect(emptyHistoryNote(d, "feat", empty, false, null)).toEqual({ kind: "sameAsBase", base: "main" });
  });
  it("unknown_base_tip_uses_in_base", () => {
    const d = mk({ localBranches: [{ name: "feat", tipSha: "f1", upstream: null }], remoteBranches: [] });
    expect(emptyHistoryNote(d, "feat", empty, false, null)).toEqual({ kind: "inBase", base: "main" });
  });
  it("none_for_base_branch", () => {
    expect(emptyHistoryNote(sameTip(), "main", empty, false, null)).toBeNull();
  });
  it("none_for_detached", () => {
    const d = mk({ head: { kind: "detached", sha: "abc" } });
    expect(emptyHistoryNote(d, "HEAD", empty, false, null)).toBeNull();
  });
  it("none_for_unborn", () => {
    const d = mk({ head: { kind: "unborn", name: "new" } });
    expect(emptyHistoryNote(d, "new", empty, false, null)).toBeNull();
  });
  it("none_when_history_has_commits", () => {
    expect(emptyHistoryNote(sameTip(), "feat", some, false, null)).toBeNull();
  });
  it("none_without_base", () => {
    expect(emptyHistoryNote(mk({ base: null }), "feat", empty, false, null)).toBeNull();
  });
  it("none_while_loading_error_or_no_data", () => {
    expect(emptyHistoryNote(sameTip(), "feat", empty, true, null)).toBeNull();
    expect(emptyHistoryNote(sameTip(), "feat", empty, false, "boom")).toBeNull();
    expect(emptyHistoryNote(sameTip(), "feat", null, false, null)).toBeNull();
    expect(emptyHistoryNote(null, "feat", empty, false, null)).toBeNull();
  });
});

describe("defaultTab", () => {
  it("never returns tree", () => {
    const base: any = { head: { kind: "branch", name: "m" }, worktree: { changedPaths: 2 } };
    for (const name of ["m", "x"]) expect(defaultTab(base, name)).not.toBe("tree");
    expect(defaultTab({ ...base, head: { kind: "detached", sha: "a" } }, "HEAD")).not.toBe("tree");
  });
});
