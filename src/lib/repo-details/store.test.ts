// @vitest-environment jsdom
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const getRepoStats = vi.fn();
const listStashes = vi.fn();
const getOpenPrs = vi.fn();
const setGithubInterest = vi.fn();
const clearGithubInterest = vi.fn();
const updateRepoState = vi.fn();
vi.mock("../ipc", () => ({
  getRepoStats: (...a: unknown[]) => getRepoStats(...a),
  listStashes: (...a: unknown[]) => listStashes(...a),
  getOpenPrs: (...a: unknown[]) => getOpenPrs(...a),
  setGithubInterest: (...a: unknown[]) => setGithubInterest(...a),
  clearGithubInterest: (...a: unknown[]) => clearGithubInterest(...a),
  updateRepoState: (...a: unknown[]) => updateRepoState(...a),
  getRepoState: vi.fn(),
  on: vi.fn(async () => () => {}),
}));

import { openPrs } from "../stores/github.svelte";
import { patchRepoState } from "../stores/repoStates.svelte";
import { snapshots } from "../stores/snapshots.svelte";
import type { RepoSnapshot } from "../generated/RepoSnapshot";
import { repoDetails } from "./store.svelte";

const stats = (version: number, extra = {}) => ({
  version,
  baseCommits: 10,
  contributors: 2,
  gitSizeBytes: 1024,
  remotes: [],
  ...extra,
});
const stashes = (version: number) => ({ version, stashes: [] });
const snap = (version: number, tip: string, stashCount: number) =>
  ({
    repoId: 1,
    version,
    status: { kind: "ok" },
    scanning: false,
    scannedAt: null,
    data: {
      base: { name: "main", source: "auto" },
      localBranches: [{ name: "main", tipSha: tip }],
      stashCount,
    },
  }) as unknown as RepoSnapshot;
const deferred = <T>() => {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
};
const settle = async () => {
  for (let i = 0; i < 5; i++) await Promise.resolve();
  flushSync();
};

beforeEach(() => {
  for (const m of [getRepoStats, listStashes, getOpenPrs, setGithubInterest, clearGithubInterest, updateRepoState])
    m.mockReset();
  getRepoStats.mockResolvedValue(stats(1));
  listStashes.mockResolvedValue(stashes(1));
  getOpenPrs.mockResolvedValue(null);
  setGithubInterest.mockResolvedValue(undefined);
  clearGithubInterest.mockResolvedValue(undefined);
  snapshots.map.set(1, snap(1, "t1", 0));
});
afterEach(() => {
  repoDetails.hide();
  snapshots.map.clear();
});

