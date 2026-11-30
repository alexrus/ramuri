// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({ gh: {} as Record<string, any>, ghState: "ok", ghRepo: null as any }));
const ipc = vi.hoisted(() => ({ createPrUrl: vi.fn(), openGithubUrl: vi.fn(async () => {}) }));
const remote = vi.hoisted(() => ({ merge: vi.fn(), push: vi.fn(), pull: vi.fn() }));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/github.svelte", () => ({
  branchGitHub: (_id: number, name: string) => h.gh[name] ?? null,
  repoGitHubState: () => h.ghState,
  githubRepo: () => h.ghRepo,
}));
vi.mock("../remote/remoteOps.svelte", () => ({ remoteOps: remote }));
const sel = vi.hoisted(() => ({ value: { kind: "none" } as any, repos: [] as any[], select: vi.fn(async (_s: unknown) => {}) }));
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get value() {
      return sel.value;
    },
    get repos() {
      return sel.repos;
    },
  },
  select: (s: unknown) => sel.select(s),
}));
const wait = vi.hoisted(() => ({ release: () => {}, waitForBranch: vi.fn() }));
vi.mock("../all-branches/afterSwitch", () => ({ waitForBranch: (...a: unknown[]) => wait.waitForBranch(...a) }));

import { branchMenuItems, followRename, menuCtxFor, renameInfo, runMenuItem } from "./branchMenuActions";

const lb = (name: string, isHead = false, upstream: any = null, upstreamConfigured = upstream != null) => ({
  name,
  tipSha: "b".repeat(40),
  tipTime: "2026-01-01T00:00:00Z",
  isHead,
  upstream,
  upstreamConfigured,
  mergedIntoBase: false,
  checkedOutIn: null,
});
const data: any = {
  head: { kind: "branch", name: "feat" },
  operation: { kind: "none" },
  base: { name: "main", source: { kind: "auto" } },
  localBranches: [
    lb("main"),
    lb("feat", true),
    lb("topic", false, { refName: "refs/remotes/origin/topic", ahead: 2, behind: 0 }),
  ],
  remoteBranches: [],
  worktree: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0, linesAdded: 0, linesRemoved: 0, changedPaths: 0 },
  stashCount: 0,
  linkedWorktrees: [],
};

beforeEach(() => {
  vi.clearAllMocks();
  h.gh = { topic: { pr: { number: 12, url: "https://gh/12", state: { kind: "open" } }, checks: "none", merged: false } };
  h.ghState = "ok";
  h.ghRepo = { owner: "o", name: "r", parent: null };
});

describe("branchMenuActions", () => {
  it("menu_ctx_matches_card", () => {
    expect(menuCtxFor(7, "topic", data)).toEqual({
      name: "topic",
      isActive: false,
      isBase: false,
      ahead: 2,
      behind: 0,
      operationBusy: false,
      pr: h.gh.topic,
      github: "ok",
      hasOriginUpstream: true,
      hasUpstream: true,
      canCreatePr: true,
      activeName: "feat",
      isMainCheckout: true,
    });
    expect(menuCtxFor(7, "feat", data)).toMatchObject({ hasUpstream: false, hasOriginUpstream: false });
    const other = { ...data, localBranches: [lb("topic", false, { refName: "refs/remotes/upstream/topic", ahead: 0, behind: 0 })] };
    expect(menuCtxFor(7, "topic", other)).toMatchObject({ hasUpstream: true, hasOriginUpstream: false });
    const gone = { ...data, localBranches: [lb("topic", false, null, true)] };
    expect(menuCtxFor(7, "topic", gone)).toMatchObject({ hasUpstream: true, hasOriginUpstream: false });
    expect(branchMenuItems(menuCtxFor(7, "topic", gone)).map((i) => i.id)).not.toContain("publish");
    expect(branchMenuItems(menuCtxFor(7, "topic", data)).map((i) => i.id)).toEqual([
      "switch",
      "newBranch",
      "checkoutWorktree",
      "newBranchWorktree",
      "merge",
      "openPr",
      "push",
      "copyName",
      "rename",
      "delete",
    ]);
    const base = menuCtxFor(7, "main", data);
    expect(base.isBase).toBe(true);
    expect(branchMenuItems(base).map((i) => i.id)).not.toContain("delete");
    expect(menuCtxFor(7, "feat", { ...data, operation: { kind: "merge" } })).toMatchObject({
      isActive: true,
      operationBusy: true,
    });
  });

  it("run_menu_item_dispatches", () => {
    const hooks = {
      switchTo: vi.fn(),
      remove: vi.fn(),
      rename: vi.fn(),
      newBranch: vi.fn(),
      checkoutWorktree: vi.fn(),
      newBranchWorktree: vi.fn(),
      scope: "card:7" as const,
    };
    runMenuItem(7, "topic", "switch", hooks);
    runMenuItem(7, "topic", "delete", hooks);
    runMenuItem(7, "topic", "rename", hooks);
    runMenuItem(7, "topic", "newBranch", hooks);
    runMenuItem(7, "topic", "push", hooks);
    runMenuItem(7, "topic", "publish", hooks);
    runMenuItem(7, "topic", "merge", hooks);
    runMenuItem(7, "topic", "pull", hooks);
    runMenuItem(7, "topic", "openPr", hooks);
    runMenuItem(7, "topic", "checkoutWorktree", hooks);
    runMenuItem(7, "topic", "newBranchWorktree", hooks);
    expect(hooks.switchTo).toHaveBeenCalledWith("topic");
    expect(hooks.remove).toHaveBeenCalledWith("topic");
    expect(hooks.rename).toHaveBeenCalledWith("topic");
    expect(hooks.newBranch).toHaveBeenCalledWith("topic");
    expect(hooks.checkoutWorktree).toHaveBeenCalledWith("topic");
    expect(hooks.newBranchWorktree).toHaveBeenCalledWith("topic");
    expect(remote.push).toHaveBeenCalledTimes(2);
    expect(remote.push).toHaveBeenNthCalledWith(2, 7, "topic", "card:7");
    expect(remote.merge).toHaveBeenCalledWith(7, "topic", "card:7");
    expect(remote.pull).toHaveBeenCalledWith(7, "topic", "card:7");
    expect(ipc.openGithubUrl).toHaveBeenCalledWith("https://gh/12");
  });
});

