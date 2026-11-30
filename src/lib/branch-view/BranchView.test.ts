// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  snap: null as any,
  repos: [{ id: 1, name: "repo", root: "/r/repo", parent: null }] as any[],
  running: [] as any[],
  subs: new Set<() => void>(),
}));
const ipc = vi.hoisted(() => ({
  getWorktreeFiles: vi.fn(),
  getBranchHistory: vi.fn(),
  getFileDiff: vi.fn(() => new Promise(() => {})),
  detectGenerators: vi.fn(async () => ({ claude: null, codex: null })),
}));
const tr = vi.hoisted(() => ({ openTree: vi.fn(), closeTree: vi.fn(), flag: { tree: false } }));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/tree.svelte", async (orig) => ({
  ...(await orig<typeof import("../stores/tree.svelte")>()),
  openTree: tr.openTree,
  closeTree: tr.closeTree,
}));
vi.mock("../features", async (orig) => {
  const m = await orig<typeof import("../features")>();
  return {
    features: new Proxy(m.features, { get: (t, k) => (k === "tree" ? tr.flag.tree : (t as any)[k]) }),
  };
});
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: () => h.snap },
  onSnapshotsChanged: (fn: () => void) => {
    h.subs.add(fn);
    return () => h.subs.delete(fn);
  },
}));
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get repos() {
      return h.repos;
    },
  },
}));
vi.mock("../stores/terminals.svelte", () => ({ runningTerminals: () => h.running }));

import { removeWorktreeRequest } from "../stores/removeWorktree.svelte";
import BranchView from "./BranchView.svelte";
import { branchView, loadMoreHistory, openBranch, resetTab, setTab } from "../stores/branchView.svelte";

const data = (over: any = {}): any => ({
  head: { kind: "branch", name: "feat" },
  base: null,
  localBranches: [
    { name: "feat", tipSha: "f1", upstream: null },
    { name: "a", tipSha: "a1", upstream: null },
    { name: "b", tipSha: "b1", upstream: null },
  ],
  remoteBranches: [],
  worktree: { changedPaths: 0 },
  ...over,
});
const setSnap = (d: any, version = 1) => (h.snap = { repoId: 1, version, data: d });
const hist = (sha: string) => ({
  groups: [{ kind: "notPushed", total: 1, commits: [{ sha }] }],
  nextCursor: null,
});

beforeEach(() => {
  vi.clearAllMocks();
  ipc.getWorktreeFiles.mockResolvedValue({ version: 1, files: [] });
  ipc.getBranchHistory.mockResolvedValue({ version: 1, ...hist("x") });
});
afterEach(() => {
  cleanup();
  tr.flag.tree = false;
  removeWorktreeRequest.value = null;
  h.repos = [{ id: 1, name: "repo", root: "/r/repo", parent: null }];
  h.running = [];
});

describe("BranchView worktree header", () => {
  const asChild = (changedPaths = 0) => {
    h.repos = [
      { id: 1, name: "shop", root: "/r/shop", parent: null },
      { id: 2, name: "login", root: "/w/shop.worktrees/login", parent: 1 },
    ];
    setSnap(data({ worktree: { changedPaths } }));
  };
  const openMenu = async () => {
    await fireEvent.click(screen.getByRole("button", { name: "Worktree actions" }));
    return screen.getByRole("menuitem", { name: "Remove worktree…" }) as HTMLButtonElement;
  };

  it("child_header_shows_badge_and_path", () => {
    asChild();
    render(BranchView, { repoId: 2, name: "feat" });
    expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("shop / feat");
    expect(screen.getByText("worktree")).toBeTruthy();
    expect(screen.getByText("/w/shop.worktrees/login")).toBeTruthy();
  });

  it("worktree_menu_lives_in_actions_group", () => {
    asChild();
    render(BranchView, { repoId: 2, name: "feat" });
    const more = screen.getByRole("button", { name: "Worktree actions" });
    expect(more.closest(".actions")).not.toBeNull();
  });

  it("top_level_has_no_worktree_header", () => {
    setSnap(data());
    render(BranchView, { repoId: 1, name: "feat" });
    expect(screen.queryByText("worktree")).toBeNull();
    expect(screen.queryByRole("button", { name: "Worktree actions" })).toBeNull();
  });

  it("menu_lists_actions_and_remove_requests_dialog", async () => {
    asChild();
    render(BranchView, { repoId: 2, name: "feat" });
    const remove = await openMenu();
    expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual([
      "Reveal in Finder",
      "Open in editor",
      "Remove worktree…",
    ]);
    expect(remove.disabled).toBe(false);
    await fireEvent.click(remove);
    expect(removeWorktreeRequest.value).toBe(2);
  });

  it("remove_disabled_with_changes", async () => {
    asChild(2);
    render(BranchView, { repoId: 2, name: "feat" });
    const remove = await openMenu();
    expect(remove.disabled).toBe(true);
    expect(remove.title).toBe("Commit or discard the changes first");
  });

  it("remove_disabled_with_running_terminal", async () => {
    asChild();
    h.running = [{ id: "t1" }];
    render(BranchView, { repoId: 2, name: "feat" });
    const remove = await openMenu();
    expect(remove.disabled).toBe(true);
    expect(remove.title).toBe("A terminal is running in this worktree");
  });
});