describe("repoDetails store", () => {
  it("show_sets_interest_and_loads_all_three", async () => {
    getOpenPrs.mockResolvedValue({ fetchedAt: null, stale: false, viewerLogin: "a", prs: [], truncated: false });
    repoDetails.show(1);
    await settle();
    expect(setGithubInterest).toHaveBeenCalledWith(1, { history: null, repoDetails: true });
    expect(getRepoStats).toHaveBeenCalledWith(1);
    expect(listStashes).toHaveBeenCalledWith(1);
    expect(getOpenPrs).toHaveBeenCalledWith(1);
    expect(repoDetails.state.repoId).toBe(1);
    expect(repoDetails.state.stats?.version).toBe(1);
    expect(repoDetails.state.stashes?.version).toBe(1);
    expect(openPrs(1)).not.toBeNull();
  });

  it("hide_clears_interest", async () => {
    repoDetails.show(1);
    await settle();
    repoDetails.hide();
    expect(clearGithubInterest).toHaveBeenCalledWith(1);
    expect(repoDetails.state).toMatchObject({ repoId: null, stats: null, stashes: null });
  });

  it("older_stats_version_dropped", async () => {
    const first = deferred<ReturnType<typeof stats>>();
    getRepoStats.mockReturnValueOnce(first.promise);
    repoDetails.show(1);
    await settle();
    // newer request (base tip change) answers v6 first
    getRepoStats.mockResolvedValueOnce(stats(6));
    snapshots.map.set(1, snap(2, "t2", 0));
    await settle();
    expect(repoDetails.state.stats?.version).toBe(6);
    first.resolve(stats(5, { baseCommits: 1 }));
    await settle();
    expect(repoDetails.state.stats?.version).toBe(6);
  });

  it("older_stashes_version_dropped", async () => {
    const first = deferred<ReturnType<typeof stashes>>();
    listStashes.mockReturnValueOnce(first.promise);
    repoDetails.show(1);
    await settle();
    listStashes.mockResolvedValueOnce(stashes(6));
    repoDetails.reloadStashes();
    await settle();
    expect(repoDetails.state.stashes?.version).toBe(6);
    first.resolve(stashes(5));
    await settle();
    expect(repoDetails.state.stashes?.version).toBe(6);
  });

  it("base_tip_change_refetches_stats", async () => {
    repoDetails.show(1);
    await settle();
    expect(getRepoStats).toHaveBeenCalledTimes(1);
    snapshots.map.set(1, snap(2, "t1", 0));
    await settle();
    expect(getRepoStats).toHaveBeenCalledTimes(1);
    snapshots.map.set(1, snap(3, "t2", 0));
    await settle();
    expect(getRepoStats).toHaveBeenCalledTimes(2);
  });

  it("fetch_finished_refetches_size", async () => {
    repoDetails.show(1);
    await settle();
    expect(getRepoStats).toHaveBeenCalledTimes(1);
    updateRepoState.mockResolvedValue({
      baseOverride: null,
      autoFetchEnabled: true,
      lastFetch: { at: "2026-11-20T10:00:00Z", ok: true, auto: false, error: null },
    });
    await patchRepoState(1, {});
    await settle();
    expect(getRepoStats).toHaveBeenCalledTimes(2);
    // same fetch again: no refetch
    await patchRepoState(1, {});
    await settle();
    expect(getRepoStats).toHaveBeenCalledTimes(2);
  });

  it("stash_count_change_reloads_stashes", async () => {
    repoDetails.show(1);
    await settle();
    expect(listStashes).toHaveBeenCalledTimes(1);
    snapshots.map.set(1, snap(2, "t1", 0));
    await settle();
    expect(listStashes).toHaveBeenCalledTimes(1);
    snapshots.map.set(1, snap(3, "t1", 1));
    await settle();
    expect(listStashes).toHaveBeenCalledTimes(2);
  });

  it("late_result_after_hide_ignored", async () => {
    const s = deferred<ReturnType<typeof stats>>();
    const l = deferred<ReturnType<typeof stashes>>();
    getRepoStats.mockReturnValueOnce(s.promise);
    listStashes.mockReturnValueOnce(l.promise);
    repoDetails.show(1);
    await settle();
    repoDetails.hide();
    s.resolve(stats(3));
    l.resolve(stashes(3));
    await settle();
    expect(repoDetails.state).toMatchObject({ repoId: null, stats: null, stashes: null });
  });

  it("older_failed_stats_after_newer_success_ignored", async () => {
    const a = deferred<ReturnType<typeof stats>>();
    getRepoStats.mockReturnValueOnce(a.promise);
    repoDetails.show(1);
    await settle();
    getRepoStats.mockResolvedValueOnce(stats(2));
    snapshots.map.set(1, snap(2, "t2", 0));
    await settle();
    expect(repoDetails.state.stats?.version).toBe(2);
    a.reject(new Error("boom"));
    await settle();
    expect(repoDetails.state.statsError).toBeNull();
    expect(repoDetails.state.stats?.version).toBe(2);
  });

  it("older_failed_stashes_after_newer_success_ignored", async () => {
    const a = deferred<ReturnType<typeof stashes>>();
    listStashes.mockReturnValueOnce(a.promise);
    repoDetails.show(1);
    await settle();
    listStashes.mockResolvedValueOnce(stashes(2));
    snapshots.map.set(1, snap(2, "t1", 1));
    await settle();
    expect(repoDetails.state.stashes?.version).toBe(2);
    a.reject(new Error("boom"));
    await settle();
    expect(repoDetails.state.stashError).toBeNull();
    expect(repoDetails.state.stashes?.version).toBe(2);
  });

  it("straggler_from_previous_show_ignored", async () => {
    const a = deferred<ReturnType<typeof stats>>();
    const c = deferred<ReturnType<typeof stats>>();
    getRepoStats.mockReturnValueOnce(a.promise);
    repoDetails.show(1);
    await settle();
    repoDetails.show(2);
    await settle();
    getRepoStats.mockReturnValueOnce(c.promise);
    repoDetails.show(1);
    await settle();
    a.resolve(stats(9));
    await settle();
    expect(repoDetails.state.stats).toBeNull();
    c.resolve(stats(1));
    await settle();
    expect(repoDetails.state.stats?.version).toBe(1);
  });
});
