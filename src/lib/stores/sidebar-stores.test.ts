import { beforeEach, describe, expect, it, vi } from "vitest";
import type { RepoActivityEntry } from "../generated/RepoActivityEntry";
import type { TerminalList } from "../generated/TerminalList";

const handlers = new Map<string, (e: { payload: unknown }) => void>();
let resolveActivity: (v: RepoActivityEntry[]) => void = () => {};
let resolveTerminals: (v: TerminalList) => void = () => {};

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, h: (e: { payload: unknown }) => void) => {
    handlers.set(name, h);
    return () => handlers.delete(name);
  }),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn((cmd: string) => {
    if (cmd === "get_activity") return new Promise((r) => (resolveActivity = r));
    if (cmd === "list_terminals") return new Promise((r) => (resolveTerminals = r));
    return Promise.resolve(null);
  }),
}));

const terminal = (id: string, repoId: number, running: boolean) => ({
  id,
  repoId,
  shellName: "zsh",
  foreground: null,
  running,
  exitMarker: null,
  createdAt: "2026-11-20T10:00:00Z",
  dead: null,
  cwd: null,
});

describe("sidebar stores", () => {
  beforeEach(() => handlers.clear());

  it("activity_store_follows_events", async () => {
    const { activity, initActivity } = await import("./activity.svelte");
    const init = initActivity();
    await vi.waitFor(() => expect(handlers.has("repo-activity")).toBe(true));
    await vi.waitFor(() => expect(resolveActivity).toBeTypeOf("function"));
    resolveActivity([{ repoId: 1, activity: { kind: "inactive" } }]);
    await init;
    expect(activity.get(1)).toEqual({ kind: "inactive" });
    handlers.get("repo-activity")!({
      payload: { repoId: 1, activity: { kind: "active", reasons: ["manual"], until: null } },
    });
    expect(activity.get(1)?.kind).toBe("active");
  });

  it("jobs_store_tracks_running", async () => {
    const { jobs, initJobs } = await import("./jobs.svelte");
    await initJobs();
    const ev = (phase: unknown) => ({
      payload: { jobId: 7, repoId: 2, kind: "fetch", auto: false, phase },
    });
    expect(jobs.busy(2)).toBe(false);
    handlers.get("git-job")!(ev({ kind: "started" }));
    expect(jobs.busy(2)).toBe(true);
    handlers.get("git-job")!(
      ev({ kind: "finished", exitCode: 0, cancelled: false }),
    );
    expect(jobs.busy(2)).toBe(false);
  });

  it("drops_stale_rev", async () => {
    const { initTerminals, terminalsFor, runningTerminals } = await import("./terminals.svelte");
    const init = initTerminals();
    await vi.waitFor(() => expect(handlers.has("terminals-changed")).toBe(true));
    await vi.waitFor(() => expect(resolveTerminals).toBeTypeOf("function"));
    handlers.get("terminals-changed")!({
      payload: { rev: 3, terminals: [terminal("a", 1, true), terminal("b", 2, false)] },
    });
    resolveTerminals({ rev: 2, lastId: 0, terminals: [] });
    await init;
    expect(terminalsFor(1).map((t) => t.id)).toEqual(["a"]);
    expect(runningTerminals(1).map((t) => t.id)).toEqual(["a"]);
    expect(runningTerminals(2)).toEqual([]);
  });

  it("terminals_for_orders_by_numeric_id", async () => {
    const { initTerminals, terminalsFor, terminalById } = await import("./terminals.svelte");
    const init = initTerminals();
    await vi.waitFor(() => expect(handlers.has("terminals-changed")).toBe(true));
    await vi.waitFor(() => expect(resolveTerminals).toBeTypeOf("function"));
    resolveTerminals({ rev: 0, lastId: 0, terminals: [] });
    await init;
    handlers.get("terminals-changed")!({
      payload: { rev: 10, terminals: [terminal("10", 5, false), terminal("9", 5, false)] },
    });
    expect(terminalsFor(5).map((t) => t.id)).toEqual(["9", "10"]);
    expect(terminalById("10")?.repoId).toBe(5);
    expect(terminalById("11")).toBeUndefined();
  });

  it("github_stub_is_empty", async () => {
    const { githubStatuses, branchGitHub, folderWorst } = await import("./github.svelte");
    expect(githubStatuses).toEqual({});
    expect(branchGitHub(1, "x")).toBeNull();
    expect(folderWorst(1, ["x"])).toBe("none");
  });
});
