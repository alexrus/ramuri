import { beforeEach, describe, expect, it, vi } from "vitest";
import type { RepoInfo } from "../generated/RepoInfo";
import { narrowSelection } from "./selection-logic";

const handlers = new Map<string, (e: { payload: unknown }) => void>();
let resolveList: (v: RepoInfo[]) => void = () => {};
const calls: [string, unknown][] = [];
let terminalList: unknown = { rev: 0, lastId: 0, terminals: [] };

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, h: (e: { payload: unknown }) => void) => {
    handlers.set(name, h);
    return () => handlers.delete(name);
  }),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    calls.push([cmd, args]);
    if (cmd === "list_repos") return new Promise((r) => (resolveList = r));
    if (cmd === "list_terminals") return Promise.resolve(terminalList);
    if (cmd === "list_containers") return Promise.resolve({ rev: 0, groups: [] });
    return Promise.resolve(null);
  }),
}));

const guard = vi.hoisted(() => ({ unsaved: false, leave: vi.fn(async (_s: unknown) => false) }));
vi.mock("../files/guard", () => ({ guardLeave: guard.leave }));
vi.mock("./files.svelte", () => ({ hasUnsaved: () => guard.unsaved }));

const repo = (id: number): RepoInfo => ({ id, root: `/r${id}`, name: `r${id}`, identity: null, parent: null });