describe("worktree guard", () => {
  it("menu_blocks_switch_and_delete_for_worktree_branch", () => {
    const d = { ...data, localBranches: [...data.localBranches.slice(0, 2), { ...lb("topic"), checkedOutIn: "/w/x/topic-tree" }] };
    const items = branchMenuItems(menuCtxFor(7, "topic", d));
    const tip = "Checked out in worktree topic-tree";
    for (const id of ["switch", "delete"]) {
      expect(items.find((i) => i.id === id)).toMatchObject({ disabled: true, tooltip: tip });
    }
    expect(items.find((i) => i.id === "newBranch")?.disabled).toBeUndefined();
  });

  it("menu_ctx_is_not_main_checkout_for_a_child", () => {
    sel.repos = [{ id: 7, parent: 3 }];
    try {
      expect(menuCtxFor(7, "topic", data).isMainCheckout).toBe(false);
    } finally {
      sel.repos = [];
    }
  });
});

describe("menuCtxFor isBase", () => {
  const gh = { remote: true, github: true };
  const up = { refName: "refs/remotes/origin/main", ahead: 0, behind: 0 };

  it("create_pr_hidden_when_base_is_active", () => {
    const d = { ...data, head: { kind: "branch", name: "main" }, localBranches: [lb("main", true, up), lb("feat")] };
    const c = menuCtxFor(1 as any, "main", d);
    expect(c.isBase).toBe(true);
    expect(branchMenuItems(c, gh).map((i) => i.id)).not.toContain("createPr");
  });

  it("is_base_when_base_is_not_local", () => {
    const d = { ...data, localBranches: [lb("feat", true)] };
    expect(menuCtxFor(1 as any, "main", d).isBase).toBe(true);
  });

  it("rename_info", () => {
    const up = { refName: "refs/remotes/origin/topic", ahead: 0, behind: 0 };
    const pr = (kind: string) => ({ pr: { number: 9, state: { kind } } });
    h.gh = { topic: pr("open") };
    expect(renameInfo(7, "topic", { ...data, localBranches: [lb("topic", false, up)] })).toEqual({ upstream: "origin/topic", prNumber: 9 });
    h.gh = { topic: pr("merged") };
    // Upstream configured but its tracking ref pruned: nothing on the remote to warn about.
    expect(renameInfo(7, "topic", { ...data, localBranches: [lb("topic", false, null, true)] })).toEqual({ upstream: null, prNumber: null });
    h.gh = {};
  });

  it("follow_rename_waits_for_snapshot", async () => {
    wait.waitForBranch.mockReturnValue(new Promise<void>((r) => (wait.release = r)));
    sel.value = { kind: "branch", repoId: 7, name: "x" };
    sel.select.mockClear();
    const p = followRename(7, "x", "y");
    await Promise.resolve();
    expect(wait.waitForBranch).toHaveBeenCalledWith(7, "y");
    expect(sel.select).not.toHaveBeenCalled();
    wait.release();
    await p;
    expect(sel.select).toHaveBeenCalledWith({ kind: "branch", repoId: 7, name: "y" });
  });

  it("follow_rename_after_repo_fallback", async () => {
    // The selection store re-resolves first on the new snapshot: the old name is gone, so it falls back to the repo.
    wait.waitForBranch.mockReturnValue(new Promise<void>((r) => (wait.release = r)));
    sel.value = { kind: "branch", repoId: 7, name: "x" };
    sel.select.mockClear();
    const p = followRename(7, "x", "y");
    sel.value = { kind: "repo", repoId: 7 };
    wait.release();
    await p;
    expect(sel.select).toHaveBeenCalledWith({ kind: "branch", repoId: 7, name: "y" });
  });

  it("follow_rename_skips_changed_selection", async () => {
    wait.waitForBranch.mockReturnValue(new Promise<void>((r) => (wait.release = r)));
    sel.value = { kind: "branch", repoId: 7, name: "x" };
    sel.select.mockClear();
    const p = followRename(7, "x", "y");
    sel.value = { kind: "branch", repoId: 7, name: "other" };
    wait.release();
    await p;
    expect(sel.select).not.toHaveBeenCalled();
  });
});
