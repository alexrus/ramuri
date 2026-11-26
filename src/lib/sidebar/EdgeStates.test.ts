// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";

const h = vi.hoisted(() => ({
  loaded: true,
  repos: [] as { id: number; root: string; name: string; identity: string | null }[],
  snap: null as any,
  state: undefined as any,
  handlers: {} as Record<string, (p: any) => void>,
  drag: null as ((e: { payload: any }) => void) | null,
  running: {} as Record<number, { id: string; shellName: string; foreground: { pid: number; label: string } | null }[]>,
}));
const select = vi.fn(async (_s: unknown) => {});
const rescanRepo = vi.fn(async (_id: number) => {});
const removeRepo = vi.fn(async (_id: number) => {});
const locateRepo = vi.fn(async (_id: number, _p: string) => ({}));
const pickAndAddRepos = vi.fn(async () => null);

vi.mock("../stores/settings.svelte", () => ({
  settings: { get value() { return { ui: { repoOrder: [], inactiveCollapsed: true } }; } },
  patchSettings: vi.fn(async () => {}),
}));
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get repos() { return h.repos; },
    get loaded() { return h.loaded; },
    get value() { return { kind: "none" }; },
  },
  select: (s: unknown) => select(s),
}));
vi.mock("../stores/activity.svelte", () => ({
  activity: { get: () => ({ kind: "active", reasons: ["manual"], until: null }) },
}));
vi.mock("../stores/snapshots.svelte", () => ({ snapshots: { get: () => h.snap } }));
vi.mock("../stores/repoStates.svelte", () => ({
  repoStates: { get: () => h.state },
  patchRepoState: vi.fn(async () => {}),
}));
vi.mock("../stores/github.svelte", () => ({ branchGitHub: () => null }));
vi.mock("../stores/jobs.svelte", () => ({ jobs: { busy: () => false } }));
vi.mock("../stores/terminals.svelte", () => ({
  terminalsFor: () => [],
  runningTerminals: (id: number) => h.running[id] ?? [],
}));
const openTerminal = vi.fn(async (_id: number) => "5");
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: async () => "/new/place" }));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: async (cb: (e: { payload: any }) => void) => {
      h.drag = cb;
      return () => {};
    },
  }),
}));
vi.mock("../ipc", () => ({
  on: async (ev: string, cb: (p: any) => void) => {
    h.handlers[ev] = cb;
    return () => {};
  },
  activateRepo: vi.fn(),
  deactivateRepo: vi.fn(),
  rescanRepo: (id: number) => rescanRepo(id),
  removeRepo: (id: number) => removeRepo(id),
  locateRepo: (id: number, p: string) => locateRepo(id, p),
  pickAndAddRepos: () => pickAndAddRepos(),
  openTerminal: (id: number) => openTerminal(id),
}));

import Sidebar from "./Sidebar.svelte";
import EmptyDetail from "../EmptyDetail.svelte";

const repo = (id: number, name: string) => ({ id, root: `/r/${name}`, name, identity: null, parent: null });
const info = (id: number) => repo(id, `r${id}`);

beforeEach(() => {
  h.repos = [];
  h.loaded = true;
  h.state = undefined;
  h.snap = null;
  h.handlers = {};
  h.drag = null;
  h.running = {};
  vi.clearAllMocks();
});
afterEach(() => cleanup());

