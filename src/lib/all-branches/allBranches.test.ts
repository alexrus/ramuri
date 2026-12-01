// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync } from "svelte";

const ipc = vi.hoisted(() => ({
  getBranchDetails: vi.fn(),
  getBranchPrs: vi.fn(),
}));
vi.mock("../ipc", async (orig) => ({ ...(await orig<object>()), ...ipc }));

import { snapshots } from "../stores/snapshots.svelte";
import { createAllBranchesData } from "./allBranches.svelte";

const summary = (n: string) => ({ authorName: n, authorEmail: `${n}@x`, subject: "s", authorTime: 1 });
const shas = (n: number) => Array.from({ length: n }, (_, i) => `sha${i}`);

function snap(version: number, remotes: [string, string][]) {
  snapshots.map.set(1, {
    repoId: 1,
    version,
    status: { kind: "fresh" },
    scanning: false,
    scannedAt: null,
    data: {
      head: { kind: "branch", name: "main" },
      operation: { kind: "none" },
      base: null,
      localBranches: [],
      remoteBranches: remotes.map(([remote, name]) => ({ remote, name, tipSha: `${remote}-${name}`, tipTime: "t", hasLocal: false })),
      worktree: { changedPaths: 0 },
      stashCount: 0,
      linkedWorktrees: [],
    },
  } as never);
}

let live: { dispose(): void } | null = null;
const make = () => (live = createAllBranchesData(1));

beforeEach(() => {
  ipc.getBranchDetails.mockReset();
  ipc.getBranchPrs.mockReset();
  ipc.getBranchPrs.mockResolvedValue({});
  ipc.getBranchDetails.mockImplementation(async (_id: number, s: string[]) => ({
    version: 1,
    commits: Object.fromEntries(s.map((x) => [x, summary(`a-${x}`)])),
  }));
  snap(1, []);
});
afterEach(() => {
  live?.dispose();
  live = null;
});

