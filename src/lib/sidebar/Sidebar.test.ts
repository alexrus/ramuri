// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";

const h = vi.hoisted(() => ({
  repos: [] as { id: number; root: string; name: string; identity: string | null; parent?: number | null }[],
  inactive: new Set<number>(),
  running: {} as Record<number, { id: string; foreground: { pid: number; label: string } | null }[]>,
  ui: { repoOrder: [] as number[], inactiveCollapsed: true },
  containers: {} as Record<number, string[]>,
}));
const patchSettings = vi.fn(async (_p: unknown) => {});
const activateRepo = vi.fn(async (_id: number) => ({}));
const deactivateRepo = vi.fn(async (_id: number) => ({}));
const select = vi.fn(async (_s: unknown) => {});

vi.mock("../stores/settings.svelte", () => ({
  settings: {
    get value() {
      return { ui: h.ui };
    },
  },
  patchSettings: (p: unknown) => patchSettings(p),
}));
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get repos() {
      return h.repos;
    },
    get loaded() {
      return true;
    },
    get value() {
      return { kind: "none" };
    },
  },
  select: (s: unknown) => select(s),
}));
vi.mock("../stores/activity.svelte", () => ({
  activity: {
    get: (id: number) => (h.inactive.has(id) ? { kind: "inactive" } : { kind: "active", reasons: ["manual"], until: null }),
  },
}));
vi.mock("../stores/snapshots.svelte", () => ({ snapshots: { get: () => undefined } }));
vi.mock("../stores/repoStates.svelte", () => ({
  repoStates: { get: () => undefined },
  patchRepoState: vi.fn(async () => {}),
}));
vi.mock("../stores/github.svelte", () => ({ branchGitHub: () => null }));
vi.mock("../stores/terminals.svelte", () => ({
  terminalsFor: () => [],
  runningTerminals: (id: number) => h.running[id] ?? [],
}));
vi.mock("../stores/containers.svelte", () => ({
  runningContainerLabels: (id: number) => h.containers[id] ?? [],
}));
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({ onDragDropEvent: async () => () => {} }),
}));
vi.mock("../ipc", () => ({
  on: async () => () => {},
  activateRepo: (id: number) => activateRepo(id),
  deactivateRepo: (id: number) => deactivateRepo(id),
}));

import Sidebar from "./Sidebar.svelte";

const repo = (id: number, name: string) => ({ id, root: `/r/${name}`, name, identity: null, parent: null });

beforeAll(() => {
  if (!("PointerEvent" in globalThis)) {
    (globalThis as any).PointerEvent = class extends MouseEvent {
      pointerId: number;
      constructor(type: string, init: any = {}) {
        super(type, init);
        this.pointerId = init.pointerId ?? 1;
      }
    };
  }
});

beforeEach(() => {
  h.repos = [repo(1, "alpha"), repo(2, "beta"), repo(3, "gamma"), repo(4, "delta")];
  h.inactive = new Set();
  h.running = {};
  h.containers = {};
  h.ui = { repoOrder: [], inactiveCollapsed: true };
  vi.clearAllMocks();
});
afterEach(() => cleanup());