describe("edge states", () => {
  it("empty_shows_drop_zone_only", async () => {
    render(Sidebar);
    expect(screen.getByText("Drop Git folders here")).toBeTruthy();
    expect(screen.getByText("Active repositories")).toBeTruthy();
    expect(document.querySelector("[data-repo-id]")).toBeNull();
    const plus = screen.getByRole("button", { name: "Add repository" });
    expect(plus.hasAttribute("data-no-drag")).toBe(true);
    await fireEvent.click(plus);
    expect(pickAndAddRepos).toHaveBeenCalledTimes(1);
    pickAndAddRepos.mockClear();
    cleanup();
    render(EmptyDetail);
    expect(screen.getByText("Add your first repository")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Add repository…" }));
    expect(pickAndAddRepos).toHaveBeenCalled();
  });

  it("no_empty_state_before_repos_loaded", () => {
    h.loaded = false;
    render(Sidebar);
    expect(screen.queryByText("Drop Git folders here")).toBeNull();
  });

  it("collapsed_missing_card_keeps_error_actions", () => {
    h.repos = [repo(1, "alpha")];
    h.state = { cardCollapsed: true, grouping: true, collapsedFolders: [] };
    h.snap = { status: { kind: "error", errorKind: "folderMissing", message: "" }, data: null };
    render(Sidebar);
    expect(screen.getByText("Folder not found")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Locate…" })).toBeTruthy();
  });

  it("added_notice_lists_skips", async () => {
    render(Sidebar);
    await tick();
    h.handlers["repos-added"]({
      added: [info(1)],
      skipped: [
        { path: "/d/a", reason: { kind: "notGit" } },
        { path: "/d/b", reason: { kind: "notGit" } },
      ],
      persistError: null,
    });
    await tick();
    expect(screen.getByText("Added 1 of 3 folders.")).toBeTruthy();
    expect(screen.getByText("/d/a")).toBeTruthy();
    expect(screen.getByText("/d/b")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByText("Added 1 of 3 folders.")).toBeNull();
  });

  it("added_selects_first", async () => {
    render(Sidebar);
    await tick();
    h.handlers["repos-added"]({ added: [info(5), info(6)], skipped: [], persistError: null });
    expect(select).toHaveBeenCalledTimes(1);
    expect(select).toHaveBeenCalledWith({ kind: "repo", repoId: 5 });
    expect(screen.queryByText(/Added \d/)).toBeNull();
  });

  it("nothing_added_keeps_selection", async () => {
    render(Sidebar);
    await tick();
    h.handlers["repos-added"]({
      added: [],
      skipped: [{ path: "/d/a", reason: { kind: "alreadyAdded" } }],
      persistError: null,
    });
    await tick();
    expect(select).not.toHaveBeenCalled();
    expect(screen.getByText("Added 0 of 1 folders.")).toBeTruthy();
  });

  it("drop_overlay_follows_webview_events", async () => {
    render(Sidebar);
    await tick();
    h.drag!({ payload: { type: "enter", paths: ["/a", "/b", "/c"], position: { x: 0, y: 0 } } });
    await tick();
    expect(screen.getByText("Drop to add 3 folders")).toBeTruthy();
    h.drag!({ payload: { type: "leave" } });
    await tick();
    expect(screen.queryByText(/Drop to add/)).toBeNull();
  });

  it("first_load_skeleton", async () => {
    h.repos = [repo(1, "alpha")];
    h.snap = { status: { kind: "firstLoad" }, data: null };
    render(Sidebar);
    expect(screen.getByText("alpha")).toBeTruthy();
    expect(screen.getByText("Reading…")).toBeTruthy();
    expect(document.querySelectorAll(".sk-row").length).toBe(3);
  });

  it("unreadable_retry_rescans", async () => {
    h.repos = [repo(1, "alpha")];
    h.snap = { status: { kind: "error", errorKind: "unreadable", message: "index corrupt" }, data: null };
    render(Sidebar);
    expect(screen.getByText("index corrupt")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(rescanRepo).toHaveBeenCalledWith(1);
  });

  it("open_terminal_on_unreadable_selects_it", async () => {
    h.repos = [repo(1, "alpha")];
    h.snap = { status: { kind: "error", errorKind: "unreadable", message: "index corrupt" }, data: null };
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: "Open terminal" }));
    expect(openTerminal).toHaveBeenCalledWith(1);
    await vi.waitFor(() =>
      expect(select).toHaveBeenCalledWith({ kind: "terminal", repoId: 1, terminalId: "5" }),
    );
  });

  it("folder_missing_locate_and_remove", async () => {
    h.repos = [repo(1, "alpha")];
    h.snap = { status: { kind: "error", errorKind: "folderMissing", message: "" }, data: null };
    render(Sidebar);
    expect(screen.getByText("Folder not found")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Locate…" }));
    await tick();
    expect(locateRepo).toHaveBeenCalledWith(1, "/new/place");
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(removeRepo).not.toHaveBeenCalled();
    expect(screen.getByText(/Files on disk are untouched/)).toBeTruthy();
    await fireEvent.click(screen.getAllByRole("button", { name: "Remove" }).at(-1)!);
    expect(removeRepo).toHaveBeenCalledWith(1);
  });

  it("folder_missing_remove_lists_running_processes", async () => {
    const long = "npm run dev -- --port 5173 --host 0.0.0.0 --open --strictPort";
    h.repos = [repo(1, "alpha")];
    h.snap = { status: { kind: "error", errorKind: "folderMissing", message: "" }, data: null };
    h.running[1] = [
      { id: "a", shellName: "zsh", foreground: { pid: 9, label: long } },
      { id: "b", shellName: "zsh", foreground: null },
    ];
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    const dialog = screen.getByRole("dialog");
    const clipped = Array.from(long).slice(0, 40).join("") + "…";
    const code = Array.from(dialog.querySelectorAll("code")).map((c) => [c.textContent, c.getAttribute("title")]);
    expect(code).toEqual([
      [clipped, long],
      ["zsh", "zsh"],
    ]);
    expect(dialog.textContent).toMatch(/is running and will be stopped/);
    expect(removeRepo).not.toHaveBeenCalled();
    await fireEvent.click(screen.getAllByRole("button", { name: "Remove" }).at(-1)!);
    expect(removeRepo).toHaveBeenCalledWith(1);
  });

  it("overlay_outside_scrolling_element", async () => {
    render(Sidebar);
    await tick();
    h.drag!({ payload: { type: "enter", paths: ["/a"], position: { x: 0, y: 0 } } });
    await tick();
    const ov = screen.getByText("Drop to add 1 folder").closest(".drop-ov")!;
    const scroller = document.querySelector(".sidebar")!;
    expect(scroller.contains(ov)).toBe(false);
    expect(ov.parentElement).toBe(scroller.parentElement);
  });

  it("locate_failure_shown_inline", async () => {
    h.repos = [repo(1, "alpha")];
    h.snap = { status: { kind: "error", errorKind: "folderMissing", message: "" }, data: null };
    locateRepo.mockRejectedValueOnce("not a git repo");
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: "Locate…" }));
    await tick();
    await tick();
    expect(screen.getByText("not a git repo")).toBeTruthy();
  });
});
