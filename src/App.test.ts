// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  sel: { kind: "none" } as any,
  backdrop: null as any,
  repos: [{ id: 1, root: "/r", name: "r", identity: null, parent: null }] as any[],
  listeners: {} as Record<string, (p: unknown) => void>,
  openSettings: vi.fn(async (_s?: string) => true),
}));

// A stub Svelte component that renders a marker element (keeps the real children out of the test).
const stub = vi.hoisted(() => (testid: string, text?: (props: any) => string) => (anchor: Comment, props: any) => {
  const el = document.createElement("div");
  el.dataset.testid = testid;
  el.textContent = text ? text(props) : "";
  anchor.before(el);
});

vi.mock("./lib/sidebar/Sidebar.svelte", () => ({ default: stub("sidebar") }));
vi.mock("./lib/remote/BranchPanel.svelte", () => ({ default: stub("branch-panel") }));
vi.mock("./lib/remote/StashChangesDialog.svelte", () => ({ default: stub("stash-dialog") }));
vi.mock("./lib/terminals/TerminalPanel.svelte", () => ({ default: stub("terminal-panel") }));
vi.mock("./lib/terminals/CloseTerminalDialog.svelte", () => ({ default: stub("close-dialog") }));
vi.mock("./lib/terminals/QuitDialog.svelte", () => ({ default: stub("quit-dialog") }));
vi.mock("./lib/repo-details/RepoDetails.svelte", () => ({
  default: stub("repo-details", (p) => String(p.repoId)),
}));
vi.mock("./settings/SettingsApp.svelte", () => ({
  default: stub("settings-app", (p) => String(p.request.section)),
}));
vi.mock("./lib/all-branches/AllBranchesModal.svelte", () => ({
  default: stub("all-branches-modal", (p) => String(p.repoId)),
}));
vi.mock("./lib/ipc", () => ({
  on: async (name: string, cb: (p: unknown) => void) => {
    h.listeners[name] = cb;
    return () => {};
  },
  getFatal: async () => null,
}));
const files = vi.hoisted(() => ({ initUnsavedSync: vi.fn() }));
vi.mock("./lib/stores/files.svelte", () => files);
vi.mock("./lib/terminals/actions", () => ({ onMenuClose: vi.fn(), onMenuNewTerminal: vi.fn() }));
vi.mock("./lib/terminals/xtermPool", () => ({
  disposeTerminalPool: vi.fn(),
  initTerminalPool: vi.fn(),
  realXterm: {},
}));
vi.mock("./lib/terminals/quitRequest.svelte", () => ({ quitRequest: { open: vi.fn() } }));
vi.mock("./lib/remote/remoteOps.svelte", () => ({ remoteOps: { stashDialog: null } }));
vi.mock("./lib/stores/settings.svelte", () => ({
  initSettings: async () => {},
  settings: { value: null },
}));
vi.mock("./lib/stores/snapshots.svelte", () => ({ initSnapshots: async () => {}, snapshots: { get: () => undefined } }));
vi.mock("./lib/stores/activity.svelte", () => ({ initActivity: async () => {}, activity: { get: () => undefined } }));
vi.mock("./lib/stores/github.svelte", () => ({ initGitHub: async () => {} }));
vi.mock("./lib/stores/repoStates.svelte", () => ({ initRepoStates: async () => {} }));
vi.mock("./lib/stores/jobs.svelte", () => ({ initJobs: async () => {} }));
vi.mock("./lib/stores/terminals.svelte", () => ({ initTerminals: async () => {} }));
vi.mock("./lib/stores/containers.svelte", () => ({ initContainers: async () => {} }));
const refreshHooksStatus = vi.hoisted(() => vi.fn(async () => {}));
vi.mock("./lib/stores/agents.svelte", () => ({ initAgents: async () => {}, refreshHooksStatus }));
vi.mock("./lib/agents/dockBadge.svelte", () => ({ startDockBadge: () => () => {} }));
vi.mock("./lib/stores/selection.svelte", () => ({
  initSelection: async () => {},
  selection: {
    get value() {
      return h.sel;
    },
    get repos() {
      return h.repos;
    },
    get loaded() {
      return true;
    },
  },
  backdropSelection: () => h.backdrop ?? h.sel,
  openSettings: (s?: string) => h.openSettings(s),
}));

import App from "./App.svelte";

beforeEach(() => {
  h.sel = { kind: "none" };
  h.backdrop = null;
  h.repos = [{ id: 1, root: "/r", name: "r", identity: null, parent: null }];
});
afterEach(() => cleanup());

describe("App", () => {
  it("repo_selection_renders_repo_details", () => {
    h.sel = { kind: "repo", repoId: 1 };
    render(App);
    expect(screen.getByTestId("repo-details").textContent).toBe("1");
    expect(screen.queryByTestId("all-branches-modal")).toBeNull();
  });

  it("all_branches_selection_renders_modal_over_previous_panel", () => {
    h.sel = { kind: "allBranches", repoId: 1 };
    h.backdrop = { kind: "branch", repoId: 1, name: "feat" };
    render(App);
    expect(screen.getByTestId("branch-panel")).toBeTruthy();
    expect(screen.getByTestId("all-branches-modal").textContent).toBe("1");
    expect(screen.queryByTestId("repo-details")).toBeNull();
  });

  it("all_branches_on_startup_restore_shows_repo_details_behind", () => {
    h.sel = { kind: "allBranches", repoId: 1 };
    h.backdrop = { kind: "repo", repoId: 1 };
    render(App);
    expect(screen.getByTestId("repo-details")).toBeTruthy();
    expect(screen.getByTestId("all-branches-modal")).toBeTruthy();
  });

  it("settings_selection_renders_settings", () => {
    h.sel = { kind: "settings", section: "github" };
    render(App);
    expect(screen.getByTestId("settings-app").textContent).toBe("github");
  });

  it("settings_renders_with_no_repos", () => {
    h.sel = { kind: "settings" };
    h.repos = [];
    render(App);
    expect(screen.getByTestId("settings-app")).toBeTruthy();
  });

  it("menu_open_settings_selects_settings", async () => {
    render(App);
    await vi.waitFor(() => expect(h.listeners["menu-open-settings"]).toBeTruthy());

    h.listeners["menu-open-settings"](null);

    expect(h.openSettings).toHaveBeenCalledWith(undefined);
  });

  it("startup_starts_unsaved_sync_which_resets_a_stale_backend_flag", async () => {
    render(App);
    await vi.waitFor(() => expect(files.initUnsavedSync).toHaveBeenCalled());
  });

  it("window_focus_refreshes_hooks_status", async () => {
    render(App);
    await vi.waitFor(() => expect(refreshHooksStatus).toHaveBeenCalledTimes(1));

    window.dispatchEvent(new Event("focus"));

    expect(refreshHooksStatus).toHaveBeenCalledTimes(2);
  });
});
