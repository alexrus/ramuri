// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { flush } from "../terminals/testFakes";

const h = vi.hoisted(() => ({
  state: { cardCollapsed: false, grouping: false, collapsedFolders: [] as string[], collapsedComposeGroups: [] as string[], expandedComposeGroups: [] as string[], collapsedSections: [] as string[] } as {
    collapsedSections: string[];
    cardCollapsed: boolean;
    grouping: boolean;
    collapsedFolders: string[];
    collapsedComposeGroups: string[];
    expandedComposeGroups: string[];
  },
  terminals: [] as any[],
  groups: [] as any[],
  data: null as any,
  sel: { kind: "none" } as any,
  status: null as any,
  lastFetch: null as any,
  gh: {} as Record<string, any>,
  ghState: "ok" as string | null,
  ghRepo: null as any,
  repos: [] as any[],
}));
const ipc = vi.hoisted(() => ({
  fetchRepo: vi.fn(),
  pullBranch: vi.fn(),
  pushBranch: vi.fn(),
  mergeIntoActive: vi.fn(),
  getWorktreeFiles: vi.fn(),
  openGithubUrl: vi.fn(),
  createPrUrl: vi.fn(),
  pruneWorktrees: vi.fn(),
  revealRepo: vi.fn(),
  openInEditor: vi.fn(),
  containerAction: vi.fn(async (..._a: unknown[]) => {}),
  groupAction: vi.fn(async (..._a: unknown[]) => {}),
  openContainerShell: vi.fn(async (..._a: unknown[]) => "9"),
  checkBranchName: vi.fn(async (..._a: unknown[]) => ({ kind: "ok" })),
  renameBranch: vi.fn(async (..._a: unknown[]) => {}),
  addWorktree: vi.fn((..._a: unknown[]) => new Promise<string>(() => {})),
}));
const actions = vi.hoisted(() => ({
  openTerminalFor: vi.fn(async (_id: number) => {}),
  requestCloseTerminal: vi.fn(),
}));
const onDeactivate = vi.fn();
const select = vi.fn(async (_s: unknown) => {});
const patchRepoState = vi.fn(async (_id: number, _p: unknown) => {});

const openSettings = vi.hoisted(() => vi.fn(async (_s?: string) => true));
vi.mock("../stores/selection.svelte", () => ({
  openSettings: (s?: string) => openSettings(s),
  selection: {
    get value() {
      return h.sel;
    },
    get repos() {
      return h.repos;
    },
  },
  select: (s: unknown) => select(s),
  onReposChanged: () => () => {},
}));
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: () => (h.data ? { data: h.data, status: h.status } : undefined) },
}));
vi.mock("../stores/repoStates.svelte", () => ({
  repoStates: { get: () => ({ ...h.state, lastFetch: h.lastFetch }) },
  patchRepoState: (id: number, p: unknown) => patchRepoState(id, p),
}));
vi.mock("../stores/terminals.svelte", () => ({
  terminalsFor: () => h.terminals,
}));
vi.mock("../stores/containers.svelte", () => ({
  groupsFor: () => h.groups,
}));
vi.mock("../features", async (orig) => {
  const m = await orig<typeof import("../features")>();
  return { features: { ...m.features, docker: true } };
});
vi.mock("../terminals/actions", () => actions);
vi.mock("../stores/jobs.svelte", () => ({ jobs: { busy: () => false } }));
vi.mock("../ipc", () => ipc);
vi.mock("../all-branches/afterSwitch", async (orig) => ({
  ...(await orig<object>()),
  waitForBranch: async () => {},
}));
const switchSpy = vi.hoisted(() => vi.fn(async (..._a: unknown[]) => true));
vi.mock("./switchFlow", async (orig) => {
  const m = await orig<typeof import("./switchFlow")>();
  return { ...m, startSwitch: (...a: unknown[]) => switchSpy(...a) };
});
vi.mock("../stores/github.svelte", () => ({
  branchGitHub: (_id: number, name: string) => h.gh[name] ?? null,
  repoGitHubState: () => h.ghState,
  githubRepo: () => h.ghRepo,
}));

vi.mock("@tauri-apps/api/core", async () => ({ Channel: (await import("../docker/testFakes")).FakeChannel }));

import RepoCard from "./RepoCard.svelte";
import { newBranch } from "./newBranchState.svelte";
import { remoteOps } from "../remote/remoteOps.svelte";
import { actionLog, groupScope } from "../docker/dockerOps.svelte";

const lb = (name: string, t = "2026-01-01T00:00:00Z", isHead = false, upstream: any = null) => ({
  name,
  tipSha: "b".repeat(40),
  tipTime: t,
  isHead,
  upstream,
  mergedIntoBase: false,
  checkedOutIn: null,
});
const repo = { id: 7, root: "/r/core", name: "core", identity: null, parent: null };
const cardClasses = (c: HTMLElement) => c.querySelector(".card")!.classList;