describe("BranchView", () => {
  it("changes_count_from_snapshot", () => {
    setSnap(data({ worktree: { changedPaths: 3 } }));
    ipc.getWorktreeFiles.mockReturnValue(new Promise(() => {}));
    render(BranchView, { repoId: 1, name: "feat" });
    expect(screen.getByRole("tab", { name: "Changes · 3" })).toBeTruthy();
  });

  it("other_branch_history_only", () => {
    setSnap(data({ worktree: { changedPaths: 3 } }));
    render(BranchView, { repoId: 1, name: "a" });
    expect(screen.queryByRole("tablist")).toBeNull();
    expect(screen.getByTestId("history-body")).toBeTruthy();
  });

  it("header_detached_shows_short_sha", () => {
    setSnap(data({ head: { kind: "detached", sha: "abcdef0123456" } }));
    render(BranchView, { repoId: 1, name: "HEAD" });
    expect(screen.getByRole("heading").textContent).toBe("repo / abcdef0 (detached)");
  });

  it("result_for_previous_branch_dropped", async () => {
    setSnap(data());
    let resolveA: (v: any) => void = () => {};
    ipc.getBranchHistory.mockImplementation((_id: number, name: string) =>
      name === "a" ? new Promise((r) => (resolveA = r)) : Promise.resolve({ version: 1, ...hist("from-b") }),
    );
    openBranch(1, "a");
    openBranch(1, "b");
    await waitFor(() => expect(branchView.history?.groups[0].commits[0].sha).toBe("from-b"));
    resolveA({ version: 9, ...hist("from-a") });
    await Promise.resolve();
    await Promise.resolve();
    expect(branchView.history?.groups[0].commits[0].sha).toBe("from-b");
  });

  it("query_error_inline_retry", async () => {
    setSnap(data({ worktree: { changedPaths: 1 } }));
    ipc.getWorktreeFiles.mockResolvedValueOnce({ version: 1, files: [{ path: "a.txt" }] });
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(branchView.files).toHaveLength(1));
    ipc.getWorktreeFiles.mockRejectedValueOnce("boom");
    setSnap(data({ worktree: { changedPaths: 1 } }), 2);
    h.subs.forEach((f) => f());
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("boom");
    expect(branchView.files).toHaveLength(1);
    ipc.getWorktreeFiles.mockResolvedValueOnce({ version: 3, files: [] });
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(branchView.files).toHaveLength(0));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(ipc.getWorktreeFiles).toHaveBeenCalledTimes(3);
  });

  const paged = (sha: string, next: string | null) => ({
    version: 1,
    groups: [{ kind: "notPushed", total: 3, commits: [{ sha }] }],
    nextCursor: next,
  });
  const fire = () => h.subs.forEach((f) => f());

  it("load_more_ignored_while_in_flight", async () => {
    setSnap(data());
    ipc.getBranchHistory.mockResolvedValueOnce(paged("p1", "c1"));
    openBranch(1, "a");
    await waitFor(() => expect(branchView.history?.nextCursor).toBe("c1"));
    ipc.getBranchHistory.mockClear();
    ipc.getBranchHistory.mockReturnValue(new Promise(() => {}));
    void loadMoreHistory();
    void loadMoreHistory();
    expect(ipc.getBranchHistory).toHaveBeenCalledTimes(1);
  });

  it("load_more_noop_without_cursor", async () => {
    setSnap(data());
    ipc.getBranchHistory.mockResolvedValueOnce(paged("p1", null));
    openBranch(1, "a");
    await waitFor(() => expect(branchView.history).not.toBeNull());
    ipc.getBranchHistory.mockClear();
    await loadMoreHistory();
    expect(ipc.getBranchHistory).not.toHaveBeenCalled();
  });

  it("load_more_reply_for_previous_branch_dropped", async () => {
    setSnap(data());
    ipc.getBranchHistory.mockResolvedValueOnce(paged("a1", "c1"));
    openBranch(1, "a");
    await waitFor(() => expect(branchView.history?.nextCursor).toBe("c1"));
    let resolvePage: (v: any) => void = () => {};
    ipc.getBranchHistory.mockReturnValueOnce(new Promise((r) => (resolvePage = r)));
    const p = loadMoreHistory();
    ipc.getBranchHistory.mockResolvedValueOnce(paged("b1", null));
    openBranch(1, "b");
    await waitFor(() => expect(branchView.history?.groups[0].commits[0].sha).toBe("b1"));
    resolvePage(paged("a-page2", null));
    await p;
    expect(branchView.history?.groups[0].commits.map((c: any) => c.sha)).toEqual(["b1"]);
  });

  it("load_more_works_after_history_key_change_mid_page", async () => {
    setSnap(data());
    ipc.getBranchHistory.mockResolvedValueOnce(paged("p1", "c1"));
    openBranch(1, "a");
    await waitFor(() => expect(branchView.history?.nextCursor).toBe("c1"));
    ipc.getBranchHistory.mockReturnValueOnce(new Promise(() => {}));
    void loadMoreHistory();
    const d = data();
    d.localBranches[1].tipSha = "a2";
    setSnap(d, 2);
    ipc.getBranchHistory.mockResolvedValueOnce({ ...paged("p1-new", "c1"), version: 2 });
    fire();
    await waitFor(() => expect(branchView.history?.groups[0].commits[0].sha).toBe("p1-new"));
    ipc.getBranchHistory.mockClear();
    ipc.getBranchHistory.mockResolvedValueOnce(paged("p2", null));
    await loadMoreHistory();
    expect(ipc.getBranchHistory).toHaveBeenCalledTimes(1);
  });

  it("default_tab_rechosen_when_snapshot_arrives_late", async () => {
    h.snap = undefined;
    ipc.getBranchHistory.mockClear();
    openBranch(1, "feat");
    expect(ipc.getBranchHistory).not.toHaveBeenCalled();
    setSnap(data({ worktree: { changedPaths: 2 } }));
    fire();
    await waitFor(() => expect(branchView.tab).toBe("changes"));
    expect(ipc.getWorktreeFiles).toHaveBeenCalled();
  });

  it("hand_picked_tab_kept_when_snapshot_arrives_late", async () => {
    h.snap = undefined;
    openBranch(1, "feat");
    setTab("history");
    setSnap(data({ worktree: { changedPaths: 2 } }));
    fire();
    expect(branchView.tab).toBe("history");
  });

  it("load_more_ignored_while_reload_in_flight", async () => {
    setSnap(data());
    ipc.getBranchHistory.mockResolvedValueOnce(paged("p1", "c1"));
    openBranch(1, "a");
    await waitFor(() => expect(branchView.history?.nextCursor).toBe("c1"));
    let resolveReload: (v: any) => void = () => {};
    ipc.getBranchHistory.mockReturnValueOnce(new Promise((r) => (resolveReload = r)));
    const d = data();
    d.localBranches[1].tipSha = "a2";
    setSnap(d, 2);
    fire();
    ipc.getBranchHistory.mockClear();
    let resolvePage: (v: any) => void = () => {};
    ipc.getBranchHistory.mockReturnValue(new Promise((r) => (resolvePage = r)));
    const p = loadMoreHistory();
    resolveReload({ ...paged("fresh", null), version: 2 });
    await waitFor(() => expect(branchView.history?.groups[0].commits[0].sha).toBe("fresh"));
    resolvePage(paged("stale-page", null));
    await p;
    expect(branchView.history?.groups[0].commits.map((c: any) => c.sha)).toEqual(["fresh"]);
  });
});

