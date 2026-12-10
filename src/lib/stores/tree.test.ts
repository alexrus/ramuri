import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
  snaps: new Map<number, any>(),
  subs: new Set<() => void>(),
}));
const ipc = vi.hoisted(() => ({
  getRepoGraph: vi.fn(),
  getCommit: vi.fn(),
  getCommitFileDiff: vi.fn(),
}));
vi.mock("../ipc", () => ipc);
vi.mock("./settings.svelte", () => ({
  settings: { value: null },
  onSettingsChanged: () => () => {},
}));
vi.mock("./snapshots.svelte", () => ({
  snapshots: {
    map: h.snaps,
    get: (id: number) => h.snaps.get(id),
  },
  onSnapshotsChanged: (fn: () => void) => {
    h.subs.add(fn);
    return () => h.subs.delete(fn);
  },
}));

type Store = typeof import("./tree.svelte");
let s: Store;

const c = (sha: string, parents: string[] = []): any => ({
  sha, parents, authorName: "A", authorEmail: "a@x", authorTime: 1, subject: sha,
});
const local = (name: string, sha: string, upstream: string | null = null, isHead = false): any => ({
  name, kind: "local", sha, isHead, upstream,
});
const remote = (name: string, sha: string): any => ({ name, kind: "remote", sha, isHead: false, upstream: null });
const first = (commits: any[], nextOffset: number | null, refs: any[], extra: any = {}): any => ({
  commits, tips: ["t1", "t2"], refs, unpushed: [], detachedHead: null, nextOffset, ...extra,
});
const page = (commits: any[], nextOffset: number | null): any => ({
  commits, tips: ["t1", "t2"], refs: null, unpushed: null, detachedHead: null, nextOffset,
});
const deferred = <T>() => {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((r, j) => ((resolve = r), (reject = j)));
  return { promise, resolve, reject };
};
const flush = () => new Promise((r) => setTimeout(r, 0));

/** Snapshot with local branches `[name, tip, ahead, behind]`. */
const setSnap = (repoId: number, version: number, branches: [string, string, number, number][]) => {
  h.snaps.set(repoId, {
    repoId, version, status: { kind: "fresh" }, scanning: false, scannedAt: null,
    data: {
      head: { kind: "branch", name: "main" },
      localBranches: branches.map(([name, tipSha, ahead, behind]) => ({
        name, tipSha, upstream: { refName: `refs/remotes/origin/${name}`, ahead, behind },
      })),
      remoteBranches: [],
    },
  });
};
const fireSnap = () => h.subs.forEach((fn) => fn());

beforeEach(async () => {
  vi.clearAllMocks();
  ipc.getRepoGraph.mockReset();
  vi.resetModules();
  h.snaps.clear();
  h.subs.clear();
  setSnap(1, 1, [["main", "b", 0, 0]]);
  ipc.getCommit.mockImplementation(async (_r: number, sha: string) => ({
    sha, parents: [], authorName: "A", authorEmail: "a@x", authorTime: 1, committerTime: 1,
    subject: sha, body: "", files: [],
  }));
  s = await import("./tree.svelte");
});

