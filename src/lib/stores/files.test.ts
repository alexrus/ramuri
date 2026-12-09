import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
  snaps: new Map<number, any>(),
  subs: new Set<() => void>(),
  disk: new Map<string, { text: string; stamp: string }>(),
  version: 1,
}));
const ipc = vi.hoisted(() => ({
  getFileListing: vi.fn(),
  getWorktreeFiles: vi.fn(),
  getFileView: vi.fn(),
  getLastCommitForPath: vi.fn(),
  writeFile: vi.fn(),
  setUnsavedEdits: vi.fn(async () => {}),
}));
vi.mock("../ipc", () => ipc);
vi.mock("./snapshots.svelte", () => ({
  snapshots: { map: h.snaps, get: (id: number) => h.snaps.get(id) },
  onSnapshotsChanged: (fn: () => void) => {
    h.subs.add(fn);
    return () => h.subs.delete(fn);
  },
}));

type Store = typeof import("./files.svelte");
let s: Store;

const flush = () => new Promise((r) => setTimeout(r, 0));
const deferred = <T>() => {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
};
const viewOf = (path: string) => {
  const f = h.disk.get(path);
  return f
    ? { version: h.version, content: { kind: "text", text: f.text }, stamp: f.stamp, marks: [] }
    : { version: h.version, content: { kind: "missing" }, stamp: null, marks: [] };
};
const commitOf = (subject: string) => ({ sha: "abc1234", subject, author: "me", time: "2026-12-01T00:00:00Z" });
const bump = () => {
  h.version++;
  h.snaps.set(2, { repoId: 2, version: h.version });
  h.subs.forEach((fn) => fn());
};

beforeEach(async () => {
  vi.resetModules();
  vi.clearAllMocks();
  h.snaps.clear();
  h.subs.clear();
  h.disk.clear();
  h.version = 1;
  h.snaps.set(2, { repoId: 2, version: 1 });
  for (const p of ["a.ts", "b.ts", "c.ts", "d.ts"]) h.disk.set(p, { text: `${p}\n`, stamp: `${p}@1` });
  ipc.getFileListing.mockImplementation(async () => ({ version: h.version, paths: [...h.disk.keys()] }));
  ipc.getWorktreeFiles.mockImplementation(async () => ({ version: h.version, files: [] }));
  ipc.getFileView.mockImplementation(async (_r: number, p: string) => viewOf(p));
  ipc.getLastCommitForPath.mockImplementation(async (_r: number, p: string) => commitOf(p));
  ipc.writeFile.mockImplementation(async (_r: number, p: string, text: string, stamp: string) => {
    const f = h.disk.get(p);
    if (!f || f.stamp !== stamp) return { kind: "conflict", stamp: f?.stamp ?? null };
    const next = `${p}@${Number(stamp.split("@")[1]) + 1}`;
    h.disk.set(p, { text, stamp: next });
    return { kind: "saved", stamp: next };
  });
  s = await import("./files.svelte");
  s.openFiles(1, 2);
  await flush();
});

const text = () => {
  const c = s.filesView.view?.content;
  return c?.kind === "text" ? c.text : null;
};

