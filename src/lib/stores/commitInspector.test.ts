import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({ settings: null as any }));
const ipc = vi.hoisted(() => ({
  getCommit: vi.fn(),
  getCommitFileDiff: vi.fn(),
}));
vi.mock("../ipc", () => ipc);
vi.mock("./settings.svelte", () => ({
  settings: {
    get value() {
      return h.settings;
    },
  },
  onSettingsChanged: () => () => {},
}));

import { CommitInspector } from "./commitInspector.svelte";

/** Files are `[path, group]`. */
const info = (sha: string, files: [string, number][]): any => ({
  sha, parents: [], authorName: "Alex", authorEmail: "a@x", authorTime: 1_700_000_000,
  committerTime: 1_700_000_000, subject: "s", body: "",
  files: files.map(([path, group]) => ({ path, origPath: null, status: "M", added: 1, removed: 0, binary: false, group })),
});
const diffOf = (path: string): any => ({
  oldPath: path, newPath: path, status: "M", binary: false, binarySize: null, submodule: null,
  modeChange: null, hunks: [], lineCount: 0, tooLarge: false,
});
const deferred = <T>() => {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
};
const flush = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  vi.clearAllMocks();
  h.settings = null;
  ipc.getCommitFileDiff.mockImplementation(async (_r: number, _s: string, path: string) => diffOf(path));
});

describe("CommitInspector", () => {
  it("select loads info and the first file of the first expanded group", async () => {
    // "Unit tests" has 2 files > threshold 1: collapsed; "Source" has 1: expanded.
    h.settings = { fileGroups: ["Unit tests", "Source"].map((name) => ({ name, patterns: [] })), fileGroupsCollapseThreshold: 1 };
    ipc.getCommit.mockResolvedValue(info("c1", [["a.test.ts", 0], ["b.test.ts", 0], ["main.ts", 1]]));
    const insp = new CommitInspector(() => ({ repoId: 1, key: "1:feat" }));
    await insp.select("c1");
    await flush();
    expect(ipc.getCommit).toHaveBeenCalledWith(1, "c1");
    expect(insp.selectedCommit).toBe("c1");
    expect(insp.info?.sha).toBe("c1");
    expect(insp.groups().map((g) => [g.name, g.collapsed])).toEqual([
      ["Unit tests", true],
      ["Source", false],
    ]);
    expect(insp.selectedFile).toBe("main.ts");
    expect(ipc.getCommitFileDiff).toHaveBeenCalledWith(1, "c1", "main.ts", null, false);
    expect(insp.diff?.newPath).toBe("main.ts");
    expect(insp.loadingDiff).toBe(false);
  });

  it("result after scope key change is dropped", async () => {
    const d = deferred<any>();
    ipc.getCommit.mockReturnValue(d.promise);
    let key = "1:feat";
    const insp = new CommitInspector(() => ({ repoId: 1, key }));
    const p = insp.select("c1");
    key = "1:other";
    d.resolve(info("c1", [["main.ts", 0]]));
    await p;
    await flush();
    expect(insp.info).toBeNull();
    expect(insp.selectedFile).toBeNull();
    expect(ipc.getCommitFileDiff).not.toHaveBeenCalled();
  });

  it("resume reloads details dropped by invalidate", async () => {
    const d = deferred<any>();
    ipc.getCommit.mockReturnValueOnce(d.promise).mockResolvedValueOnce(info("c1", [["main.ts", 0]]));
    const insp = new CommitInspector(() => ({ repoId: 1, key: "1:feat" }));
    const p = insp.select("c1");
    insp.invalidate();
    d.resolve(info("c1", [["main.ts", 0]]));
    await p;
    expect(insp.info).toBeNull();
    insp.resume();
    await flush();
    expect(ipc.getCommit).toHaveBeenCalledTimes(2);
    expect(insp.selectedCommit).toBe("c1");
    expect(insp.info?.sha).toBe("c1");
    expect(insp.diff?.newPath).toBe("main.ts");
    expect(insp.loadingDiff).toBe(false);
  });

  it("diff dropped by invalidate does not stay loading; resume reloads it", async () => {
    ipc.getCommit.mockResolvedValue(info("c1", [["main.ts", 0]]));
    const d = deferred<any>();
    ipc.getCommitFileDiff.mockReturnValueOnce(d.promise);
    const insp = new CommitInspector(() => ({ repoId: 1, key: "1:feat" }));
    await insp.select("c1");
    expect(insp.loadingDiff).toBe(true);
    insp.invalidate();
    d.resolve(diffOf("main.ts"));
    await flush();
    expect(insp.diff).toBeNull();
    expect(insp.loadingDiff).toBe(false);
    insp.resume();
    await flush();
    expect(ipc.getCommitFileDiff).toHaveBeenCalledTimes(2);
    expect(insp.diff?.newPath).toBe("main.ts");
    expect(insp.loadingDiff).toBe(false);
  });

  it("diff dropped after a key change does not stay loading; resume reloads it", async () => {
    ipc.getCommit.mockResolvedValue(info("c1", [["main.ts", 0]]));
    const d = deferred<any>();
    ipc.getCommitFileDiff.mockReturnValueOnce(d.promise);
    let key = "1:feat";
    const insp = new CommitInspector(() => ({ repoId: 1, key }));
    await insp.select("c1");
    key = "1:other";
    d.resolve(diffOf("main.ts"));
    await flush();
    expect(insp.diff).toBeNull();
    expect(insp.loadingDiff).toBe(false);
    insp.resume();
    await flush();
    expect(insp.diff?.newPath).toBe("main.ts");
  });

  it("resume does nothing when details and diff are shown", async () => {
    ipc.getCommit.mockResolvedValue(info("c1", [["main.ts", 0]]));
    const insp = new CommitInspector(() => ({ repoId: 1, key: "1:feat" }));
    await insp.select("c1");
    await flush();
    insp.resume();
    await flush();
    expect(ipc.getCommit).toHaveBeenCalledTimes(1);
    expect(ipc.getCommitFileDiff).toHaveBeenCalledTimes(1);
  });

  it("two inspectors keep separate selections", async () => {
    ipc.getCommit.mockImplementation(async (_r: number, sha: string) => info(sha, [[`${sha}.ts`, 0]]));
    const a = new CommitInspector(() => ({ repoId: 1, key: "1:a" }));
    const b = new CommitInspector(() => ({ repoId: 1, key: "1:b" }));
    await a.select("c1");
    await b.select("c2");
    await flush();
    expect(a.selectedCommit).toBe("c1");
    expect(a.info?.sha).toBe("c1");
    expect(a.selectedFile).toBe("c1.ts");
    expect(b.selectedCommit).toBe("c2");
    expect(b.info?.sha).toBe("c2");
    expect(b.selectedFile).toBe("c2.ts");
    a.close();
    expect(a.selectedCommit).toBeNull();
    expect(b.selectedCommit).toBe("c2");
    expect(b.diff?.newPath).toBe("c2.ts");
  });
});
