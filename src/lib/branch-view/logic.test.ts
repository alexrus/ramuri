import { describe, expect, it } from "vitest";
import { accept, defaultTab, headerTitle, historyKey, isCheckedOut } from "./logic";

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