describe("selection store", () => {
  beforeEach(() => {
    handlers.clear();
    calls.length = 0;
  });

  it("repos_changed_before_list_repos_wins", async () => {
    const { selection, initSelection } = await import("./selection.svelte");
    expect(selection.loaded).toBe(false);
    const init = initSelection(null);
    await vi.waitFor(() => expect(handlers.has("repos-changed")).toBe(true));
    await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
    expect(selection.loaded).toBe(false);
    handlers.get("repos-changed")!({ payload: [repo(1), repo(2)] });
    resolveList([repo(1)]);
    await init;
    expect(selection.loaded).toBe(true);
    expect(selection.repos.map((r) => r.id)).toEqual([1, 2]);
  });

  it("select_keeps_terminal_until_terminals_changed", async () => {
    // the terminals-changed event can trail the open_terminal reply: select trusts the id
    const { selection, select } = await import("./selection.svelte");
    await select({ kind: "terminal", repoId: 1, terminalId: "t" });
    expect(selection.value).toEqual({ kind: "terminal", repoId: 1, terminalId: "t" });
    const last = calls.filter(([c]) => c === "set_selection").at(-1)!;
    expect(last[1]).toEqual({
      selection: { kind: "terminal", repoId: 1, terminalId: "t" },
      repoId: 1,
    });
  });

  it("selection_falls_back_when_terminal_closes", async () => {
    const { selection, select, initSelection } = await import("./selection.svelte");
    const { initTerminals } = await import("./terminals.svelte");
    const init = initSelection(null);
    await vi.waitFor(() => expect(handlers.has("repos-changed")).toBe(true));
    await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
    resolveList([repo(1)]);
    await init;
    await initTerminals();
    const term = (id: string) => ({
      id, repoId: 1, shellName: "zsh", foreground: null, running: false,
      exitMarker: null, createdAt: "1", dead: null, cwd: null,
    });
    handlers.get("terminals-changed")!({ payload: { rev: 1, lastId: 6, terminals: [term("5")] } });
    await select({ kind: "terminal", repoId: 1, terminalId: "5" });
    handlers.get("terminals-changed")!({ payload: { rev: 2, lastId: 6, terminals: [term("5"), term("6")] } });
    expect(selection.value).toEqual({ kind: "terminal", repoId: 1, terminalId: "5" });
    calls.length = 0;
    handlers.get("terminals-changed")!({ payload: { rev: 3, lastId: 6, terminals: [term("6")] } });
    expect(selection.value).toEqual({ kind: "repo", repoId: 1 });
    expect(calls.some(([c]) => c === "set_selection")).toBe(true);
  });

  it("select_drops_a_closed_terminal_but_trusts_one_not_listed_yet", async () => {
    const { selection, select, initSelection } = await import("./selection.svelte");
    const { initTerminals } = await import("./terminals.svelte");
    const init = initSelection(null);
    await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
    resolveList([repo(1)]);
    await init;
    await initTerminals();
    const term = (id: string) => ({
      id, repoId: 1, shellName: "zsh", foreground: null, running: false,
      exitMarker: null, createdAt: "1", dead: null, cwd: null,
    });
    handlers.get("terminals-changed")!({ payload: { rev: 50, lastId: 5, terminals: [term("4")] } });
    await select({ kind: "terminal", repoId: 1, terminalId: "5" });
    expect(selection.value).toEqual({ kind: "repo", repoId: 1 });
    await select({ kind: "terminal", repoId: 1, terminalId: "6" });
    expect(selection.value).toEqual({ kind: "terminal", repoId: 1, terminalId: "6" });
  });

  it("selection_survives_recreate", async () => {
    vi.useFakeTimers();
    try {
      const { selection, select, initSelection } = await import("./selection.svelte");
      const { initContainers } = await import("./containers.svelte");
      const init = initSelection(null);
      await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
      resolveList([repo(1)]);
      await init;
      await initContainers();
      const key = { project: "shop", service: "api", number: 1 };
      const group = (withApi: boolean) => ({
        repoId: 1, project: "shop", configFilesMissing: null, running: 0, tone: "muted",
        containers: withApi ? [{ key, display: "api", name: "shop-api-1", state: "running" }] : [],
      });
      const emit = (rev: number, withApi: boolean) =>
        handlers.get("containers-changed")!({ payload: { rev, groups: [group(withApi)] } });
      emit(1, true);
      const sel = { kind: "container", repoId: 1, key } as const;
      await select(sel);
      // recreate: the key vanishes for under 2 s, then comes back
      emit(2, false);
      expect(selection.value).toEqual(sel);
      vi.advanceTimersByTime(1500);
      emit(3, true);
      vi.advanceTimersByTime(5000);
      expect(selection.value).toEqual(sel);
      // gone for good: falls back to the group after 2 s
      emit(4, false);
      vi.advanceTimersByTime(1999);
      expect(selection.value).toEqual(sel);
      vi.advanceTimersByTime(2);
      expect(selection.value).toEqual({ kind: "composeGroup", repoId: 1, project: "shop" });
    } finally {
      vi.useRealTimers();
    }
  });

  it("terminal_selection_restored_when_terminals_load_first", async () => {
    // ⌘R with a terminal selected: App loads terminals before the selection so the id resolves.
    vi.resetModules();
    terminalList = {
      rev: 1,
      terminals: [
        {
          id: "7", repoId: 1, shellName: "zsh", foreground: null, running: false,
          exitMarker: null, createdAt: "1", dead: null, cwd: null,
        },
      ],
    };
    try {
      const { initTerminals } = await import("./terminals.svelte");
      const { selection, initSelection } = await import("./selection.svelte");
      await initTerminals();
      const last = { kind: "terminal", repoId: 1, terminalId: "7" };
      const init = initSelection(last);
      await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
      resolveList([repo(1)]);
      await init;
      expect(selection.value).toEqual(last);
      expect(calls.some(([c]) => c === "set_selection")).toBe(false);
    } finally {
      terminalList = { rev: 0, lastId: 0, terminals: [] };
    }
  });

  it("select_unknown_repo_kept_until_repos_changed", async () => {
    const { selection, select, initSelection } = await import("./selection.svelte");
    const init = initSelection(null);
    await vi.waitFor(() => expect(handlers.has("repos-changed")).toBe(true));
    await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
    resolveList([repo(1)]);
    await init;
    calls.length = 0;
    // repos-added can arrive before repos-changed: repo 99 is not in the list yet
    await select({ kind: "repo", repoId: 99 });
    expect(selection.value).toEqual({ kind: "repo", repoId: 99 });
    const last = calls.filter(([c]) => c === "set_selection").at(-1)!;
    expect(last[1]).toEqual({ selection: { kind: "repo", repoId: 99 }, repoId: 99 });
    handlers.get("repos-changed")!({ payload: [repo(1)] });
    expect(selection.value).toEqual({ kind: "none" });
  });
});

describe("unsaved files guard", () => {
  const files = { kind: "files", repoId: 1, source: 1 } as const;

  it("leaving files with nothing unsaved does not ask and sets the selection at once", async () => {
    const { selection, select } = await import("./selection.svelte");
    guard.unsaved = false;
    await select(files);
    guard.leave.mockClear();
    void select({ kind: "repo", repoId: 1 });
    expect(selection.value).toEqual({ kind: "repo", repoId: 1 });
    expect(guard.leave).not.toHaveBeenCalled();
  });

  it("leaving from the All branches modal opened over files asks; cancel keeps the modal", async () => {
    const { selection, select, openAllBranches } = await import("./selection.svelte");
    guard.unsaved = false;
    await select(files);
    guard.unsaved = true;
    guard.leave.mockResolvedValueOnce(true); // the real guard lets the modal open over Files
    await openAllBranches(1);
    guard.leave.mockClear();
    guard.leave.mockResolvedValueOnce(false);
    await select({ kind: "branch", repoId: 1, name: "main" });
    expect(guard.leave).toHaveBeenCalledWith({ kind: "branch", repoId: 1, name: "main" });
    expect(selection.value).toEqual({ kind: "allBranches", repoId: 1 });
    guard.unsaved = false;
  });

  it("a cancelled leave keeps the files selection; an allowed one moves", async () => {
    const { selection, select } = await import("./selection.svelte");
    guard.unsaved = false;
    await select(files);
    guard.unsaved = true;
    guard.leave.mockResolvedValueOnce(false);
    await select({ kind: "repo", repoId: 1 });
    expect(guard.leave).toHaveBeenCalledWith({ kind: "repo", repoId: 1 });
    expect(selection.value).toEqual(files);
    guard.leave.mockResolvedValueOnce(true);
    await select({ kind: "repo", repoId: 1 });
    expect(selection.value).toEqual({ kind: "repo", repoId: 1 });
    guard.unsaved = false;
  });
});