beforeEach(() => {
  h.state = { cardCollapsed: false, grouping: false, collapsedFolders: [], collapsedComposeGroups: [], expandedComposeGroups: [], collapsedSections: [] };
  h.terminals = [];
  h.groups = [];
  h.repos = [];
  h.sel = { kind: "none" };
  h.status = null;
  h.lastFetch = null;
  h.gh = {};
  h.ghState = "ok";
  h.ghRepo = { owner: "o", name: "r", parent: null };
  ipc.openGithubUrl.mockReset().mockResolvedValue(undefined);
  ipc.createPrUrl.mockReset();
  h.data = {
    head: { kind: "branch", name: "feat" },
    operation: { kind: "none" },
    base: { name: "main", source: { kind: "auto" } },
    localBranches: [lb("main"), lb("feat", "2026-01-02T00:00:00Z", true), lb("feature/a", "2026-01-03T00:00:00Z"), lb("feature/b", "2026-01-04T00:00:00Z")],
    remoteBranches: [],
    worktree: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0, linesAdded: 0, linesRemoved: 0, changedPaths: 0 },
    stashCount: 0,
    linkedWorktrees: [],
    lastActivity: null,
  };
  vi.clearAllMocks();
});
afterEach(() => {
  cleanup();
  newBranch.close();
});