describe("Sidebar", () => {
  it("inactive_card_hidden_when_none", () => {
    render(Sidebar);
    expect(screen.queryByText("Inactive repositories")).toBeNull();
    expect(screen.getByText("alpha")).toBeTruthy();
  });

  it("inactive_collapsed_default", async () => {
    h.inactive = new Set([4]);
    render(Sidebar);
    expect(screen.getByText("Inactive repositories")).toBeTruthy();
    expect(screen.queryByText("delta")).toBeNull();
    await fireEvent.click(screen.getByText("Inactive repositories"));
    expect(patchSettings).toHaveBeenCalledWith({ ui: { inactiveCollapsed: false } });
  });

  it("inactive_expanded_shows_rows_and_activates", async () => {
    h.inactive = new Set([4]);
    h.ui.inactiveCollapsed = false;
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: /Activate/ }));
    expect(activateRepo).toHaveBeenCalledWith(4);
    await fireEvent.click(screen.getByText("delta"));
    expect(select).toHaveBeenCalledWith({ kind: "repo", repoId: 4 });
  });

  it("inactive_repo_name_opens_repo_details", async () => {
    h.inactive = new Set([4]);
    h.ui.inactiveCollapsed = false;
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: "delta" }));
    expect(select).toHaveBeenCalledWith({ kind: "repo", repoId: 4 });
  });

  it("deactivate_dialog_only_when_running", async () => {
    render(Sidebar);
    await fireEvent.click(screen.getAllByRole("button", { name: "Deactivate alpha" })[0]);
    expect(deactivateRepo).toHaveBeenCalledWith(1);
    expect(screen.queryByRole("dialog")).toBeNull();

    deactivateRepo.mockClear();
    h.running[2] = [{ id: "t", foreground: { pid: 9, label: "npm run dev" } }];
    cleanup();
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: "Deactivate beta" }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getByText(/npm run dev/)).toBeTruthy();
    expect(deactivateRepo).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(deactivateRepo).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByRole("button", { name: "Deactivate beta" }));
    await fireEvent.click(screen.getByRole("button", { name: "Deactivate" }));
    expect(deactivateRepo).toHaveBeenCalledWith(2);
  });

  it("deactivate_lists_running_containers", async () => {
    h.running[2] = [{ id: "t", foreground: { pid: 9, label: "npm run dev" } }];
    h.containers[2] = ["api (shop-api)", "db (shop-api)"];
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: "Deactivate beta" }));
    const dialog = screen.getByRole("dialog");
    const lines = Array.from(dialog.querySelectorAll("p")).map((p) => p.textContent);
    expect(lines).toEqual([
      "npm run dev is running and will be stopped.",
      "api (shop-api) is running and will be stopped.",
      "db (shop-api) is running and will be stopped.",
    ]);
    expect(deactivateRepo).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Deactivate" }));
    expect(deactivateRepo).toHaveBeenCalledWith(2);
  });

  it("deactivate_lists_child_running_processes", async () => {
    h.repos = [repo(1, "alpha"), repo(2, "beta"), { ...repo(5, "wt-a"), parent: 2 }];
    h.running[2] = [{ id: "t", foreground: { pid: 9, label: "npm run dev" } }];
    h.running[5] = [{ id: "t5", foreground: { pid: 10, label: "npm test --watch" } }];
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: "Deactivate beta" }));
    const lines = Array.from(screen.getByRole("dialog").querySelectorAll("p")).map((p) => p.textContent);
    expect(lines).toEqual([
      "npm run dev is running and will be stopped.",
      "npm test --watch is running and will be stopped.",
    ]);
  });

  it("deactivate_without_running_containers_is_immediate", async () => {
    h.containers[1] = [];
    h.containers[2] = ["api (shop-api)"];
    render(Sidebar);
    await fireEvent.click(screen.getAllByRole("button", { name: "Deactivate alpha" })[0]);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(deactivateRepo).toHaveBeenCalledWith(1);
  });

  it("deactivate_dialog_clips_long_labels", async () => {
    const long = "x".repeat(50);
    h.running[2] = [{ id: "t", foreground: { pid: 9, label: long } }];
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: "Deactivate beta" }));
    const code = screen.getByRole("dialog").querySelector("code")!;
    expect(code.textContent).toBe("x".repeat(40) + "…");
    expect(code.getAttribute("title")).toBe(long);
  });

  it("drag_reorders_within_section", async () => {
    h.inactive = new Set([4]);
    render(Sidebar);
    const rows = Array.from(document.querySelectorAll<HTMLElement>("[data-repo-id]"));
    expect(rows.map((r) => r.dataset.repoId)).toEqual(["1", "2", "3"]);
    rows.forEach((r, i) => {
      r.getBoundingClientRect = () =>
        ({ top: i * 40, height: 40, bottom: (i + 1) * 40, left: 0, right: 100, width: 100 }) as DOMRect;
    });
    const mk = (t: string, y: number) => new PointerEvent(t, { clientY: y, bubbles: true, button: 0 });
    rows[2].dispatchEvent(mk("pointerdown", 100));
    window.dispatchEvent(mk("pointermove", 5));
    window.dispatchEvent(mk("pointerup", 5));
    await tick();
    expect(patchSettings).toHaveBeenCalledWith({ ui: { repoOrder: [3, 1, 2, 4] } });
  });

  it("drag_reorders_inactive_within_its_section", async () => {
    h.inactive = new Set([3, 4]);
    h.ui.inactiveCollapsed = false;
    render(Sidebar);
    const rows = Array.from(document.querySelectorAll<HTMLElement>(".inactive [data-repo-id]"));
    expect(rows.map((r) => r.dataset.repoId)).toEqual(["3", "4"]);
    rows.forEach((r, i) => {
      r.getBoundingClientRect = () =>
        ({ top: i * 40, height: 40, bottom: (i + 1) * 40, left: 0, right: 100, width: 100 }) as DOMRect;
    });
    const mk = (t: string, y: number) => new PointerEvent(t, { clientY: y, bubbles: true, button: 0 });
    rows[1].querySelector(".lbl")!.dispatchEvent(mk("pointerdown", 60));
    window.dispatchEvent(mk("pointermove", 5));
    window.dispatchEvent(mk("pointerup", 5));
    await tick();
    expect(patchSettings).toHaveBeenCalledWith({ ui: { repoOrder: [1, 2, 4, 3] } });
  });
});