describe("all branches selection", () => {
  async function fresh() {
    vi.resetModules();
    calls.length = 0;
    return await import("./selection.svelte");
  }
  const branch = { kind: "branch", repoId: 1, name: "feat" } as const;

  it("open_all_branches_remembers_previous", async () => {
    const { select, openAllBranches, backdropSelection, selection } = await fresh();
    await select(branch);
    await openAllBranches(1);
    expect(selection.value).toEqual({ kind: "allBranches", repoId: 1 });
    expect(backdropSelection()).toEqual(branch);
    // opening again while open keeps the first remembered selection
    await openAllBranches(1);
    expect(backdropSelection()).toEqual(branch);
  });

  it("backdrop_drops_deleted_previous_branch", async () => {
    const { select, openAllBranches, backdropSelection } = await fresh();
    const { snapshots } = await import("./snapshots.svelte");
    await select(branch);
    await openAllBranches(1);
    snapshots.map.set(1, {
      data: { head: { kind: "branch", name: "main" }, localBranches: [{ name: "main" }] },
    } as any);
    expect(backdropSelection()).toEqual({ kind: "repo", repoId: 1 });
  });

  it("close_restores_previous", async () => {
    const { select, openAllBranches, closeAllBranches, selection } = await fresh();
    await select(branch);
    await openAllBranches(1);
    await closeAllBranches();
    expect(selection.value).toEqual(branch);
    // cleared: a second close is a no-op
    await closeAllBranches();
    expect(selection.value).toEqual(branch);
  });

  it("select_non_all_branches_clears_previous", async () => {
    const { select, openAllBranches, closeAllBranches, backdropSelection, selection } = await fresh();
    await select({ kind: "repo", repoId: 1 });
    await openAllBranches(1);
    // e.g. a successful Checkout selects the new branch directly
    await select({ kind: "branch", repoId: 1, name: "new" });
    expect(selection.value).toEqual({ kind: "branch", repoId: 1, name: "new" });
    await openAllBranches(1);
    expect(backdropSelection()).toEqual({ kind: "branch", repoId: 1, name: "new" });
    await select({ kind: "repo", repoId: 1 });
    await openAllBranches(1);
    await select({ kind: "terminal", repoId: 1, terminalId: "t" });
    await closeAllBranches();
    expect(selection.value).toEqual({ kind: "terminal", repoId: 1, terminalId: "t" });
  });

  it("startup_all_branches_closes_to_repo", async () => {
    const { initSelection, closeAllBranches, selection } = await fresh();
    const init = initSelection({ kind: "allBranches", repoId: 1 });
    await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
    resolveList([repo(1)]);
    await init;
    expect(selection.value).toEqual({ kind: "allBranches", repoId: 1 });
    await closeAllBranches();
    expect(selection.value).toEqual({ kind: "repo", repoId: 1 });
  });

  it("backdrop_is_previous_or_repo", async () => {
    const { select, openAllBranches, backdropSelection } = await fresh();
    expect(backdropSelection()).toEqual({ kind: "none" });
    await select({ kind: "terminal", repoId: 1, terminalId: "t" });
    expect(backdropSelection()).toEqual({ kind: "terminal", repoId: 1, terminalId: "t" });
    await openAllBranches(1);
    expect(backdropSelection()).toEqual({ kind: "terminal", repoId: 1, terminalId: "t" });
    // startup: no previous
    const m = await fresh();
    const init = m.initSelection({ kind: "allBranches", repoId: 2 });
    await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
    resolveList([repo(2)]);
    await init;
    expect(m.backdropSelection()).toEqual({ kind: "repo", repoId: 2 });
  });
});