describe("tree store", () => {
  it("first open loads page and scrolls to branch tip", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(
      first([c("a", ["b"]), c("b", ["r"]), c("r")], null, [local("main", "b", "origin/main", true), remote("origin/main", "r")], {
        unpushed: ["a"],
      }),
    );
    s.openTree(1, "main");
    expect(s.tree.loading).toBe(true);
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledWith(1, { kind: "all" }, null, 0);
    expect(s.tree.loading).toBe(false);
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["a", "b", "r"]);
    expect(s.tree.commits.get("a")?.subject).toBe("a");
    expect(s.tree.scrollTarget).toBe(1);
    expect(s.tree.localBranches).toEqual(["main"]);
    expect(s.tree.unpushed.has("a")).toBe(true);
    expect(s.tree.done).toBe(true);
    expect(s.tree.options).toEqual({ scope: "all", remotes: true, tags: true, focus: null });
    expect(s.tree.pills.get("b")?.[0]).toMatchObject({ kind: "head", name: "main", emphasized: true });
  });

  it("first open loads pages until branch tip is loaded", async () => {
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("x", ["y"]), c("y", ["b"])], 2, [local("main", "b"), local("dev", "x")]))
      .mockResolvedValueOnce(page([c("b", ["z"])], 3))
      .mockResolvedValueOnce(page([c("z")], null));
    s.openTree(1, "main");
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
    expect(ipc.getRepoGraph).toHaveBeenLastCalledWith(1, { kind: "all" }, ["t1", "t2"], 2);
    expect(s.tree.scrollTarget).toBe(2);
    expect(s.tree.done).toBe(false);
  });

  it("detached HEAD opened as HEAD scrolls to the detached commit", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("a", ["d"]), c("d")], null, [local("main", "a")], { detachedHead: "d" }));
    s.openTree(1, "HEAD");
    await flush();
    expect(s.tree.scrollTarget).toBe(1);
    expect(s.tree.pills.get("d")?.[0]).toMatchObject({ kind: "head", name: "HEAD", emphasized: true });
    expect(s.tree.localBranches).toEqual(["main"]);
  });

  it("loadMoreTree passes pinned tips and offset", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b", ["c"])], 1, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    const d = deferred<any>();
    ipc.getRepoGraph.mockReturnValueOnce(d.promise);
    const p1 = s.loadMoreTree();
    const p2 = s.loadMoreTree();
    expect(s.tree.pageLoading).toBe(true);
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
    expect(ipc.getRepoGraph).toHaveBeenLastCalledWith(1, { kind: "all" }, ["t1", "t2"], 1);
    d.resolve(page([c("c")], null));
    await Promise.all([p1, p2]);
    expect(s.tree.pageLoading).toBe(false);
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["b", "c"]);
    expect(s.tree.done).toBe(true);
    await s.loadMoreTree();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
  });

  it("scope change reloads, remotes toggle does not", async () => {
    const refs = [local("main", "b"), remote("origin/main", "r")];
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b", ["r"]), c("r")], null, refs));
    s.openTree(1, "main");
    await flush();
    expect(s.tree.pills.get("r")?.[0]).toMatchObject({ kind: "remote", name: "origin/main" });
    s.setTreeOption("remotes", false);
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1);
    expect(s.tree.pills.has("r")).toBe(false);
    expect(s.tree.rows.length).toBe(2);

    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b")], null, [local("main", "b")]));
    s.setTreeOption("scope", "this");
    expect(s.tree.rows.length).toBe(0);
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenLastCalledWith(1, { kind: "thisBranch", name: "main" }, null, 0);
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["b"]);
    expect(s.tree.options).toMatchObject({ scope: "this", remotes: false });
  });

  it("reopening the same repo with an unchanged graph keeps pages", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("x", ["b"]), c("b")], null, [local("main", "b"), local("dev", "x")]));
    s.openTree(1, "main");
    await flush();
    s.closeTree();
    s.openTree(1, "dev");
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1);
    expect(s.tree.scrollTarget).toBe(0);
    expect(s.tree.pills.get("x")?.[0]).toMatchObject({ name: "dev", emphasized: true });
  });

  it("focus loads until tip then dims non-ancestors", async () => {
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("x", ["x0"]), c("x0", ["base"])], 2, [local("main", "x"), local("feat", "f")]))
      .mockResolvedValueOnce(page([c("f", ["base"])], 3))
      .mockResolvedValueOnce(page([c("base")], null));
    s.openTree(1, "main");
    await flush();
    expect(s.tree.scrollTarget).toBe(0);
    expect(s.tree.focusSet).toBeNull();
    s.setTreeOption("focus", "feat");
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
    expect(s.tree.scrollTarget).toBe(2);
    expect([...s.tree.focusSet!]).toEqual(["f"]);
    await s.loadMoreTree();
    expect([...s.tree.focusSet!].sort()).toEqual(["base", "f"]);
    s.setTreeOption("focus", null);
    expect(s.tree.focusSet).toBeNull();
  });

  it("seek gives up after SEEK_PAGE_LIMIT pages", async () => {
    let n = 0;
    ipc.getRepoGraph.mockImplementation(async (_r: number, _s: any, tips: any) =>
      tips === null
        ? first([c("x0")], 1, [local("main", "x0"), local("old", "gone")])
        : page([c(`p${++n}`)], n >= 40 ? null : 1 + n),
    );
    s.openTree(1, "main");
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1);
    expect(s.tree.scrollTarget).toBe(0);
    s.setTreeOption("focus", "old");
    for (let i = 0; i < 30; i++) await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1 + s.SEEK_PAGE_LIMIT);
    expect(s.SEEK_PAGE_LIMIT).toBe(20);
    expect(s.tree.scrollTarget).toBe(0);
    expect(s.tree.focusSet).toBeNull();
    expect(s.tree.options.focus).toBe("old");
    expect(s.tree.done).toBe(false);
  });

  it("branch tip seek gives up after SEEK_PAGE_LIMIT pages", async () => {
    let n = 0;
    ipc.getRepoGraph.mockImplementation(async (_r: number, _s: any, tips: any) =>
      tips === null ? first([c("x0")], 1, [local("main", "gone")]) : page([c(`p${++n}`)], n >= 40 ? null : 1 + n),
    );
    s.openTree(1, "main");
    for (let i = 0; i < 30; i++) await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1 + s.SEEK_PAGE_LIMIT);
    expect(s.tree.scrollTarget).toBeNull();
  });

  it("this scope lists only loaded branch tips as focus chips", async () => {
    const refs = [local("main", "b"), local("feat", "f"), local("old", "o")];
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b", ["f"])], null, refs));
    s.openTree(1, "main");
    await flush();
    expect(s.tree.localBranches).toEqual(["main", "feat", "old"]);
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("b", ["m"])], 1, refs))
      .mockResolvedValueOnce(page([c("m", ["f"]), c("f")], null));
    s.setTreeOption("scope", "this");
    await flush();
    expect(s.tree.localBranches).toEqual(["main"]);
    await s.loadMoreTree();
    expect(s.tree.localBranches).toEqual(["main", "feat"]);
  });

  it("snapshot change reloads and keeps selection", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b", ["a"]), c("a")], null, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    await s.treeCommits.select("a");
    expect(s.treeCommits.selectedCommit).toBe("a");
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("n", ["b"]), c("b", ["a"]), c("a")], null, [local("main", "n")]));
    setSnap(1, 2, [["main", "n", 1, 0]]);
    fireSnap();
    // a selection marks the graph stale (D7): Refresh reloads it
    s.refreshTree();
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
    expect(ipc.getRepoGraph).toHaveBeenLastCalledWith(1, { kind: "all" }, null, 0);
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["n", "b", "a"]);
    expect(s.treeCommits.selectedCommit).toBe("a");
    // same graph key: no reload
    setSnap(1, 3, [["main", "n", 1, 0]]);
    fireSnap();
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
  });

  it("snapshot change never seeks or moves the scroll target", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("a", ["b"]), c("b")], null, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    expect(s.tree.scrollTarget).toBe(1);
    // tip moved to another index, and is not on the first page: no seek, one call
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("x", ["y"]), c("y", ["z"])], 2, [local("main", "z")]))
      .mockResolvedValue(page([c("z")], null));
    setSnap(1, 2, [["main", "z", 0, 0]]);
    fireSnap();
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["x", "y"]);
    expect(s.tree.scrollTarget).toBeNull();
    // tip on the first page at a new index: still no scroll target
    ipc.getRepoGraph.mockReset();
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("n", ["b"]), c("b")], null, [local("main", "n")]));
    setSnap(1, 3, [["main", "n", 0, 0]]);
    fireSnap();
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1);
    expect(s.tree.scrollTarget).toBeNull();
  });

  it("focus set while the first page loads scrolls to the focus tip", async () => {
    const d = deferred<any>();
    ipc.getRepoGraph.mockReturnValueOnce(d.promise);
    s.openTree(1, "main");
    s.setTreeOption("focus", "feat");
    d.resolve(first([c("b", ["f"]), c("f")], null, [local("main", "b"), local("feat", "f")]));
    await flush();
    expect(s.tree.scrollTarget).toBe(1);
    expect([...s.tree.focusSet!]).toEqual(["f"]);
  });

  it("snapshot change drops selection when sha is gone", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b", ["a"]), c("a")], null, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    await s.treeCommits.select("b");
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("a")], null, [local("main", "a")]));
    setSnap(1, 2, [["main", "a", 0, 0]]);
    fireSnap();
    // a selection marks the graph stale (D7): Refresh reloads it
    s.refreshTree();
    await flush();
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["a"]);
    expect(s.treeCommits.selectedCommit).toBeNull();
  });

  it("sync hint comes from the snapshot's ahead/behind", async () => {
    setSnap(1, 1, [["main", "b", 2, 1]]);
    ipc.getRepoGraph.mockResolvedValueOnce(
      first([c("b", ["r"]), c("r")], null, [local("main", "b", "origin/main"), remote("origin/main", "r")]),
    );
    s.openTree(1, "main");
    await flush();
    expect(s.tree.pills.get("b")?.[0]).toMatchObject({ name: "main", sync: "↑2 ↓1" });
  });

  it("empty page shows no commits note", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([], null, []));
    s.openTree(1, "main");
    await flush();
    expect(s.tree.rows.length === 0 && s.tree.done && !s.tree.error).toBe(true);
    expect(s.tree.scrollTarget).toBeNull();
    expect(s.tree.loading).toBe(false);
  });

  it("stale page after branch switch is ignored", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b")], null, [local("main", "b"), local("feat", "f")]));
    s.openTree(1, "main");
    await flush();
    const d1 = deferred<any>();
    const d2 = deferred<any>();
    ipc.getRepoGraph.mockReturnValueOnce(d1.promise).mockReturnValueOnce(d2.promise);
    s.setTreeOption("scope", "this");
    s.openTree(1, "feat");
    expect(ipc.getRepoGraph).toHaveBeenLastCalledWith(1, { kind: "thisBranch", name: "feat" }, null, 0);
    d1.resolve(first([c("b")], null, [local("main", "b")]));
    await flush();
    expect(s.tree.rows.length).toBe(0);
    expect(s.tree.loading).toBe(true);
    d2.resolve(first([c("f")], null, [local("feat", "f")]));
    await flush();
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["f"]);
    expect(s.tree.scrollTarget).toBe(0);
  });

  it("stale page after repo switch is ignored", async () => {
    setSnap(2, 1, [["dev", "q", 0, 0]]);
    const d1 = deferred<any>();
    ipc.getRepoGraph.mockReturnValueOnce(d1.promise).mockResolvedValueOnce(first([c("q")], null, [local("dev", "q")]));
    s.openTree(1, "main");
    s.openTree(2, "dev");
    await flush();
    d1.resolve(first([c("b")], null, [local("main", "b")]));
    await flush();
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["q"]);
  });

  it("error then retryTree", async () => {
    ipc.getRepoGraph.mockRejectedValueOnce(new Error("boom"));
    s.openTree(1, "main");
    await flush();
    expect(s.tree.error).toBe("boom");
    expect(s.tree.loading).toBe(false);
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b")], null, [local("main", "b")]));
    s.retryTree();
    await flush();
    expect(s.tree.error).toBeNull();
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["b"]);
    expect(ipc.getRepoGraph).toHaveBeenLastCalledWith(1, { kind: "all" }, null, 0);
  });

  it("page error then retryTree continues from the same offset", async () => {
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("x", ["b"])], 1, [local("main", "b")]))
      .mockRejectedValueOnce(new Error("page"));
    s.openTree(1, "main");
    await flush();
    expect(s.tree.error).toBe("page");
    expect(s.tree.scrollTarget).toBeNull();
    ipc.getRepoGraph.mockResolvedValueOnce(page([c("b")], null));
    s.retryTree();
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenLastCalledWith(1, { kind: "all" }, ["t1", "t2"], 1);
    expect(s.tree.error).toBeNull();
    expect(s.tree.scrollTarget).toBe(1);
  });

  it("page error: loadMoreTree does not retry until retryTree", async () => {
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("x", ["b"])], 1, [local("main", "x")]))
      .mockRejectedValueOnce(new Error("page"));
    s.openTree(1, "main");
    await flush();
    await s.loadMoreTree();
    await flush();
    expect(s.tree.error).toBe("page");
    const calls = ipc.getRepoGraph.mock.calls.length;
    await s.loadMoreTree();
    await s.loadMoreTree();
    expect(ipc.getRepoGraph.mock.calls.length).toBe(calls);
    ipc.getRepoGraph.mockResolvedValueOnce(page([c("b")], null));
    s.retryTree();
    await flush();
    expect(ipc.getRepoGraph.mock.calls.length).toBe(calls + 1);
    expect(s.tree.error).toBeNull();
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["x", "b"]);
  });

  it("details still loading when Tree closes load after reopen", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b", ["a"]), c("a")], null, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    const d = deferred<any>();
    ipc.getCommit.mockReturnValueOnce(d.promise);
    const p = s.treeCommits.select("a");
    s.closeTree();
    s.openTree(1, "main");
    d.resolve({ sha: "a", parents: [], authorName: "A", authorEmail: "a@x", authorTime: 1, committerTime: 1, subject: "a", body: "", files: [] });
    await p;
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1);
    expect(s.treeCommits.selectedCommit).toBe("a");
    expect(s.treeCommits.info?.sha).toBe("a");
    expect(s.treeCommits.detailsError).toBeNull();
  });

  it("file diff still loading when Tree closes loads after reopen", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b", ["a"]), c("a")], null, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    ipc.getCommit.mockResolvedValueOnce({
      sha: "a", parents: [], authorName: "A", authorEmail: "a@x", authorTime: 1, committerTime: 1, subject: "a", body: "",
      files: [{ path: "f.ts", origPath: null, status: "M", added: 1, removed: 0, binary: false, group: 0 }],
    });
    const d = deferred<any>();
    const diff = (path: string): any => ({
      oldPath: path, newPath: path, status: "M", binary: false, binarySize: null, submodule: null,
      modeChange: null, hunks: [], lineCount: 0, tooLarge: false,
    });
    ipc.getCommitFileDiff.mockReturnValueOnce(d.promise).mockResolvedValueOnce(diff("f.ts"));
    await s.treeCommits.select("a");
    expect(s.treeCommits.selectedFile).toBe("f.ts");
    expect(s.treeCommits.loadingDiff).toBe(true);
    s.closeTree();
    s.openTree(1, "dev");
    d.resolve(diff("f.ts"));
    await flush();
    expect(ipc.getCommitFileDiff).toHaveBeenCalledTimes(2);
    expect(s.treeCommits.diff?.newPath).toBe("f.ts");
    expect(s.treeCommits.loadingDiff).toBe(false);
  });

  it("snapshot change with more than one page loaded marks the graph stale", async () => {
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("b", ["a"])], 1, [local("main", "b")]))
      .mockResolvedValueOnce(page([c("a")], null));
    s.openTree(1, "main");
    await flush();
    await s.loadMoreTree();
    expect(s.tree.stale).toBe(false);
    setSnap(1, 2, [["main", "n", 0, 0]]);
    fireSnap();
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
    expect(s.tree.stale).toBe(true);
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["b", "a"]);
  });

  it("snapshot change with a selected commit marks the graph stale", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b", ["a"]), c("a")], null, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    await s.treeCommits.select("a");
    setSnap(1, 2, [["main", "n", 0, 0]]);
    fireSnap();
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1);
    expect(s.tree.stale).toBe(true);
    expect(s.treeCommits.selectedCommit).toBe("a");
  });

  it("snapshot change with one page and no selection reloads", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b")], null, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("n", ["b"]), c("b")], null, [local("main", "n")]));
    setSnap(1, 2, [["main", "n", 0, 0]]);
    fireSnap();
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["n", "b"]);
    expect(s.tree.stale).toBe(false);
  });

  it("refreshTree reloads page 1 without seeking and clears stale", async () => {
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("b", ["a"])], 1, [local("main", "b")]))
      .mockResolvedValueOnce(page([c("a")], null));
    s.openTree(1, "main");
    await flush();
    await s.loadMoreTree();
    await s.treeCommits.select("b");
    setSnap(1, 2, [["main", "n", 0, 0]]);
    fireSnap();
    expect(s.tree.stale).toBe(true);
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("x", ["n"]), c("n", ["b"])], 2, [local("main", "n")]));
    s.refreshTree();
    expect(s.tree.stale).toBe(false);
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(3);
    expect(ipc.getRepoGraph).toHaveBeenLastCalledWith(1, { kind: "all" }, null, 0);
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["x", "n"]);
    expect(s.tree.scrollTarget).toBeNull();
    // the selected commit is not in the reloaded page
    expect(s.treeCommits.selectedCommit).toBeNull();
    // the same graph again: nothing to do
    fireSnap();
    await flush();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(3);
    expect(s.tree.stale).toBe(false);
  });

  it("any reload clears stale", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b")], null, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    await s.treeCommits.select("b");
    setSnap(1, 2, [["main", "n", 0, 0]]);
    fireSnap();
    expect(s.tree.stale).toBe(true);
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("n")], null, [local("main", "n")]));
    s.setTreeOption("scope", "local");
    expect(s.tree.stale).toBe(false);
    await flush();
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["n"]);
  });

  it("focus tip beyond page 1 after a reload dims nothing until its row loads", async () => {
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("x", ["base"])], 1, [local("main", "x"), local("feat", "f")]))
      .mockResolvedValueOnce(page([c("f", ["base"]), c("base")], null));
    s.openTree(1, "main");
    await flush();
    s.setTreeOption("focus", "feat");
    await flush();
    expect([...s.tree.focusSet!].sort()).toEqual(["base", "f"]);
    setSnap(1, 2, [["main", "y", 0, 0]]);
    fireSnap();
    ipc.getRepoGraph
      .mockResolvedValueOnce(first([c("y", ["x"]), c("x", ["base"])], 2, [local("main", "y"), local("feat", "f")]))
      .mockResolvedValueOnce(page([c("f", ["base"]), c("base")], null));
    s.refreshTree();
    await flush();
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["y", "x"]);
    expect(s.tree.focusSet).toBeNull();
    await s.loadMoreTree();
    expect([...s.tree.focusSet!].sort()).toEqual(["base", "f"]);
  });

  it("closing twice is harmless", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("b")], null, [local("main", "b")]));
    s.openTree(1, "main");
    await flush();
    expect(h.subs.size).toBe(1);
    s.closeTree();
    s.closeTree();
    expect(h.subs.size).toBe(0);
    s.openTree(1, "main");
    await flush();
    expect(h.subs.size).toBe(1);
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1);
    expect(s.tree.rows.map((r) => r.sha)).toEqual(["b"]);
  });
});

describe("scrollToRow", () => {
  it("scroll_to_row_sets_scroll_target", async () => {
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("a", ["b"]), c("b", ["r"]), c("r")], null, [local("main", "a")]));
    s.openTree(1, "main");
    await flush();
    s.scrollToRow(2);
    expect(s.tree.scrollTarget).toBe(2);
    s.scrollToRow(0);
    expect(s.tree.scrollTarget).toBe(0);
  });
});
