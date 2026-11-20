import { beforeEach, describe, expect, it, vi } from "vitest";
import type { RepoInfo } from "../generated/RepoInfo";
import { narrowSelection } from "./selection-logic";

const handlers = new Map<string, (e: { payload: unknown }) => void>();
let resolveList: (v: RepoInfo[]) => void = () => {};
const calls: [string, unknown][] = [];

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
    return Promise.resolve(null);
  }),
}));

const repo = (id: number): RepoInfo => ({ id, root: `/r${id}`, name: `r${id}`, identity: null });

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

  it("select_resolves_terminal_to_repo", async () => {
    const { selection, select } = await import("./selection.svelte");
    await select({ kind: "terminal", repoId: 1, terminalId: "t" });
    expect(selection.value).toEqual({ kind: "repo", repoId: 1 });
    const last = calls.filter(([c]) => c === "set_selection").at(-1)!;
    expect(last[1]).toEqual({ selection: { kind: "repo", repoId: 1 }, repoId: 1 });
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
    expect(narrowSelection(sel, snapWith({ kind: "detached", sha: "abc" }))).toEqual(sel);
  });

  it("head_sentinel_falls_back_when_attached", () => {
    const sel = { kind: "branch", repoId: 1, name: "HEAD" } as const;
    expect(narrowSelection(sel, snapWith({ kind: "branch", name: "main" }, ["main"]))).toEqual({
      kind: "repo",
      repoId: 1,
    });
  });

  it("unborn_branch_selection_kept", () => {
    const sel = { kind: "branch", repoId: 1, name: "main" } as const;
    expect(narrowSelection(sel, snapWith({ kind: "unborn", name: "main" }))).toEqual(sel);
  });
});