describe("narrowSelection head rules", () => {
  const snapWith = (head: unknown, names: string[] = []) =>
    new Map([
      [
        1,
        {
          repoId: 1,
          data: { head, localBranches: names.map((name) => ({ name })) },
        },
      ],
    ]) as never;

  it("head_sentinel_kept_while_detached", () => {
    const sel = { kind: "branch", repoId: 1, name: "HEAD" } as const;
    expect(narrowSelection(sel, snapWith({ kind: "detached", sha: "abc" }), () => false)).toEqual(sel);
  });

  it("head_sentinel_falls_back_when_attached", () => {
    const sel = { kind: "branch", repoId: 1, name: "HEAD" } as const;
    expect(narrowSelection(sel, snapWith({ kind: "branch", name: "main" }, ["main"]), () => false)).toEqual({
      kind: "repo",
      repoId: 1,
    });
  });

  it("unborn_branch_selection_kept", () => {
    const sel = { kind: "branch", repoId: 1, name: "main" } as const;
    expect(narrowSelection(sel, snapWith({ kind: "unborn", name: "main" }), () => false)).toEqual(sel);
  });
});

describe("agent selection", () => {
  const sel = { kind: "agent", repoId: 1, sessionId: "s1" } as const;

  it("restored_agent_waits_for_first_agents_list", async () => {
    // The startup scan may still run: an agent list with rev 0 says nothing yet.
    vi.resetModules();
    handlers.clear();
    calls.length = 0;
    const { selection, initSelection } = await import("./selection.svelte");
    const { initAgents } = await import("./agents.svelte");
    await initAgents();
    const init = initSelection(sel);
    await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
    resolveList([repo(1)]);
    await init;
    expect(selection.value).toEqual(sel);
    handlers.get("agents-changed")!({ payload: { rev: 1, agents: [] } });
    expect(selection.value).toEqual({ kind: "repo", repoId: 1 });
  });

  it("restored_agent_kept_when_first_list_has_it", async () => {
    vi.resetModules();
    handlers.clear();
    calls.length = 0;
    const { selection, initSelection } = await import("./selection.svelte");
    const { initAgents } = await import("./agents.svelte");
    await initAgents();
    const init = initSelection(sel);
    await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
    resolveList([repo(1)]);
    await init;
    const a = { sessionId: "s1", repoId: 1 };
    handlers.get("agents-changed")!({ payload: { rev: 1, agents: [a] } });
    expect(selection.value).toEqual(sel);
  });

  it("parse_agent", async () => {
    const { parseSelection } = await import("./selection-logic");
    expect(parseSelection(JSON.parse(JSON.stringify(sel)))).toEqual(sel);
    expect(parseSelection({ kind: "agent", repoId: 1 })).toEqual({ kind: "none" });
  });

  it("missing_agent_falls_back_to_repo", () => {
    const none = () => false;
    const lookup = (has: boolean) => ({ hasAgent: () => has });
    expect(narrowSelection(sel, new Map(), none, undefined, [], lookup(false))).toEqual({ kind: "repo", repoId: 1 });
    expect(narrowSelection(sel, new Map(), none, undefined, [], lookup(true))).toEqual(sel);
    expect(narrowSelection(sel, new Map(), none)).toEqual(sel);
  });
});

describe("settings selection", () => {
  beforeEach(() => {
    handlers.clear();
    calls.length = 0;
  });

  it("selection_repo_id_null_for_settings", async () => {
    const { selectionRepoId } = await import("./selection-logic");
    expect(selectionRepoId({ kind: "settings" })).toBeNull();
  });

  it("resolve_keeps_settings_without_repos", async () => {
    const { resolveSelection } = await import("./selection-logic");
    const sel = { kind: "settings", section: "tools" } as const;
    expect(resolveSelection(sel, [], new Map(), () => true)).toEqual(sel);
  });

  it("parse_settings_is_none", async () => {
    const { parseSelection, NONE } = await import("./selection-logic");
    expect(parseSelection({ kind: "settings" })).toEqual(NONE);
  });

  it("open_settings_selects_settings", async () => {
    const { selection, openSettings } = await import("./selection.svelte");
    await openSettings("github");
    expect(selection.value).toEqual({ kind: "settings", section: "github" });
    const last = calls.filter(([c]) => c === "set_selection").at(-1)!;
    expect(last[1]).toEqual({ selection: { kind: "settings", section: "github" }, repoId: null });
  });

  it("settings_survives_repos_changed", async () => {
    const { selection, openSettings, initSelection } = await import("./selection.svelte");
    const init = initSelection(null);
    await vi.waitFor(() => expect(handlers.has("repos-changed")).toBe(true));
    await vi.waitFor(() => expect(calls.some(([c]) => c === "list_repos")).toBe(true));
    resolveList([repo(1)]);
    await init;
    await openSettings();
    handlers.get("repos-changed")!({ payload: [repo(2)] });
    expect(selection.value.kind).toBe("settings");
  });
});