describe("RepoCard", () => {
  const linked = (root: string, name: string) => ({ root, head: { kind: "branch", name }, prunable: false, locked: false });

  it("base_row_double_click_switches", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.dblClick(screen.getByRole("button", { name: /^main/ }));
    expect(switchSpy).toHaveBeenCalledWith(7, "main", h.data, expect.anything());
  });

  it("base_row_double_click_ignored_when_checked_out_in_worktree", async () => {
    h.data.localBranches[0] = { ...lb("main"), checkedOutIn: "/w/base" };
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.dblClick(screen.getByRole("button", { name: /^main/ }));
    expect(switchSpy).not.toHaveBeenCalled();
  });

  it("section_hidden_when_card_collapsed", () => {
    h.state.cardCollapsed = true;
    h.data.linkedWorktrees = [linked("/w/a", "wt-branch")];
    h.repos = [repo, { id: 8, root: "/w/a", name: "a", identity: null, parent: 7 }];
    render(RepoCard, { repo, onDeactivate });
    expect(screen.queryByText(/Worktrees/)).toBeNull();
    expect(screen.queryByText("wt-branch")).toBeNull();
  });

  it("worktrees_section_between_docker_and_in_progress", () => {
    h.data.linkedWorktrees = [linked("/w/a", "wt-branch")];
    h.repos = [repo, { id: 8, root: "/w/a", name: "a", identity: null, parent: 7 }];
    h.terminals = [{ id: "t1", repoId: 7, shellName: "zsh", foreground: null, running: false, exitMarker: null, createdAt: "1", dead: null, cwd: null }];
    h.groups = [{ project: "shop", containers: [] }];
    render(RepoCard, { repo, onDeactivate });
    const order = (a: Node, b: Node) => a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING;
    const term = screen.getAllByText("zsh")[0];
    const head = screen.getByText("Worktrees · 1");
    const prog = screen.getByText(/In progress/);
    expect(order(term, head)).toBeTruthy();
    expect(order(head, prog)).toBeTruthy();
  });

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

  it("rename_follows_selection", async () => {
    h.sel = { kind: "branch", repoId: 7, name: "feature/a" };
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
    await fireEvent.input(screen.getByLabelText("New name"), { target: { value: "feature/y" } });
    const btn = screen.getByRole("button", { name: "Rename" }) as HTMLButtonElement;
    await vi.waitFor(() => expect(btn.disabled).toBe(false));
    await fireEvent.click(btn);
    await vi.waitFor(() =>
      expect(select).toHaveBeenCalledWith({ kind: "branch", repoId: 7, name: "feature/y" }),
    );
    expect(ipc.renameBranch).toHaveBeenCalledWith(7, "feature/a", "feature/y");
  });

  it("menu_shows_terminals_after_spec_6", async () => {
    const t = { id: "t1", repoId: 7, shellName: "zsh", foreground: null, running: false, exitMarker: null, createdAt: "1", dead: null, cwd: null };
    h.terminals = [t];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: "New terminal" }));
    expect(actions.openTerminalFor).toHaveBeenCalledWith(7);
    expect(screen.getByText("zsh")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Close terminal" }));
    expect(actions.requestCloseTerminal).toHaveBeenCalledWith(t);
  });

  it("running_row_has_running_class_and_title", () => {
    h.terminals = [
      { id: "t1", repoId: 7, shellName: "zsh", foreground: { pid: 1, label: "x".repeat(60) }, running: true, exitMarker: null, createdAt: "1", dead: null, cwd: null },
    ];
    const { container } = render(RepoCard, { repo, onDeactivate });
    const row = container.querySelector(".row.term")!;
    expect(row.classList.contains("running")).toBe(true);
    expect(row.getAttribute("title")).toBe("x".repeat(60));
    expect(row.textContent).toContain("x".repeat(40) + "…");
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

  it("menu_shows_all_branches_after_spec_7", async () => {
    render(RepoCard, { repo, onDeactivate });
    const row = screen.getByText("All branches").closest(".row")!;
    expect(row.classList.contains("clickable")).toBe(true);
    await fireEvent.click(row);
    expect(select).toHaveBeenCalledWith({ kind: "allBranches", repoId: 7 });
  });

  it("files_row_follows_all_branches_and_selects", async () => {
    h.sel = { kind: "files", repoId: 7, source: 7 };
    render(RepoCard, { repo, onDeactivate });
    const row = screen.getByText("Files").closest(".row")!;
    expect(row.classList.contains("selected")).toBe(true);
    expect(row.querySelector(".meta")).toBeNull();
    expect(row.previousElementSibling?.textContent).toContain("All branches");
    await fireEvent.click(row);
    expect(select).toHaveBeenCalledWith({ kind: "files", repoId: 7, source: 7 });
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
      expect(container.querySelector(".card-h")!.classList.contains("selected")).toBe(true);
      cleanup();
    }
  });

  it("other_repo_selected_card_not_sel_and_no_quiet", () => {
    h.sel = { kind: "branch", repoId: 99, name: "x" };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(cardClasses(container).contains("sel")).toBe(false);
    expect(cardClasses(container).contains("quiet")).toBe(false);
    expect(container.querySelector(".card-h")!.classList.contains("selected")).toBe(false);
  });

  it("card_neutral_when_no_selection", () => {
    h.sel = { kind: "none" };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(cardClasses(container).contains("sel")).toBe(false);
  });

  it("error_card_keeps_err_class_when_other_repo_selected", () => {
    h.sel = { kind: "repo", repoId: 99 };
    h.status = { kind: "error", errorKind: "unreadable", message: "x" };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(cardClasses(container).contains("err-card")).toBe(true);
  });

  it("header_actions_in_dom_and_focusable", () => {
    const { container } = render(RepoCard, { repo, onDeactivate });
    const b = screen.getByRole("button", { name: "Deactivate core" });
    b.focus();
    expect(document.activeElement).toBe(b);
    expect(container.querySelector(".card-h .acts")!.contains(b)).toBe(true);
  });

  it("header_class_tracks_collapsed", () => {
    h.state.cardCollapsed = false;
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(container.querySelector(".card-h")!.classList.contains("collapsed")).toBe(false);
    cleanup();
    h.state.cardCollapsed = true;
    const r2 = render(RepoCard, { repo, onDeactivate });
    expect(r2.container.querySelector(".card-h")!.classList.contains("collapsed")).toBe(true);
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

  describe("remote arrows", () => {
    const up = (ahead: number, behind: number) => ({ refName: "refs/remotes/origin/feat", ahead, behind });
    const withUpstream = (ahead: number, behind: number) => {
      h.data.localBranches = [lb("main"), lb("feat", "2026-01-02T00:00:00Z", true, up(ahead, behind))];
    };

    const pushViaMenu = async () => {
      await fireEvent.contextMenu(screen.getByText("feat"));
      await fireEvent.click(screen.getByRole("menuitem", { name: "Push" }));
    };

    it("counters_are_not_buttons", async () => {
      withUpstream(2, 3);
      render(RepoCard, { repo, onDeactivate });
      expect(screen.queryByRole("button", { name: /Push|Pull/ })).toBeNull();
      expect(screen.getByTitle("2 commits to push").textContent).toBe("↑2");
      expect(screen.getByTitle("3 commits to pull").textContent).toBe("↓3");
      await fireEvent.click(screen.getByTitle("3 commits to pull"));
      expect(ipc.pullBranch).not.toHaveBeenCalled();
    });

    it("menu_pull_calls_pull", async () => {
      withUpstream(0, 3);
      ipc.pullBranch.mockResolvedValue(undefined);
      render(RepoCard, { repo, onDeactivate });
      await fireEvent.contextMenu(screen.getByText("feat"));
      await fireEvent.click(screen.getByRole("menuitem", { name: "Pull" }));
      expect(ipc.pullBranch).toHaveBeenCalledWith(7, "feat", false);
    });

    it("menu_error_shows_toast_on_card", async () => {
      withUpstream(2, 0);
      ipc.pushBranch.mockRejectedValue({ kind: "network", message: "Could not reach origin", stderr: "x", remote: "origin" });
      render(RepoCard, { repo, onDeactivate });
      await pushViaMenu();
      expect(await screen.findByText("Could not reach origin")).toBeTruthy();
      await fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
      expect(screen.queryByText("Could not reach origin")).toBeNull();
    });

    it("menu_pull_local_changes_opens_stash_dialog", async () => {
      withUpstream(0, 1);
      ipc.pullBranch.mockRejectedValue({ kind: "localChanges", message: "local changes", stderr: "x", remote: null });
      ipc.getWorktreeFiles.mockResolvedValue({ files: [] });
      render(RepoCard, { repo, onDeactivate });
      await fireEvent.contextMenu(screen.getByText("feat"));
      await fireEvent.click(screen.getByRole("menuitem", { name: "Pull" }));
      await vi.waitFor(() => expect(remoteOps.stashDialog).toMatchObject({ repoId: 7, branch: "feat", op: "pull" }));
      remoteOps.cancelStash();
    });

    it("stale_marker_shown_when_in_sync", () => {
      withUpstream(0, 0);
      h.lastFetch = { at: "2026-11-19T10:00:00Z", ok: false, auto: true, error: null };
      const { unmount } = render(RepoCard, { repo, onDeactivate });
      expect(screen.getByTitle("Last fetch failed: values may be stale")).toBeTruthy();
      unmount();
      h.lastFetch = { at: "2026-11-19T10:05:00Z", ok: true, auto: true, error: null };
      render(RepoCard, { repo, onDeactivate });
      expect(screen.queryByTitle("Last fetch failed: values may be stale")).toBeNull();
    });

    it("toast_auto_hides_after_6s", async () => {
      withUpstream(2, 0);
      ipc.pushBranch.mockRejectedValue({ kind: "network", message: "Could not reach origin", stderr: "x", remote: "origin" });
      render(RepoCard, { repo, onDeactivate });
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      try {
        await pushViaMenu();
        await vi.advanceTimersByTimeAsync(5900);
        expect(screen.queryByText("Could not reach origin")).not.toBeNull();
        await vi.advanceTimersByTimeAsync(200);
        expect(screen.queryByText("Could not reach origin")).toBeNull();
      } finally {
        vi.useRealTimers();
      }
    });

    it("toast_rejected_offers_pull", async () => {
      withUpstream(2, 0);
      ipc.pushBranch.mockRejectedValue({ kind: "rejected", message: "Remote has new commits", stderr: "x", remote: "origin" });
      ipc.pullBranch.mockResolvedValue(undefined);
      render(RepoCard, { repo, onDeactivate });
      await pushViaMenu();
      const toast = await screen.findByRole("alert");
      expect(within(toast).getByText("Remote has new commits")).toBeTruthy();
      await fireEvent.click(within(toast).getByRole("button", { name: "Pull" }));
      expect(ipc.pullBranch).toHaveBeenCalledWith(7, "feat", false);
    });

    it("toast_network_offers_retry", async () => {
      withUpstream(2, 0);
      ipc.pushBranch.mockRejectedValue({ kind: "network", message: "Could not reach origin", stderr: "x", remote: "origin" });
      render(RepoCard, { repo, onDeactivate });
      await pushViaMenu();
      const toast = await screen.findByRole("alert");
      await fireEvent.click(within(toast).getByRole("button", { name: "Retry" }));
      expect(ipc.pushBranch).toHaveBeenCalledTimes(2);
    });

    it("toast_details_shows_stderr_and_stops_auto_hide", async () => {
      withUpstream(2, 0);
      ipc.pushBranch.mockRejectedValue({ kind: "other", message: "hook declined", stderr: "remote: hook said no", remote: "origin" });
      render(RepoCard, { repo, onDeactivate });
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      try {
        await pushViaMenu();
        const toast = await vi.waitFor(() => screen.getByRole("alert"));
        await fireEvent.click(within(toast).getByRole("button", { name: "Details" }));
        expect(screen.getByText("remote: hook said no")).toBeTruthy();
        await vi.advanceTimersByTimeAsync(10_000);
        expect(screen.queryByText("hook declined")).not.toBeNull();
      } finally {
        vi.useRealTimers();
      }
    });

    it("toast_hover_stops_auto_hide", async () => {
      withUpstream(2, 0);
      ipc.pushBranch.mockRejectedValue({ kind: "network", message: "Could not reach origin", stderr: "x", remote: "origin" });
      render(RepoCard, { repo, onDeactivate });
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      try {
        await pushViaMenu();
        const toast = await vi.waitFor(() => screen.getByRole("alert"));
        await fireEvent.mouseEnter(toast);
        await vi.advanceTimersByTimeAsync(10_000);
        expect(screen.queryByText("Could not reach origin")).not.toBeNull();
      } finally {
        vi.useRealTimers();
      }
    });

    it("toast_after_hovered_dismiss_auto_hides", async () => {
      withUpstream(2, 0);
      ipc.pushBranch.mockRejectedValue({ kind: "network", message: "Could not reach origin", stderr: "x", remote: "origin" });
      render(RepoCard, { repo, onDeactivate });
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      try {
        await pushViaMenu();
        const toast = await vi.waitFor(() => screen.getByRole("alert"));
        await fireEvent.mouseEnter(toast);
        await fireEvent.click(within(toast).getByRole("button", { name: "Dismiss" }));
        expect(screen.queryByText("Could not reach origin")).toBeNull();
        await pushViaMenu();
        await vi.waitFor(() => screen.getByRole("alert"));
        await vi.advanceTimersByTimeAsync(6100);
        expect(screen.queryByText("Could not reach origin")).toBeNull();
      } finally {
        vi.useRealTimers();
      }
    });

    it("toast_replaced_in_place_keeps_hover_hold", async () => {
      withUpstream(2, 0);
      ipc.pushBranch.mockRejectedValue({ kind: "network", message: "Could not reach origin", stderr: "x", remote: "origin" });
      render(RepoCard, { repo, onDeactivate });
      vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
      try {
        await pushViaMenu();
        const toast = await vi.waitFor(() => screen.getByRole("alert"));
        await fireEvent.mouseEnter(toast);
        // A new error replaces the old one while the toast stays mounted under the pointer.
        remoteOps.reportWorktree("card:7", 7, "feat", "Second failure");
        await vi.waitFor(() => screen.getByText("Second failure"));
        await vi.advanceTimersByTimeAsync(6100);
        expect(screen.queryByText("Second failure")).not.toBeNull();
      } finally {
        vi.useRealTimers();
      }
    });

    it("stale_marker_until_success", () => {
      withUpstream(1, 0);
      h.lastFetch = { at: "2026-11-19T10:00:00Z", ok: false, auto: true, error: null };
      const { unmount } = render(RepoCard, { repo, onDeactivate });
      expect(screen.getByTitle("Last fetch failed: values may be stale")).toBeTruthy();
      unmount();
      h.lastFetch = { at: "2026-11-19T10:05:00Z", ok: true, auto: true, error: null };
      render(RepoCard, { repo, onDeactivate });
      expect(screen.queryByTitle("Last fetch failed: values may be stale")).toBeNull();
    });
  });

  describe("card row icons", () => {
    const top = (c: HTMLElement) => within(c.querySelector(".last-good") as HTMLElement);

    it("no_checked_out_or_base_text", () => {
      render(RepoCard, { repo, onDeactivate });
      expect(screen.queryByText("checked out")).toBeNull();
      expect(screen.queryByText("base")).toBeNull();
    });

    it("base_row_house_icon", () => {
      const { container } = render(RepoCard, { repo, onDeactivate });
      const row = top(container).getByText("main").closest(".row")!;
      expect(row.querySelector('svg[data-icon="base"]')).toBeTruthy();
    });

    it("active_non_base_row_branch_icon", () => {
      const { container } = render(RepoCard, { repo, onDeactivate });
      const row = top(container).getByText("feat").closest(".row")!;
      expect(row.querySelector('svg[data-icon="branch"]')).toBeTruthy();
      expect(row.querySelector('svg[data-icon="base"]')).toBeNull();
    });

    it("active_row_icon_not_faint", () => {
      const { container } = render(RepoCard, { repo, onDeactivate });
      const ico = top(container).getByText("feat").closest(".row")!.querySelector("svg.b-ico")!;
      expect(ico.classList.contains("blue")).toBe(true);
      expect(ico.classList.contains("none")).toBe(false);
    });

    it("active_base_row_house_icon", () => {
      h.data.head = { kind: "branch", name: "main" };
      h.data.operation = { kind: "merge" };
      const { container } = render(RepoCard, { repo, onDeactivate });
      const row = top(container).getByText("main").closest(".row.active")!;
      const ico = row.querySelector('svg[data-icon="base"]')!;
      expect(ico.classList.contains("blue")).toBe(true);
      expect(ico.classList.contains("none")).toBe(false);
      expect(within(row as HTMLElement).getByText("merging")).toBeTruthy();
    });
  });
});

describe("RepoCard github", () => {
  const gh = (checks: string, extra: any = {}) => ({ pr: null, checks, merged: false, ...extra });
  const openPr = (n = 12) => ({
    number: n,
    url: `https://github.com/o/r/pull/${n}`,
    title: "t",
    state: { kind: "open" },
    isDraft: false,
    headSha: "abc",
    baseRef: "main",
  });
  const iconOf = (name: string) => screen.getByText(name).closest(".row")!.querySelector(".b-ico")!;

  it("in_progress_excludes_merged", () => {
    h.gh = { "feature/a": gh("none", { merged: true }) };
    render(RepoCard, { repo, onDeactivate });
    expect(screen.queryByText("feature/a")).toBeNull();
    expect(screen.getByText("feature/b")).toBeTruthy();
  });

  it("icon_neutral_without_pr_never_green", () => {
    h.gh = { "feature/a": gh("none") };
    render(RepoCard, { repo, onDeactivate });
    const c = iconOf("feature/a").classList;
    expect(c.contains("passed")).toBe(false);
    expect(c.contains("none")).toBe(true);
  });

  it("active_icon_blue_with_marker_states", () => {
    const { unmount } = render(RepoCard, { repo, onDeactivate });
    expect(iconOf("feat").classList.contains("blue")).toBe(true);
    expect(document.querySelector(".ci-ok, .ci-bad, .ci.yellow")).toBeNull();
    unmount();
    for (const [checks, sel] of [["passed", ".ci-ok"], ["failed", ".ci-bad"], ["running", ".ci.yellow"]] as const) {
      h.gh = { feat: gh(checks) };
      const r = render(RepoCard, { repo, onDeactivate });
      expect(iconOf("feat").classList.contains("blue")).toBe(true);
      expect(document.querySelectorAll(sel)).toHaveLength(1);
      r.unmount();
    }
  });

  it("pick_open_pr_opens_url", async () => {
    h.gh = { "feature/a": gh("none", { pr: openPr(12) }) };
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Open PR #12 on GitHub" }));
    expect(ipc.openGithubUrl).toHaveBeenCalledWith("https://github.com/o/r/pull/12");
  });

  it("pick_create_pr_opens_compare_url_and_swallows_errors", async () => {
    h.data.localBranches[2].upstream = { refName: "refs/remotes/origin/feature/a", ahead: 0, behind: 0 };
    ipc.createPrUrl.mockResolvedValue("https://github.com/o/r/compare/feature/a");
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Create PR" }));
    await vi.waitFor(() => expect(ipc.openGithubUrl).toHaveBeenCalledWith("https://github.com/o/r/compare/feature/a"));
    cleanup();
    ipc.openGithubUrl.mockClear();
    ipc.createPrUrl.mockRejectedValue({ kind: "noUpstream" });
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Create PR" }));
    await Promise.resolve();
    expect(ipc.openGithubUrl).not.toHaveBeenCalled();
  });

  it("menu_hides_create_pr_when_compare_url_unknown", async () => {
    // Not a fork and no base: the compare URL has no base branch.
    h.data.base = null;
    h.data.localBranches[2].upstream = { refName: "refs/remotes/origin/feature/a", ahead: 0, behind: 0 };
    const r = render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    expect(screen.queryByRole("menuitem", { name: "Create PR" })).toBeNull();
    r.unmount();
    // A fork targets its parent's default branch: the base is not needed.
    h.ghRepo = { owner: "me", name: "r", parent: { owner: "o", name: "r", defaultBranch: "main" } };
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    expect(screen.getByRole("menuitem", { name: "Create PR" })).toBeTruthy();
  });

  it("menu_hides_pr_items_unless_repo_state_ok", async () => {
    h.ghState = "noRemote";
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    expect(screen.queryByRole("menuitem", { name: /PR/ })).toBeNull();
  });
});

describe("RepoCard docker", () => {
  const ci = (service: string, state: string, display = service) => ({
    key: { project: "shop", service, number: 1 },
    id: service,
    name: `shop-${service}-1`,
    display,
    state,
    exitCode: null,
    health: null,
    image: "img",
    startedAt: null,
    finishedAt: null,
    firstPort: null,
  });
  const group = (project = "shop", tone = "green") => ({
    repoId: 7,
    project,
    workingDir: "/r",
    configFiles: [],
    configFilesMissing: null,
    declaredServices: [],
    notCreated: false,
    configError: null,
    containers: [ci("api", "running"), ci("db", "stopped")],
    running: 1,
    tone,
  });
  const term = { id: "t1", repoId: 7, shellName: "zsh", foreground: null, running: false, exitMarker: null, createdAt: "1", dead: null, cwd: null };
  const before = (a: Node, b: Node) => !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);

  it("renders_groups_after_terminals", () => {
    h.terminals = [term];
    h.groups = [group()];
    render(RepoCard, { repo, onDeactivate });
    const t = screen.getByText("zsh");
    const g = screen.getByText("shop");
    const all = screen.getByText("All branches");
    expect(before(t, g)).toBe(true);
    expect(before(g, all)).toBe(true);
    expect(screen.getByText("api")).toBeTruthy();
    expect(screen.getByText("db · stopped")).toBeTruthy();
  });

  it("renders_groups_without_terminals", () => {
    h.groups = [group()];
    render(RepoCard, { repo, onDeactivate });
    expect(before(screen.getByText("feat"), screen.getByText("shop"))).toBe(true);
    expect(before(screen.getByText("shop"), screen.getByText("All branches"))).toBe(true);
  });

  it("collapsed_group_hides_rows_but_keeps_tone_class", () => {
    h.state.collapsedComposeGroups = ["shop"];
    h.groups = [group("shop", "yellow")];
    const r = render(RepoCard, { repo, onDeactivate });
    expect(screen.getByText("shop")).toBeTruthy();
    expect(screen.queryByText("api")).toBeNull();
    expect(r.container.querySelector(".gico.yellow")).toBeTruthy();
  });

  it("toggle_prunes_stale_collapsed_entries", async () => {
    h.state.collapsedComposeGroups = ["gone"];
    h.groups = [group()];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: /Collapse shop/ }));
    expect(patchRepoState).toHaveBeenCalledWith(7, { collapsedComposeGroups: ["shop"], expandedComposeGroups: [] });
  });

  const notCreated = (project = "tools") => ({
    ...group(project, "grey"),
    configFiles: ["/r/core/tools/compose.yml"],
    declaredServices: ["pg", "redis"],
    notCreated: true,
    containers: [],
    running: 0,
  });

  it("not_created_group_starts_collapsed", () => {
    h.groups = [notCreated()];
    render(RepoCard, { repo, onDeactivate });
    expect(screen.getByText("not created")).toBeTruthy();
    expect(screen.queryByText("pg")).toBeNull();
  });

  it("not_created_expanded_shows_services", () => {
    h.state.expandedComposeGroups = ["tools"];
    h.groups = [notCreated()];
    render(RepoCard, { repo, onDeactivate });
    expect(screen.getByText("pg")).toBeTruthy();
    expect(screen.getByText("redis")).toBeTruthy();
  });

  it("not_created_toggle_writes_expanded_and_prunes_both", async () => {
    h.state.collapsedComposeGroups = ["tools", "gone"];
    h.state.expandedComposeGroups = ["gone2"];
    h.groups = [notCreated()];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: /Expand tools/ }));
    expect(patchRepoState).toHaveBeenCalledWith(7, { collapsedComposeGroups: ["tools"], expandedComposeGroups: ["tools"] });
  });

  it("not_created_context_menu_has_only_up_and_open", async () => {
    h.groups = [notCreated()];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("tools"));
    expect(screen.getAllByRole("menuitem").map((m) => m.textContent?.trim())).toEqual(["Up", "Open compose file"]);
  });

  it("not_created_up_runs_group_action", async () => {
    h.groups = [notCreated()];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("tools"));
    await fireEvent.click(menuitem("Up"));
    await flush();
    // The panel with the busy Up button and its output strip is shown.
    expect(select).toHaveBeenCalledWith({ kind: "composeGroup", repoId: 7, project: "tools" });
    expect(ipc.groupAction).toHaveBeenCalledWith(7, "tools", "up", expect.anything());
    expect(actionLog(groupScope(7, "tools")).shown).toBe(true);
  });

  it("not_created_open_uses_repo_relative_path", async () => {
    h.groups = [notCreated()];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("tools"));
    await fireEvent.click(menuitem("Open compose file"));
    await flush();
    expect(ipc.openInEditor).toHaveBeenCalledWith(7, "tools/compose.yml");
  });

  it("rows_have_no_action_buttons", () => {
    h.groups = [group()];
    const r = render(RepoCard, { repo, onDeactivate });
    const rows = r.container.querySelectorAll(".dk, .grp");
    expect(rows.length).toBe(3);
    const buttons = Array.from(rows).flatMap((el) => within(el as HTMLElement).queryAllByRole("button"));
    expect(buttons).toHaveLength(1);
    expect(buttons[0].classList.contains("chev")).toBe(true);
  });

  const menuitem = (name: string) => screen.getByRole("menuitem", { name });

  it("container_row_context_menu_runs_action", async () => {
    h.groups = [group()];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("api"));
    await fireEvent.click(menuitem("Stop"));
    await flush();
    expect(ipc.containerAction).toHaveBeenCalledWith(7, { project: "shop", service: "api", number: 1 }, "stop");
    expect(select).not.toHaveBeenCalled();
    expect(patchRepoState).not.toHaveBeenCalled();
  });

  it("context_menu_has_no_destructive_items", async () => {
    h.groups = [group()];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("api"));
    expect(screen.queryByRole("menuitem", { name: /Remove|Recreate|Rebuild/ })).toBeNull();
  });

  it("group_row_context_menu_runs_group_action", async () => {
    h.groups = [group()];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("shop"));
    await fireEvent.click(menuitem("Stop all"));
    await flush();
    expect(ipc.groupAction).toHaveBeenCalledWith(7, "shop", "stop");
    expect(select).not.toHaveBeenCalled();
    expect(patchRepoState).not.toHaveBeenCalled();
  });

  it("context_menu_shell_opens_terminal", async () => {
    h.groups = [group()];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("api"));
    await fireEvent.click(menuitem("Shell"));
    await flush();
    expect(ipc.openContainerShell).toHaveBeenCalledWith(7, { project: "shop", service: "api", number: 1 });
    expect(select).toHaveBeenCalledWith({ kind: "terminal", repoId: 7, terminalId: "9" });
  });

  it("context_menu_failure_selects_row", async () => {
    h.groups = [group()];
    ipc.containerAction.mockRejectedValueOnce("docker failed (exit 1): boom");
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("api"));
    await fireEvent.click(menuitem("Restart"));
    await flush();
    expect(select).toHaveBeenCalledWith({ kind: "container", repoId: 7, key: { project: "shop", service: "api", number: 1 } });
  });

  it("context_menu_failure_keeps_open_group_panel", async () => {
    // The group panel shows each container's toast; reselecting would unmount it and drop the error.
    h.sel = { kind: "composeGroup", repoId: 7, project: "shop" };
    h.groups = [group()];
    ipc.containerAction.mockRejectedValueOnce("docker failed (exit 1): boom");
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("api"));
    await fireEvent.click(menuitem("Restart"));
    await flush();
    expect(select).not.toHaveBeenCalled();
  });

  it("group_row_shows_docker_icon", () => {
    h.groups = [group()];
    const r = render(RepoCard, { repo, onDeactivate });
    expect(r.container.querySelector('.grp svg[data-icon="docker"]')).toBeTruthy();
  });

  it("collapsed_card_shows_no_groups", () => {
    h.state.cardCollapsed = true;
    h.groups = [group()];
    render(RepoCard, { repo, onDeactivate });
    expect(screen.queryByText("shop")).toBeNull();
  });
});

