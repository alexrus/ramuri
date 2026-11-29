// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const subs = vi.hoisted(() => new Set<() => void>());
vi.mock("../stores/snapshots.svelte", async (orig) => ({
  ...(await orig<object>()),
  onSnapshotsChanged: (fn: () => void) => {
    subs.add(fn);
    return () => subs.delete(fn);
  },
}));

import { snapshots } from "../stores/snapshots.svelte";
import { waitForBranch, waitForHead } from "./afterSwitch";

const setHead = (head: object) => {
  snapshots.map.set(1, { repoId: 1, version: 1, data: { head } } as never);
  subs.forEach((f) => f());
};

beforeEach(() => {
  vi.useFakeTimers();
  subs.clear();
  setHead({ kind: "branch", name: "main" });
});
afterEach(() => vi.useRealTimers());

describe("waitForHead", () => {
  it("resolves_on_snapshot_with_new_head", async () => {
    let done = false;
    const p = waitForHead(1, "feature").then(() => (done = true));
    setHead({ kind: "branch", name: "other" });
    await Promise.resolve();
    expect(done).toBe(false);
    setHead({ kind: "branch", name: "feature" });
    await p;
    expect(done).toBe(true);
    expect(subs.size).toBe(0);
  });

  it("wait_for_head_times_out", async () => {
    let done = false;
    const p = waitForHead(1, "feature", 5000).then(() => (done = true));
    await vi.advanceTimersByTimeAsync(4999);
    expect(done).toBe(false);
    await vi.advanceTimersByTimeAsync(2);
    await p;
    expect(done).toBe(true);
    expect(subs.size).toBe(0);
  });
});

describe("waitForBranch", () => {
  const setBranches = (names: string[]) => {
    snapshots.map.set(1, {
      repoId: 1,
      version: 1,
      data: { head: { kind: "branch", name: "main" }, localBranches: names.map((name) => ({ name })) },
    } as never);
    subs.forEach((f) => f());
  };

  it("resolves_when_branch_listed", async () => {
    setBranches(["main", "x"]);
    let done = false;
    const p = waitForBranch(1, "y").then(() => (done = true));
    await Promise.resolve();
    expect(done).toBe(false);
    setBranches(["main", "y"]);
    await p;
    expect(done).toBe(true);
    expect(subs.size).toBe(0);
  });

  it("wait_for_branch_times_out", async () => {
    setBranches(["main"]);
    let done = false;
    const p = waitForBranch(1, "y", 5000).then(() => (done = true));
    await vi.advanceTimersByTimeAsync(5001);
    await p;
    expect(done).toBe(true);
    expect(subs.size).toBe(0);
  });
});
