// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const ipc = vi.hoisted(() => ({ addWorktree: vi.fn() }));
vi.mock("../ipc", () => ipc);

const store = vi.hoisted(() => {
  const subs = new Set<() => void>();
  return {
    repos: [] as any[],
    subs,
    select: vi.fn(),
    emit(repos: any[]) {
      store.repos = repos;
      subs.forEach((fn) => fn());
    },
  };
});
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get repos() {
      return store.repos;
    },
  },
  select: store.select,
  onReposChanged: (fn: () => void) => {
    store.subs.add(fn);
    return () => store.subs.delete(fn);
  },
}));

const after = vi.hoisted(() => ({ waitForBranch: vi.fn() }));
vi.mock("../all-branches/afterSwitch", () => after);

import { createWorktree, waitForChild, worktreeBusy } from "./newWorktree.svelte";

const main = { id: 1, root: "/r", parent: null };
const child = { id: 7, root: "/r/.worktrees/x", parent: 1 };
const spec = { kind: "new" as const, name: "fix/x", from: "main" };

beforeEach(() => {
  vi.clearAllMocks();
  store.repos = [main];
  store.subs.clear();
  after.waitForBranch.mockResolvedValue(undefined);
});
afterEach(() => vi.useRealTimers());

describe("newWorktree", () => {
  it("selects the child once it appears", async () => {
    ipc.addWorktree.mockResolvedValue("/r/.worktrees/x");
    const onError = vi.fn();
    const done = createWorktree(1, spec, onError);
    expect(worktreeBusy.has(1)).toBe(true);
    await vi.waitFor(() => expect(store.subs.size).toBe(1));
    store.emit([main, child]);
    await done;
    expect(after.waitForBranch).toHaveBeenCalledWith(7, "fix/x");
    expect(store.select).toHaveBeenCalledWith({ kind: "branch", repoId: 7, name: "fix/x" });
    expect(onError).not.toHaveBeenCalled();
    expect(worktreeBusy.has(1)).toBe(false);
    expect(store.subs.size).toBe(0);
  });

  it("selects right away when the child is already listed", async () => {
    store.repos = [main, child];
    await expect(waitForChild(1, "/r/.worktrees/x")).resolves.toBe(7);
  });

  it("ignores a child of another parent at the same root", async () => {
    vi.useFakeTimers();
    store.repos = [main, { ...child, parent: 2 }];
    const found = waitForChild(1, "/r/.worktrees/x", 100);
    vi.advanceTimersByTime(100);
    await expect(found).resolves.toBeNull();
  });

  it("reports git errors and does not select", async () => {
    ipc.addWorktree.mockRejectedValue("fatal: a branch named 'dup' already exists");
    const onError = vi.fn();
    await createWorktree(1, { kind: "new", name: "dup", from: "main" }, onError);
    expect(onError).toHaveBeenCalledWith("fatal: a branch named 'dup' already exists");
    expect(store.select).not.toHaveBeenCalled();
    expect(worktreeBusy.has(1)).toBe(false);
  });

  it("no_select_after_timeout", async () => {
    vi.useFakeTimers();
    ipc.addWorktree.mockResolvedValue("/r/.worktrees/x");
    const onError = vi.fn();
    const done = createWorktree(1, spec, onError);
    await vi.advanceTimersByTimeAsync(15000);
    await done;
    expect(store.select).not.toHaveBeenCalled();
    expect(onError).not.toHaveBeenCalled();
    expect(worktreeBusy.has(1)).toBe(false);
    expect(store.subs.size).toBe(0);
  });
});