describe("New worktree", () => {
  const typeName = async (value: string) => {
    const input = screen.getByRole("textbox", { name: "New branch name" });
    await fireEvent.input(input, { target: { value } });
    // The field checks the name after a 150 ms debounce; Enter waits for it.
    await new Promise((r) => setTimeout(r, 200));
    return input;
  };

  it("header_button_hidden_on_unborn", () => {
    h.data.head = { kind: "unborn", name: "main" };
    render(RepoCard, { repo, onDeactivate });
    expect(screen.queryByRole("button", { name: "New worktree" })).toBeNull();
  });

  it("header_button_hidden_for_child_entry", () => {
    render(RepoCard, { repo: { ...repo, parent: 3 }, onDeactivate });
    expect(screen.queryByRole("button", { name: "New worktree" })).toBeNull();
  });

  it("header_button_before_new_terminal", () => {
    render(RepoCard, { repo, onDeactivate });
    const wt = screen.getByRole("button", { name: "New worktree" });
    expect(wt.title).toBe("New worktree");
    const term = screen.getByRole("button", { name: "New terminal" });
    expect(wt.compareDocumentPosition(term) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("header_button_opens_field_in_worktrees_area", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: "New worktree" }));
    const head = screen.getByText("Worktrees · 0");
    const input = screen.getByRole("textbox", { name: "New branch name" });
    expect(head.compareDocumentPosition(input) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect((input as HTMLInputElement).placeholder).toBe("New branch from main");
  });

  it("enter_creates_new_branch_from_base", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: "New worktree" }));
    const input = await typeName("fix/x");
    await fireEvent.keyDown(input, { key: "Enter" });
    expect(ipc.addWorktree).toHaveBeenCalledWith(7, { kind: "new", name: "fix/x", from: "main" });
    // The field closes; the header button stays disabled while git runs.
    expect(screen.queryByRole("textbox", { name: "New branch name" })).toBeNull();
    expect((screen.getByRole("button", { name: "New worktree" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("escape_closes_field", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: "New worktree" }));
    await fireEvent.keyDown(screen.getByRole("textbox", { name: "New branch name" }), { key: "Escape" });
    expect(screen.queryByRole("textbox", { name: "New branch name" })).toBeNull();
    expect(screen.queryByText(/Worktrees/)).toBeNull();
    expect(ipc.addWorktree).not.toHaveBeenCalled();
  });

  it("menu_new_branch_worktree_uses_that_branch", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "New branch from this in new worktree…" }));
    const input = await typeName("fix/y");
    expect((input as HTMLInputElement).placeholder).toBe("New branch from feature/a");
    await fireEvent.keyDown(input, { key: "Enter" });
    expect(ipc.addWorktree).toHaveBeenCalledWith(7, { kind: "new", name: "fix/y", from: "feature/a" });
  });

  it("menu_checkout_worktree_creates_existing", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Check out in new worktree" }));
    expect(ipc.addWorktree).toHaveBeenCalledWith(7, { kind: "existing", name: "feature/a" });
  });

  it("create_error_shows_card_toast", async () => {
    ipc.addWorktree.mockRejectedValueOnce("fatal: a branch named 'feature/a' already exists");
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.contextMenu(screen.getByText("feature/a"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Check out in new worktree" }));
    expect(await screen.findByText("fatal: a branch named 'feature/a' already exists")).toBeTruthy();
    remoteOps.dismiss("card:7", 7);
  });

  it("header_button_expands_collapsed_card", async () => {
    h.state.cardCollapsed = true;
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: "New worktree" }));
    expect(patchRepoState).toHaveBeenCalledWith(7, { cardCollapsed: false });
  });

  it("menu_opened_worktree_field_expands_collapsed_card", async () => {
    h.state.cardCollapsed = true;
    render(RepoCard, { repo, onDeactivate });
    // Menu hooks and All branches open the field directly, not through the header button.
    newBranch.open(7, "feat", "worktree");
    await tick();
    expect(patchRepoState).toHaveBeenCalledWith(7, { cardCollapsed: false });
  });

  it("switch_field_does_not_expand_collapsed_card", async () => {
    h.state.cardCollapsed = true;
    render(RepoCard, { repo, onDeactivate });
    newBranch.open(7, "feat");
    await tick();
    expect(patchRepoState).not.toHaveBeenCalledWith(7, { cardCollapsed: false });
  });

  it("active_row_new_branch_stays_under_active_row", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: "New branch" }));
    expect(screen.getByRole("textbox", { name: "New branch name" })).toBeTruthy();
    expect(screen.queryByText(/Worktrees/)).toBeNull();
  });
});

