// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  repos: [] as any[],
  snaps: {} as Record<number, any>,
  terminals: {} as Record<number, any[]>,
  sel: { kind: "none" } as any,
  gh: {} as Record<string, any>,
}));
const ipc = vi.hoisted(() => ({
  pruneWorktrees: vi.fn(async (_id: number) => {}),
  revealRepo: vi.fn(async (_id: number) => {}),
  openInEditor: vi.fn(async (_id: number, _p: string) => {}),
  openSettings: vi.fn(async (_s?: string) => {}),
}));
const actions = vi.hoisted(() => ({
  openTerminalFor: vi.fn(async (_id: number) => {}),
  requestCloseTerminal: vi.fn(),
}));
const select = vi.fn(async (_s: unknown) => {});

vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get value() {
      return h.sel;
    },
    get repos() {
      return h.repos;
    },
  },
  select: (s: unknown) => select(s),
}));
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: (id: number) => h.snaps[id] },
}));
vi.mock("../stores/terminals.svelte", () => ({
  terminalsFor: (id: number) => h.terminals[id] ?? [],
  runningTerminals: (id: number) => (h.terminals[id] ?? []).filter((t) => t.running && t.dead === null),
}));
vi.mock("../stores/github.svelte", () => ({
  branchGitHub: (_id: number, name: string) => h.gh[name] ?? null,
}));
vi.mock("../terminals/actions", () => actions);
vi.mock("../ipc", () => ipc);

import WorktreeSection from "./WorktreeSection.svelte";
import { removeWorktreeRequest } from "../stores/removeWorktree.svelte";

const data = (o: any = {}) => ({
  head: { kind: "branch", name: "main" },
  operation: { kind: "none" },
  base: { name: "main", source: { kind: "auto" } },
  localBranches: [],
  remoteBranches: [],
  worktree: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0, linesAdded: 0, linesRemoved: 0, changedPaths: 0 },
  stashCount: 0,
  linkedWorktrees: [],
  lastActivity: null,
  ...o,
});
const wt = (root: string, name: string, prunable = false) => ({ root, head: { kind: "branch", name }, prunable, locked: false });
const parent = { id: 1, root: "/r/shop", name: "shop", identity: null, parent: null };
const kid = (id: number, root: string) => ({ id, root, name: root.split("/").pop(), identity: null, parent: 1 });
const term = (id: string, repoId: number, label: string) => ({
  id,
  repoId,
  shellName: "zsh",
  foreground: { pid: 5, label },
  running: true,
  exitMarker: null,
  createdAt: "1",
  dead: null,
  cwd: null,
});

function setup(linked: any[], kids: any[] = []) {
  h.repos = [parent, ...kids];
  const d = data({ linkedWorktrees: linked });
  return render(WorktreeSection, { parent, data: d });
}

beforeEach(() => {
  h.repos = [];
  h.snaps = {};
  h.terminals = {};
  h.sel = { kind: "none" };
  h.gh = {};
  removeWorktreeRequest.value = null;
  vi.clearAllMocks();
});
afterEach(() => cleanup());