describe("createAllBranchesData", () => {
  it("authors_chunked_by_100", async () => {
    const d = make();
    d.loadAuthors(shas(250));
    expect(ipc.getBranchDetails.mock.calls.map((c) => c[1].length)).toEqual([100, 100, 50]);
    await vi.waitFor(() => expect(Object.keys(d.authors).length).toBe(250));
    expect(d.authors.sha7).toBe("a-sha7");
  });

  it("authors_not_refetched_when_cached", async () => {
    const d = make();
    d.loadAuthors(["a", "b"]);
    d.loadAuthors(["a", "b"]); // in flight
    await vi.waitFor(() => expect(d.authors.a).toBeDefined());
    d.loadAuthors(["a", "b", "c"]);
    expect(ipc.getBranchDetails.mock.calls.map((c) => c[1])).toEqual([["a", "b"], ["c"]]);
    await vi.waitFor(() => expect(d.authors.c).toBeDefined());
    d.loadAuthors(["a", "c"]);
    expect(ipc.getBranchDetails).toHaveBeenCalledTimes(2);
  });

  it("older_details_do_not_erase_authors", async () => {
    let release: (v: unknown) => void = () => {};
    ipc.getBranchDetails
      .mockImplementationOnce(() => new Promise((r) => (release = r)))
      .mockResolvedValueOnce({ version: 5, commits: { b: summary("Bea") } });
    const d = make();
    d.loadAuthors(["a"]);
    d.loadAuthors(["b"]);
    await vi.waitFor(() => expect(d.authors.b).toBe("Bea"));
    release({ version: 2, commits: { a: summary("Ann") } });
    await vi.waitFor(() => expect(d.authors.a).toBe("Ann"));
    expect(d.authors.b).toBe("Bea");
  });

  it("loadAuthors_resolves_after_all_chunks", async () => {
    const calls: { s: string[]; resolve: () => void }[] = [];
    ipc.getBranchDetails.mockImplementation(
      (_id: number, s: string[]) =>
        new Promise((r) =>
          calls.push({ s, resolve: () => r({ version: 1, commits: Object.fromEntries(s.map((x) => [x, summary(`a-${x}`)])) }) }),
        ),
    );
    const d = make();
    let done = false;
    const p = d.loadAuthors(shas(250)).then(() => (done = true));
    expect(calls.map((c) => c.s.length)).toEqual([100, 100, 50]);
    calls[0].resolve();
    calls[2].resolve();
    await vi.waitFor(() => expect(d.authors.sha249).toBeDefined());
    expect(done).toBe(false);
    calls[1].resolve();
    await p;
    expect(done).toBe(true);
    expect(Object.keys(d.authors).length).toBe(250);
  });

  it("loadAuthors_awaits_in_flight_chunk_without_refetch", async () => {
    let release: () => void = () => {};
    ipc.getBranchDetails.mockImplementationOnce(
      (_id: number, s: string[]) =>
        new Promise((r) => (release = () => r({ version: 1, commits: Object.fromEntries(s.map((x) => [x, summary(x)])) }))),
    );
    const d = make();
    const first = d.loadAuthors(["a", "b"]);
    let second = false;
    const p = d.loadAuthors(["b", "c"]).then(() => (second = true));
    expect(ipc.getBranchDetails.mock.calls.map((c) => c[1])).toEqual([["a", "b"], ["c"]]);
    await vi.waitFor(() => expect(d.authors.c).toBe("a-c"));
    await Promise.resolve();
    expect(second).toBe(false);
    release();
    await Promise.all([first, p]);
    expect(second).toBe(true);
    expect(d.authors.b).toBe("b");
    expect(ipc.getBranchDetails).toHaveBeenCalledTimes(2);
  });

  it("failed_chunk_is_listed_and_retried", async () => {
    ipc.getBranchDetails.mockRejectedValueOnce(new Error("boom"));
    const d = make();
    await expect(d.loadAuthors(["a", "b"])).resolves.toBeUndefined();
    expect([...d.failed].sort()).toEqual(["a", "b"]);
    expect(d.authors.a).toBeUndefined();
    await d.retryFailed();
    expect(ipc.getBranchDetails).toHaveBeenCalledTimes(2);
    expect(ipc.getBranchDetails.mock.calls[1][1]).toEqual(["a", "b"]);
    expect(d.failed.size).toBe(0);
    expect(d.authors.a).toBe("a-a");
  });

  it("branch_prs_refetched_when_remote_only_set_changes", async () => {
    snap(1, [["origin", "b"], ["origin", "a"]]);
    const d = make();
    flushSync();
    expect(ipc.getBranchPrs).toHaveBeenCalledTimes(1);
    expect(ipc.getBranchPrs).toHaveBeenLastCalledWith(1, [
      { remote: "origin", name: "a" },
      { remote: "origin", name: "b" },
    ]);
    // same set, new version: no refetch
    snap(2, [["origin", "a"], ["origin", "b"]]);
    flushSync();
    expect(ipc.getBranchPrs).toHaveBeenCalledTimes(1);
    ipc.getBranchPrs.mockResolvedValue({ "origin/c": { number: 3, url: "u", state: { kind: "open" }, isDraft: false } });
    snap(3, [["origin", "a"], ["origin", "b"], ["origin", "c"]]);
    flushSync();
    expect(ipc.getBranchPrs).toHaveBeenCalledTimes(2);
    await vi.waitFor(() => expect(d.remotePrs["origin/c"]?.number).toBe(3));
  });

  it("github_error_gives_empty_prs", async () => {
    ipc.getBranchPrs.mockRejectedValue({ kind: "signedOut" });
    snap(1, [["origin", "a"]]);
    const d = make();
    flushSync();
    await vi.waitFor(() => expect(ipc.getBranchPrs).toHaveBeenCalled());
    await Promise.resolve();
    expect(d.remotePrs).toEqual({});
  });
});