describe("BranchView tree tab", () => {
  it("non-checked-out branch shows History and Tree tabs", () => {
    tr.flag.tree = true;
    setSnap(data({ worktree: { changedPaths: 3 } }));
    render(BranchView, { repoId: 1, name: "a" });
    expect(screen.queryByRole("tab", { name: /Changes/ })).toBeNull();
    expect(screen.getByRole("tab", { name: "History" })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Tree" })).toBeTruthy();
  });

  it("checked-out branch shows Changes, History and Tree", () => {
    tr.flag.tree = true;
    setSnap(data({ worktree: { changedPaths: 3 } }));
    ipc.getWorktreeFiles.mockReturnValue(new Promise(() => {}));
    render(BranchView, { repoId: 1, name: "feat" });
    expect(screen.getAllByRole("tab").map((t) => t.textContent?.trim())).toEqual(["Changes · 3", "History", "Tree"]);
  });

  it("flag off keeps today's tabs", () => {
    setSnap(data());
    render(BranchView, { repoId: 1, name: "a" });
    expect(screen.queryByRole("tablist")).toBeNull();
    expect(screen.queryByRole("tab", { name: "Tree" })).toBeNull();
    expect(tr.openTree).not.toHaveBeenCalled();
  });

  it("clicking Tree opens it, leaving closes it", async () => {
    tr.flag.tree = true;
    setSnap(data());
    render(BranchView, { repoId: 1, name: "a" });
    await fireEvent.click(screen.getByRole("tab", { name: "Tree" }));
    expect(screen.getByTestId("tree-tab")).toBeTruthy();
    expect(tr.openTree).toHaveBeenCalledWith(1, "a");
    await fireEvent.click(screen.getByRole("tab", { name: "History" }));
    expect(tr.closeTree).toHaveBeenCalled();
  });

  it("tree stays selected when switching branch", async () => {
    tr.flag.tree = true;
    setSnap(data());
    const r = render(BranchView, { repoId: 1, name: "a" });
    await fireEvent.click(screen.getByRole("tab", { name: "Tree" }));
    await r.rerender({ repoId: 1, name: "b" });
    expect(branchView.tab).toBe("tree");
    expect(screen.getByTestId("tree-tab")).toBeTruthy();
    expect(tr.openTree).toHaveBeenLastCalledWith(1, "b");
  });

  it("reopening the branch view after unmount uses the default tab", async () => {
    tr.flag.tree = true;
    setSnap(data());
    const r = render(BranchView, { repoId: 1, name: "a" });
    await fireEvent.click(screen.getByRole("tab", { name: "Tree" }));
    r.unmount();
    render(BranchView, { repoId: 1, name: "a" });
    expect(branchView.tab).toBe("history");
    expect(screen.queryByTestId("tree-tab")).toBeNull();
  });

  it("unmount from the tree tab closes tree once", async () => {
    tr.flag.tree = true;
    setSnap(data());
    const r = render(BranchView, { repoId: 1, name: "a" });
    await fireEvent.click(screen.getByRole("tab", { name: "Tree" }));
    tr.closeTree.mockClear();
    r.unmount();
    expect(tr.closeTree).toHaveBeenCalledTimes(1);
    expect(branchView.tab).toBe("history");
  });

  it("resetTab closes tree itself, whatever the teardown order", async () => {
    tr.flag.tree = true;
    setSnap(data());
    const r = render(BranchView, { repoId: 1, name: "a" });
    await fireEvent.click(screen.getByRole("tab", { name: "Tree" }));
    tr.closeTree.mockClear();
    // onDestroy (resetTab) running before the effect cleanup (closeBranch)
    resetTab();
    expect(tr.closeTree).toHaveBeenCalledTimes(1);
    r.unmount();
    expect(tr.closeTree).toHaveBeenCalledTimes(1);
  });

  it("switching repo leaves tree for the default tab", async () => {
    tr.flag.tree = true;
    setSnap(data());
    const r = render(BranchView, { repoId: 1, name: "a" });
    await fireEvent.click(screen.getByRole("tab", { name: "Tree" }));
    await r.rerender({ repoId: 2, name: "a" });
    expect(branchView.tab).toBe("history");
  });
});
