// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  state: { cardCollapsed: false, grouping: false, collapsedFolders: [] as string[] } as {
    cardCollapsed: boolean;
    grouping: boolean;
    collapsedFolders: string[];
  },
  terminals: [] as any[],
  data: null as any,
  sel: { kind: "none" } as any,
  status: null as any,
}));
const onDeactivate = vi.fn();
const select = vi.fn(async (_s: unknown) => {});
const patchRepoState = vi.fn(async (_id: number, _p: unknown) => {});

vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get value() {
      return h.sel;
    },
  },
  select: (s: unknown) => select(s),
}));
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: () => (h.data ? { data: h.data, status: h.status } : undefined) },
}));
vi.mock("../stores/repoStates.svelte", () => ({
  repoStates: { get: () => h.state },
  patchRepoState: (id: number, p: unknown) => patchRepoState(id, p),
}));
vi.mock("../stores/terminals.svelte", () => ({
  terminalsFor: () => h.terminals,
}));
vi.mock("../stores/jobs.svelte", () => ({ jobs: { busy: () => false } }));
vi.mock("../ipc", () => ({}));
vi.mock("../stores/github.svelte", () => ({
  branchGitHub: () => null,
}));

import RepoCard from "./RepoCard.svelte";

const lb = (name: string, t = "2026-01-01T00:00:00Z", isHead = false) => ({
  name,
  tipSha: "b".repeat(40),
  tipTime: t,
  isHead,
  upstream: null,
  mergedIntoBase: false,
});
const repo = { id: 7, root: "/r/core", name: "core", identity: null };
const cardClasses = (c: HTMLElement) => c.querySelector(".card")!.classList;

beforeEach(() => {
  h.state = { cardCollapsed: false, grouping: false, collapsedFolders: [] };
  h.terminals = [];
  h.sel = { kind: "none" };
  h.status = null;
  h.data = {
    head: { kind: "branch", name: "feat" },
    operation: { kind: "none" },
    base: { name: "main", source: { kind: "auto" } },
    localBranches: [lb("main"), lb("feat", "2026-01-02T00:00:00Z", true), lb("feature/a", "2026-01-03T00:00:00Z"), lb("feature/b", "2026-01-04T00:00:00Z")],
    remoteBranches: [],
    worktree: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0, linesAdded: 0, linesRemoved: 0, changedPaths: 0 },
    stashCount: 0,
    lastActivity: null,
  };
  vi.clearAllMocks();
});
afterEach(() => cleanup());

describe("RepoCard", () => {
  it("collapsed_card_header_and_active_only", () => {
    h.state.cardCollapsed = true;
    h.terminals = [{ id: "t1", repoId: 7, shellName: "zsh", foreground: null, running: false, exitMarker: null, createdAt: "1", dead: null, cwd: null }];
    render(RepoCard, { repo, onDeactivate });
    expect(screen.getByText("core")).toBeTruthy();
    expect(screen.getByText("feat")).toBeTruthy();
    expect(screen.queryByText("main")).toBeNull();
    expect(screen.queryByText("zsh")).toBeNull();
    expect(screen.queryByText(/In progress/)).toBeNull();
    expect(screen.queryByText("feature/a")).toBeNull();
  });

  it("exit_marker_row_red", () => {
    h.terminals = [
      { id: "t1", repoId: 7, shellName: "zsh", foreground: null, running: false, exitMarker: { label: "npm", code: 1 }, createdAt: "1", dead: null, cwd: null },
    ];
    render(RepoCard, { repo, onDeactivate });
    const el = screen.getByText("npm · exited 1");
    expect(el.classList.contains("exited")).toBe(true);
  });

  it("click_branch_selects", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByText("feature/a"));
    expect(select).toHaveBeenCalledWith({ kind: "branch", repoId: 7, name: "feature/a" });
  });

  it("folder_toggle_persists", async () => {
    h.state.grouping = true;
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByText("feature"));
    expect(patchRepoState).toHaveBeenCalledWith(7, { collapsedFolders: ["feature"] });
  });

  it("deactivate_button_calls_back", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: "Deactivate core" }));
    expect(onDeactivate).toHaveBeenCalled();
  });

  it("header_selected_for_repo_selection", () => {
    h.sel = { kind: "repo", repoId: 7 };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(container.querySelector(".card-h")!.classList.contains("selected")).toBe(true);
  });

  it("card_sel_for_any_selection_kind_in_repo", () => {
    for (const s of [
      { kind: "repo", repoId: 7 },
      { kind: "branch", repoId: 7, name: "feature/a" },
      { kind: "terminal", repoId: 7, terminalId: "t1" },
      { kind: "allBranches", repoId: 7 },
    ]) {
      h.sel = s;
      const { container } = render(RepoCard, { repo, onDeactivate });
      expect(cardClasses(container).contains("sel")).toBe(true);
      expect(cardClasses(container).contains("quiet")).toBe(false);
      expect(container.querySelector(".card-h")!.classList.contains("selected")).toBe(true);
      cleanup();
    }
  });

  it("card_quiet_when_other_repo_selected", () => {
    h.sel = { kind: "branch", repoId: 99, name: "x" };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(cardClasses(container).contains("quiet")).toBe(true);
    expect(cardClasses(container).contains("sel")).toBe(false);
    expect(container.querySelector(".card-h")!.classList.contains("selected")).toBe(false);
  });

  it("card_neutral_when_no_selection", () => {
    h.sel = { kind: "none" };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(cardClasses(container).contains("quiet")).toBe(false);
    expect(cardClasses(container).contains("sel")).toBe(false);
  });

  it("quiet_error_card_keeps_err_class", () => {
    h.sel = { kind: "repo", repoId: 99 };
    h.status = { kind: "error", errorKind: "unreadable", message: "x" };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(cardClasses(container).contains("quiet")).toBe(true);
    expect(cardClasses(container).contains("err-card")).toBe(true);
  });

  it("quiet_filter_body_excludes_fixed_overlays", async () => {
    h.sel = { kind: "repo", repoId: 99 };
    const { container } = render(RepoCard, { repo, onDeactivate });
    const body = container.querySelector(".card > .body");
    expect(body).not.toBeNull();
    await fireEvent.contextMenu(screen.getByText("feat"));
    const menu = container.querySelector(".ctx");
    expect(menu).not.toBeNull();
    expect(body!.contains(menu)).toBe(false);
  });

  it("in_progress_hidden_when_empty", () => {
    h.data.localBranches = [lb("main"), lb("feat", "2026-01-02T00:00:00Z", true)];
    render(RepoCard, { repo, onDeactivate });
    expect(screen.queryByText(/In progress/)).toBeNull();
  });
});
