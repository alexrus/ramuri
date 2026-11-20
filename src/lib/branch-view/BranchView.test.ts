// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  snap: null as any,
  subs: new Set<() => void>(),
}));
const ipc = vi.hoisted(() => ({ getWorktreeFiles: vi.fn(), getBranchHistory: vi.fn() }));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: () => h.snap },
  onSnapshotsChanged: (fn: () => void) => {
    h.subs.add(fn);
    return () => h.subs.delete(fn);
  },
}));
vi.mock("../stores/selection.svelte", () => ({
  selection: { repos: [{ id: 1, name: "repo" }] },
}));

import BranchView from "./BranchView.svelte";
import { branchView, openBranch } from "../stores/branchView.svelte";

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
afterEach(cleanup);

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
});