describe("files store", () => {
  it("first unsaved sync tells the backend false (a reload may have left it true)", async () => {
    expect(ipc.setUnsavedEdits).toHaveBeenCalledWith(false);
  });

  it("dirtyAll lists dirty paths of every (repo, source)", async () => {
    s.openPreview("a.ts");
    await flush();
    s.edit("a.ts", "x");
    s.openFiles(1, 3);
    await flush();
    s.openPreview("b.ts");
    await flush();
    s.edit("b.ts", "y");
    expect(s.dirtyAll()).toEqual([
      { source: 2, path: "a.ts" },
      { source: 3, path: "b.ts" },
    ]);
  });

  it("loads the listing of the source", () => {
    expect(ipc.getFileListing).toHaveBeenCalledWith(2);
    expect(s.filesView.paths).toEqual(["a.ts", "b.ts", "c.ts", "d.ts"]);
    expect(s.filesView.loading).toBe(false);
  });

  it("next openPreview replaces the preview; a dirty preview is pinned instead", async () => {
    s.openPreview("a.ts");
    await flush();
    expect(text()).toBe("a.ts\n");
    s.openPreview("b.ts");
    await flush();
    expect(s.filesView.tabs).toEqual([]);
    expect(s.filesView.preview).toBe("b.ts");
    s.edit("b.ts", "changed");
    s.openPreview("c.ts");
    await flush();
    expect(s.filesView.tabs).toEqual(["b.ts"]);
    expect(s.filesView.preview).toBe("c.ts");
    expect(s.filesView.active).toBe("c.ts");
    expect(s.buffer("b.ts")).toBe("changed");
  });

  it("closeTab activates the right neighbour, else the left one, else null", async () => {
    for (const p of ["a.ts", "b.ts", "c.ts"]) s.pin(p);
    s.activate("b.ts");
    s.closeTab("b.ts");
    expect(s.filesView.tabs).toEqual(["a.ts", "c.ts"]);
    expect(s.filesView.active).toBe("c.ts");
    s.closeTab("c.ts");
    expect(s.filesView.active).toBe("a.ts");
    s.closeTab("a.ts");
    expect(s.filesView.active).toBeNull();
  });

  it("keeps state per (repo, source) across close and open", async () => {
    s.pin("a.ts");
    s.toggleFolder("src");
    await flush();
    s.edit("a.ts", "mine");
    s.closeFiles();
    s.openFiles(1, 3);
    expect(s.filesView.tabs).toEqual([]);
    expect(s.filesView.expanded.size).toBe(0);
    s.closeFiles();
    s.openFiles(1, 2);
    expect(s.filesView.tabs).toEqual(["a.ts"]);
    expect(s.filesView.expanded.has("src")).toBe(true);
    expect(s.buffer("a.ts")).toBe("mine");
  });

  it("edit back to the loaded text is clean", async () => {
    s.pin("a.ts");
    await flush();
    s.edit("a.ts", "x");
    expect(s.filesView.dirtyPaths.has("a.ts")).toBe(true);
    expect(s.hasUnsaved()).toBe(true);
    s.edit("a.ts", "a.ts\n");
    expect(s.buffer("a.ts")).toBeNull();
    expect(s.hasUnsaved()).toBe(false);
  });

  it("save Saved clears dirty and adopts the stamp", async () => {
    s.pin("a.ts");
    await flush();
    s.edit("a.ts", "one");
    expect(await s.save("a.ts")).toBe("saved");
    expect(ipc.writeFile).toHaveBeenLastCalledWith(2, "a.ts", "one", "a.ts@1");
    expect(s.buffer("a.ts")).toBeNull();
    s.edit("a.ts", "two");
    expect(await s.save("a.ts")).toBe("saved");
    expect(ipc.writeFile).toHaveBeenLastCalledWith(2, "a.ts", "two", "a.ts@2");
  });

  it("a second save while one is in flight waits and sends the new stamp", async () => {
    s.pin("a.ts");
    await flush();
    const gate = deferred<void>();
    const real = ipc.writeFile.getMockImplementation()!;
    ipc.writeFile.mockImplementationOnce(async (...a: any[]) => {
      await gate.promise;
      return real(...a);
    });
    s.edit("a.ts", "one");
    const first = s.save("a.ts");
    s.edit("a.ts", "two");
    const second = s.save("a.ts");
    gate.resolve();
    expect(await first).toBe("saved");
    expect(await second).toBe("saved");
    expect(ipc.writeFile).toHaveBeenNthCalledWith(1, 2, "a.ts", "one", "a.ts@1");
    expect(ipc.writeFile).toHaveBeenNthCalledWith(2, 2, "a.ts", "two", "a.ts@2");
    expect(s.filesView.conflict).toBe(false);
    expect(s.buffer("a.ts")).toBeNull();

    // same text twice: the second call finds the buffer clean and writes nothing
    s.edit("a.ts", "three");
    const [x, y] = await Promise.all([s.save("a.ts"), s.save("a.ts")]);
    expect([x, y]).toEqual(["saved", "saved"]);
    expect(ipc.writeFile).toHaveBeenCalledTimes(3);
    expect(s.filesView.conflict).toBe(false);
  });

  it("agent rewrites the file before the refresh: save conflicts and keeps the buffer", async () => {
    s.pin("a.ts");
    await flush();
    s.edit("a.ts", "mine");
    h.disk.set("a.ts", { text: "agent", stamp: "a.ts@9" });
    expect(await s.save("a.ts")).toBe("conflict");
    expect(ipc.writeFile).toHaveBeenLastCalledWith(2, "a.ts", "mine", "a.ts@1");
    expect(h.disk.get("a.ts")!.text).toBe("agent");
    expect(s.filesView.conflict).toBe(true);
    expect(s.buffer("a.ts")).toBe("mine");
    // the refresh landing later keeps the buffer and the banner
    bump();
    await flush();
    expect(s.buffer("a.ts")).toBe("mine");
    expect(s.filesView.conflict).toBe(true);
  });

  it("version bump with a changed stamp reloads a clean tab and flags a dirty one", async () => {
    s.pin("a.ts");
    s.pin("b.ts");
    await flush();
    s.edit("b.ts", "mine");
    s.activate("a.ts");
    await flush();
    h.disk.set("a.ts", { text: "agent a", stamp: "a.ts@5" });
    h.disk.set("b.ts", { text: "agent b", stamp: "b.ts@5" });
    bump();
    await flush();
    expect(text()).toBe("agent a");
    expect(s.filesView.conflict).toBe(false);
    s.activate("b.ts");
    await flush();
    expect(s.filesView.conflict).toBe(true);
    expect(s.buffer("b.ts")).toBe("mine");
  });

  it("keepMine then save sends the new stamp; reload drops the buffer", async () => {
    s.pin("a.ts");
    await flush();
    s.edit("a.ts", "mine");
    h.disk.set("a.ts", { text: "agent", stamp: "a.ts@9" });
    await s.save("a.ts");
    s.keepMine("a.ts");
    expect(s.filesView.conflict).toBe(false);
    expect(await s.save("a.ts")).toBe("saved");
    expect(ipc.writeFile).toHaveBeenLastCalledWith(2, "a.ts", "mine", "a.ts@9");
    expect(h.disk.get("a.ts")!.text).toBe("mine");

    s.edit("a.ts", "again");
    h.disk.set("a.ts", { text: "agent2", stamp: "a.ts@20" });
    await s.save("a.ts");
    s.reload("a.ts");
    await flush();
    expect(s.buffer("a.ts")).toBeNull();
    expect(s.filesView.conflict).toBe(false);
    expect(text()).toBe("agent2");
  });

  it("drops a deleted clean tab on refresh but keeps a dirty one", async () => {
    s.pin("a.ts");
    s.pin("b.ts");
    await flush();
    s.edit("b.ts", "mine");
    h.disk.delete("a.ts");
    h.disk.delete("b.ts");
    bump();
    await flush();
    expect(s.filesView.tabs).toEqual(["b.ts"]);
    expect(s.buffer("b.ts")).toBe("mine");
  });

  it("ignores a stale listing response", async () => {
    const slow = deferred<any>();
    ipc.getFileListing.mockReturnValueOnce(slow.promise);
    bump();
    h.disk.set("e.ts", { text: "", stamp: "e@1" });
    bump();
    await flush();
    expect(s.filesView.paths).toContain("e.ts");
    slow.resolve({ version: 2, paths: ["old.ts"] });
    await flush();
    expect(s.filesView.paths).toContain("e.ts");
  });

  it("saveAll saves every dirty buffer; discardAll drops them", async () => {
    s.pin("a.ts");
    s.pin("b.ts");
    await flush();
    s.edit("a.ts", "A");
    s.edit("b.ts", "B");
    expect(await s.saveAll()).toBe(true);
    expect(s.hasUnsaved()).toBe(false);
    expect(h.disk.get("b.ts")!.text).toBe("B");
    s.edit("a.ts", "A2");
    s.discardAll();
    expect(s.hasUnsaved()).toBe(false);
  });

  it("prune shows the new active tab and loads its view", async () => {
    ipc.getFileView.mockRejectedValueOnce(new Error("boom"));
    s.pin("a.ts");
    await flush();
    s.pin("b.ts");
    await flush();
    expect(s.filesView.error).toBeNull();
    h.disk.delete("b.ts");
    bump();
    await flush();
    expect(s.filesView.active).toBe("a.ts");
    expect(text()).toBe("a.ts\n");
    expect(s.filesView.loading).toBe(false);
  });

  it("last commit comes after the view without blocking it", async () => {
    const slow = deferred<any>();
    ipc.getLastCommitForPath.mockReturnValueOnce(slow.promise);
    s.pin("a.ts");
    await flush();
    expect(text()).toBe("a.ts\n");
    expect(s.filesView.lastCommit).toBeNull();
    slow.resolve(commitOf("a"));
    await flush();
    expect(s.filesView.lastCommit?.subject).toBe("a");
  });

  it("last commit is fetched again only for a new path, a new stamp or after a save", async () => {
    s.pin("a.ts");
    await flush();
    expect(ipc.getLastCommitForPath).toHaveBeenCalledTimes(1);
    expect(ipc.getLastCommitForPath).toHaveBeenLastCalledWith(2, "a.ts");
    bump();
    await flush();
    expect(ipc.getLastCommitForPath).toHaveBeenCalledTimes(1);
    s.pin("b.ts");
    await flush();
    expect(ipc.getLastCommitForPath).toHaveBeenCalledTimes(2);
    expect(s.filesView.lastCommit?.subject).toBe("b.ts");
    h.disk.set("b.ts", { text: "agent", stamp: "b.ts@7" });
    bump();
    await flush();
    expect(ipc.getLastCommitForPath).toHaveBeenCalledTimes(3);
    s.edit("b.ts", "mine");
    expect(await s.save("b.ts")).toBe("saved");
    await flush();
    expect(ipc.getLastCommitForPath).toHaveBeenCalledTimes(4);
  });

  it("drops a stale last commit response", async () => {
    const slow = deferred<any>();
    ipc.getLastCommitForPath.mockReturnValueOnce(slow.promise);
    s.pin("a.ts");
    await flush();
    h.disk.set("a.ts", { text: "agent", stamp: "a.ts@5" });
    ipc.getLastCommitForPath.mockResolvedValueOnce(commitOf("new"));
    bump();
    await flush();
    expect(s.filesView.lastCommit?.subject).toBe("new");
    slow.resolve(commitOf("old"));
    await flush();
    expect(s.filesView.lastCommit?.subject).toBe("new");
  });
});