describe("WorktreeSection", () => {
  it("section_hidden_without_worktrees", () => {
    const { container } = setup([]);
    expect(screen.queryByText(/Worktrees/)).toBeNull();
    expect(container.textContent).toBe("");
  });

  it("header_shows_count", () => {
    setup(
      [wt("/w/a", "a"), wt("/w/b", "b"), wt("/w/c", "c")],
      [kid(2, "/w/a"), kid(3, "/w/b"), kid(4, "/w/c")],
    );
    expect(screen.getByText("Worktrees · 3")).toBeTruthy();
  });

  it("row_shows_branch_folder_and_counts", () => {
    h.snaps[2] = {
      data: data({
        head: { kind: "branch", name: "fix/login" },
        worktree: { staged: 0, unstaged: 1, untracked: 0, conflicted: 0, linesAdded: 12, linesRemoved: 3, changedPaths: 1 },
      }),
    };
    h.gh["fix/login"] = { checks: "passed" };
    setup([wt("/w/login-redirect", "fix/login")], [kid(2, "/w/login-redirect")]);
    const row = screen.getByRole("button", { name: /^fix\/login/ });
    expect(within(row).getByText("login-redirect")).toBeTruthy();
    expect(within(row).getByText("+12")).toBeTruthy();
    expect(within(row).getByText("−3")).toBeTruthy();
    expect(within(row).getByTitle("Checks passed")).toBeTruthy();
  });

  it("row_click_selects_child_branch", async () => {
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    await fireEvent.click(screen.getByRole("button", { name: /^feat\/a/ }));
    expect(select).toHaveBeenCalledWith({ kind: "branch", repoId: 2, name: "feat/a" });
  });

  it("row_selected_when_child_branch_selected", () => {
    h.sel = { kind: "branch", repoId: 2, name: "feat/a" };
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    expect(screen.getByRole("button", { name: /^feat\/a/ }).classList.contains("selected")).toBe(true);
  });

  it("hover_button_opens_terminal_in_child", async () => {
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    await fireEvent.click(screen.getByRole("button", { name: "New terminal in feat/a" }));
    expect(actions.openTerminalFor).toHaveBeenCalledWith(2);
    expect(select).not.toHaveBeenCalled();
  });

  it("child_terminals_nested_under_row", async () => {
    h.terminals[2] = [term("t1", 2, "npm test --watch")];
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    const t = screen.getByText("npm test --watch");
    expect(t).toBeTruthy();
    await fireEvent.click(t);
    expect(select).toHaveBeenCalledWith({ kind: "terminal", repoId: 2, terminalId: "t1" });
    await fireEvent.click(screen.getByRole("button", { name: "Close terminal" }));
    expect(actions.requestCloseTerminal).toHaveBeenCalledWith(h.terminals[2][0]);
  });

  it("context_menu_items", async () => {
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    await fireEvent.contextMenu(screen.getByRole("button", { name: /^feat\/a/ }));
    expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual([
      "New terminal here",
      "Reveal in Finder",
      "Open in editor",
      "Remove worktree…",
    ]);
  });

  it("separator_right_before_remove", async () => {
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    await fireEvent.contextMenu(screen.getByRole("button", { name: /^feat\/a/ }));
    const remove = screen.getByRole("menuitem", { name: "Remove worktree\u2026" });
    expect(remove.previousElementSibling?.getAttribute("role")).toBe("separator");
    expect(screen.getAllByRole("separator")).toHaveLength(1);
  });

  it("context_menu_actions", async () => {
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    const open = () => fireEvent.contextMenu(screen.getByRole("button", { name: /^feat\/a/ }));
    await open();
    await fireEvent.click(screen.getByRole("menuitem", { name: "New terminal here" }));
    expect(actions.openTerminalFor).toHaveBeenCalledWith(2);
    await open();
    await fireEvent.click(screen.getByRole("menuitem", { name: "Reveal in Finder" }));
    expect(ipc.revealRepo).toHaveBeenCalledWith(2);
    await open();
    await fireEvent.click(screen.getByRole("menuitem", { name: "Open in editor" }));
    expect(ipc.openInEditor).toHaveBeenCalledWith(2, ".");
    await open();
    await fireEvent.click(screen.getByRole("menuitem", { name: "Remove worktree…" }));
    expect(removeWorktreeRequest.value).toBe(2);
  });

  it("remove_enabled_when_worktree_idle", async () => {
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    await fireEvent.contextMenu(screen.getByRole("button", { name: /^feat\/a/ }));
    const remove = screen.getByRole("menuitem", { name: "Remove worktree…" }) as HTMLButtonElement;
    expect(remove.disabled).toBe(false);
  });

  it("remove_disabled_with_local_changes", async () => {
    h.snaps[2] = {
      data: data({
        head: { kind: "branch", name: "feat/a" },
        worktree: { staged: 0, unstaged: 1, untracked: 0, conflicted: 0, linesAdded: 1, linesRemoved: 0, changedPaths: 1 },
      }),
    };
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    await fireEvent.contextMenu(screen.getByRole("button", { name: /^feat\/a/ }));
    const remove = screen.getByRole("menuitem", { name: "Remove worktree…" }) as HTMLButtonElement;
    expect(remove.disabled).toBe(true);
    expect(remove.title).toBe("Commit or discard the changes first");
  });

  it("remove_disabled_with_running_terminal", async () => {
    h.terminals[2] = [term("t1", 2, "npm test --watch")];
    setup([wt("/w/a", "feat/a")], [kid(2, "/w/a")]);
    await fireEvent.contextMenu(screen.getByRole("button", { name: /^feat\/a/ }));
    const remove = screen.getByRole("menuitem", { name: "Remove worktree…" }) as HTMLButtonElement;
    expect(remove.disabled).toBe(true);
    expect(remove.title).toBe("A terminal is running in this worktree");
  });

  it("missing_row_only_offers_prune", async () => {
    setup([wt("/w/gone", "spike/gql", true)]);
    const row = screen.getByRole("button", { name: /^spike\/gql/ });
    expect(within(row).getByText("folder missing")).toBeTruthy();
    await fireEvent.click(row);
    expect(select).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: /New terminal in/ })).toBeNull();
    await fireEvent.contextMenu(row);
    expect(screen.getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Prune missing worktrees"]);
    await fireEvent.click(screen.getByRole("menuitem"));
    expect(ipc.pruneWorktrees).toHaveBeenCalledWith(1);
  });
});