describe("Collapsible sections", () => {
  const linked = (root: string, name: string) => ({ root, head: { kind: "branch", name }, prunable: false, locked: false });

  it("collapsed_in_progress_hides_rows_keeps_header_and_grouping", async () => {
    h.state.collapsedSections = ["inProgress"];
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(screen.getByText("In progress · 2")).toBeTruthy();
    expect(screen.queryByText("feature/a")).toBeNull();
    expect(container.querySelector(".sub-h .f-mark")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Group by prefix" }));
    expect(patchRepoState).toHaveBeenCalledWith(7, { grouping: true });
  });

  it("collapsed_in_progress_dot_red_beats_amber", () => {
    h.state.collapsedSections = ["inProgress"];
    h.gh = { "feature/a": { checks: "running" }, "feature/b": { checks: "failed" } };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(container.querySelector(".sub-h .f-mark.failed")).not.toBeNull();
  });

  it("collapsed_in_progress_dot_has_accessible_name", () => {
    h.state.collapsedSections = ["inProgress"];
    h.gh = { "feature/b": { checks: "failed" } };
    render(RepoCard, { repo, onDeactivate });
    expect(screen.getByRole("img", { name: "A branch has failing checks" })).toBeTruthy();
  });

  it("collapsed_in_progress_dot_amber_when_running", () => {
    h.state.collapsedSections = ["inProgress"];
    h.gh = { "feature/a": { checks: "running" }, "feature/b": { checks: "passed" } };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(container.querySelector(".sub-h .f-mark.running")).not.toBeNull();
  });

  it("collapsed_in_progress_no_dot_when_all_passed", () => {
    h.state.collapsedSections = ["inProgress"];
    h.gh = { "feature/a": { checks: "passed" }, "feature/b": { checks: "passed" } };
    const { container } = render(RepoCard, { repo, onDeactivate });
    expect(container.querySelector(".sub-h .f-mark")).toBeNull();
  });

  it("chevron_collapses_section_and_persists", async () => {
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: "Collapse In progress" }));
    expect(patchRepoState).toHaveBeenCalledWith(7, { collapsedSections: ["inProgress"] });
  });

  it("chevron_expands_only_that_section", async () => {
    h.state.collapsedSections = ["agents", "worktrees"];
    h.data.linkedWorktrees = [linked("/w/a", "wt-branch")];
    h.repos = [repo, { id: 8, root: "/w/a", name: "a", identity: null, parent: 7 }];
    render(RepoCard, { repo, onDeactivate });
    await fireEvent.click(screen.getByRole("button", { name: "Expand Worktrees" }));
    expect(patchRepoState).toHaveBeenCalledWith(7, { collapsedSections: ["agents"] });
  });

  it("worktree_field_expands_collapsed_worktrees_section", async () => {
    h.state.collapsedSections = ["worktrees"];
    render(RepoCard, { repo, onDeactivate });
    newBranch.open(7, "feat", "worktree");
    await tick();
    expect(patchRepoState).toHaveBeenCalledWith(7, { collapsedSections: [] });
  });
});
