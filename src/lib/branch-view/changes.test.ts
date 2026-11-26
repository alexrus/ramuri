import { describe, expect, it } from "vitest";
import type { WorktreeFile } from "../generated/WorktreeFile";
import {
  amendPushed,
  commitState,
  genErrorText,
  groupFiles,
  groupStagePaths,
  clampMenu,
  displayLists,
  nextSelected,
  rowLetter,
  splitLists,
  stagePaths,
} from "./changes";

const f = (path: string, over: Partial<WorktreeFile> = {}): WorktreeFile => ({
  path,
  origPath: null,
  status: "modified",
  indexStatus: ".",
  worktreeStatus: "M",
  conflicted: false,
  stagedLines: { added: 0, removed: 0 },
  unstagedLines: { added: 1, removed: 0 },
  binary: false,
  group: 0,
  ...over,
});

const base = {
  stagedCount: 1,
  message: "msg",
  amend: false,
  unborn: false,
  pushed: false,
  operation: { kind: "none" } as const,
  generator: "claude" as const,
  generatorFound: true,
  generating: false,
};

describe("changes logic", () => {
  it("partially_staged_in_both_lists", () => {
    const partial = f("p.txt", { indexStatus: "M", worktreeStatus: "M" });
    const onlyStaged = f("s.txt", { indexStatus: "A", worktreeStatus: "." });
    const untracked = f("u.txt", { indexStatus: "?", worktreeStatus: "?", status: "untracked" });
    const conflicted = f("c.txt", { indexStatus: "U", worktreeStatus: "U", conflicted: true });
    const { changes, staged } = splitLists([partial, onlyStaged, untracked, conflicted]);
    expect(changes.map((x) => x.path)).toEqual(["p.txt", "u.txt", "c.txt"]);
    expect(staged.map((x) => x.path)).toEqual(["p.txt", "s.txt"]);
  });

  it("row_letter", () => {
    expect(rowLetter(f("u", { indexStatus: "?", worktreeStatus: "?" }), "changes")).toBe("A");
    expect(rowLetter(f("c", { conflicted: true, worktreeStatus: "U" }), "changes")).toBe("C");
    const partial = f("p", { indexStatus: "A", worktreeStatus: "M" });
    expect(rowLetter(partial, "staged")).toBe("A");
    expect(rowLetter(partial, "changes")).toBe("M");
  });

  it("stage_paths_include_rename_origin", () => {
    // stage: the old path of a rename is in neither index nor work tree
    expect(stagePaths(f("new", { origPath: "old" }), "changes")).toEqual(["new"]);
    expect(stagePaths(f("new", { origPath: "old" }), "staged")).toEqual(["new", "old"]);
    expect(stagePaths(f("x"), "changes")).toEqual(["x"]);
    expect(stagePaths(f("x"), "staged")).toEqual(["x"]);
  });

  it("group_stage_paths_skip_conflicts_keep_renames", () => {
    const files = [f("a"), f("new", { origPath: "old" }), f("c", { conflicted: true })];
    expect(groupStagePaths(files, "changes")).toEqual(["a", "new"]);
    expect(groupStagePaths(files, "staged")).toEqual(["a", "new", "old"]);
    expect(groupStagePaths([f("c", { conflicted: true })], "changes")).toEqual([]);
  });

  it("groups_collapse_over_threshold_keep_toggle", () => {
    const many = Array.from({ length: 11 }, (_, i) => f(`t${i}_test.rs`, { group: 0 }));
    const files = [...many, f("a.rs", { group: 2 })];
    const names = ["Unit tests", "Docs", "Source"];
    const g = groupFiles(files, names, 10, new Map(), "changes");
    expect(g.map((x) => [x.name, x.key, x.files.length, x.collapsed])).toEqual([
      ["Unit tests", "changes:Unit tests", 11, true],
      ["Source", "changes:Source", 1, false],
    ]);
    const toggled = new Map([["changes:Unit tests", false]]);
    expect(groupFiles(files, names, 10, toggled, "changes")[0].collapsed).toBe(false);
    // Same key on the other side is independent.
    expect(groupFiles(files, names, 10, toggled, "staged")[0].collapsed).toBe(true);
  });

  it("groups_commit_files_with_commit_prefix", () => {
    const cf = (path: string, group: number) => ({ path, group, origPath: null, status: "M", added: 1, removed: 0, binary: false });
    const g = groupFiles([cf("a.rs", 2), cf("x.test.ts", 0)], ["Unit tests", "Docs", "Source"], 10, new Map(), "commit");
    expect(g.map((x) => [x.key, x.files.map((f) => f.path)])).toEqual([
      ["commit:Unit tests", ["x.test.ts"]],
      ["commit:Source", ["a.rs"]],
    ]);
  });

  it("groups_without_settings_one_source_group", () => {
    const g = groupFiles([f("a", { group: 0 }), f("b", { group: 3 })], [], 10, new Map(), "staged");
    expect(g).toHaveLength(1);
    expect(g[0].name).toBe("Source");
    expect(g[0].files).toHaveLength(2);
  });

  it("selection_follows_staged_file", () => {
    const a = f("a.txt");
    const b = f("b.txt");
    const bStaged = f("b.txt", { indexStatus: "M", worktreeStatus: "." });
    const before = [
      { side: "changes" as const, files: [a, b] },
      { side: "staged" as const, files: [] },
    ];
    expect(nextSelected(null, before)).toEqual({ path: "a.txt", side: "changes" });
    const after = [
      { side: "changes" as const, files: [a] },
      { side: "staged" as const, files: [bStaged] },
    ];
    expect(nextSelected({ path: "b.txt", side: "changes" }, after)).toEqual({ path: "b.txt", side: "staged" });
    expect(nextSelected({ path: "a.txt", side: "changes" }, after)).toEqual({ path: "a.txt", side: "changes" });
    expect(nextSelected({ path: "gone", side: "changes" }, after)).toEqual({ path: "a.txt", side: "changes" });
    expect(nextSelected({ path: "gone", side: "changes" }, [{ side: "changes", files: [] }])).toBeNull();
    // First visible list = first non-empty one in display order.
    const stagedFirst = [
      { side: "staged" as const, files: [] },
      { side: "changes" as const, files: [a] },
    ];
    expect(nextSelected(null, stagedFirst)).toEqual({ path: "a.txt", side: "changes" });
  });

  it("commit_disabled_nothing_staged_unless_amend", () => {
    const s = commitState({ ...base, stagedCount: 0 });
    expect(s.commitDisabled).toBe(true);
    expect(s.commitLabel).toBe("Nothing staged");
    expect(s.generateDisabled).toBe(true);
    const a = commitState({ ...base, stagedCount: 0, amend: true });
    expect(a.commitDisabled).toBe(false);
    expect(a.generateDisabled).toBe(false);
    expect(commitState({ ...base, stagedCount: 2 }).commitLabel).toBe("Commit 2 files");
    expect(commitState({ ...base, stagedCount: 1 }).commitLabel).toBe("Commit 1 file");
  });

  it("commit_label_amend_without_staged_files", () => {
    const a = commitState({ ...base, stagedCount: 0, amend: true });
    expect(a.commitLabel).toBe("Amend last commit");
    expect(commitState({ ...base, stagedCount: 2, amend: true }).commitLabel).toBe("Commit 2 files");
  });

  it("default_selection_skips_collapsed_groups", () => {
    const names = ["Tests", "Source"];
    const files = [
      ...Array.from({ length: 3 }, (_, i) => f(`t${i}.test.ts`, { group: 0 })),
      f("main.rs", { group: 1 }),
    ];
    // threshold 2: Tests (3 files) is collapsed, Source (1) is expanded
    const lists = displayLists(files, "below", names, 2, new Map());
    expect(nextSelected(null, lists)).toEqual({ path: "main.rs", side: "changes" });
    // hand-expanded group counts as expanded
    const open = displayLists(files, "below", names, 2, new Map([["changes:Tests", false]]));
    expect(nextSelected(null, open)).toEqual({ path: "t0.test.ts", side: "changes" });
    // everything collapsed: fall back to the first file
    const all = displayLists(files.slice(0, 3), "below", names, 2, new Map());
    expect(nextSelected(null, all)).toEqual({ path: "t0.test.ts", side: "changes" });
  });

  it("clamp_menu_keeps_inside_viewport", () => {
    expect(clampMenu(10, 20, 200, 100, 800, 600)).toEqual({ x: 10, y: 20 });
    expect(clampMenu(790, 20, 200, 100, 800, 600)).toEqual({ x: 592, y: 20 });
    expect(clampMenu(10, 590, 200, 100, 800, 600)).toEqual({ x: 10, y: 492 });
    expect(clampMenu(5, 5, 900, 700, 800, 600)).toEqual({ x: 8, y: 8 });
  });

  it("commit_disabled_empty_message", () => {
    expect(commitState({ ...base, message: "  \n " }).commitDisabled).toBe(true);
    expect(commitState({ ...base }).commitDisabled).toBe(false);
    expect(commitState({ ...base, generating: true }).commitDisabled).toBe(true);
  });

  it("amend_disabled_when_head_pushed", () => {
    const data = (upstream: any): any => ({
      head: { kind: "branch", name: "feat" },
      localBranches: [{ name: "feat", upstream }],
    });
    expect(amendPushed(data({ refName: "refs/remotes/origin/feat", ahead: 0, behind: 2 }))).toBe(true);
    expect(amendPushed(data({ refName: "refs/remotes/origin/feat", ahead: 1, behind: 0 }))).toBe(false);
    expect(amendPushed(data(null))).toBe(false);
    expect(amendPushed({ head: { kind: "detached", sha: "x" }, localBranches: [] } as any)).toBe(false);
    const s = commitState({ ...base, pushed: true });
    expect(s.amendDisabled).toBe(true);
    expect(s.amendTooltip).toBe("Last commit is pushed");
    expect(commitState(base).amendTooltip).toBeNull();
  });

  it("amend_disabled_while_generating", () => {
    expect(commitState({ ...base, generating: true }).amendDisabled).toBe(true);
  });

  it("amend_disabled_on_unborn", () => {
    expect(commitState({ ...base, unborn: true }).amendDisabled).toBe(true);
    expect(commitState(base).amendDisabled).toBe(false);
  });

  it("merge_guard_disables_commit_amend_generate", () => {
    const s = commitState({ ...base, operation: { kind: "merge" } });
    expect(s.commitDisabled).toBe(true);
    expect(s.amendDisabled).toBe(true);
    expect(s.generateDisabled).toBe(true);
    expect(s.guard).toBe("Merge in progress: finish or abort it in a terminal");
    expect(commitState(base).guard).toBeNull();
  });

  it("generate_hidden_when_none_or_missing", () => {
    expect(commitState({ ...base, generator: "none" }).generateVisible).toBe(false);
    expect(commitState({ ...base, generatorFound: false }).generateVisible).toBe(false);
    expect(commitState(base).generateVisible).toBe(true);
  });

  it("gen_error_text", () => {
    expect(genErrorText("exit", "claude")).toBe("Run `claude` once in a terminal to log in");
    expect(genErrorText("notFound", "codex")).toBe("`codex` was not found on your PATH");
    expect(genErrorText("timeout", "claude")).toBe("The generator took longer than 60 s");
    expect(genErrorText("empty", "claude")).toBe("The generator returned an empty message");
    expect(genErrorText("cancelled", "claude")).toBeNull();
  });
});
