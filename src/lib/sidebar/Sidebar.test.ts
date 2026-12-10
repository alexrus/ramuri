// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";

const h = vi.hoisted(() => ({
  repos: [] as { id: number; root: string; name: string; identity: string | null; parent?: number | null }[],
  inactive: new Set<number>(),
  running: {} as Record<number, { id: string; foreground: { pid: number; label: string } | null }[]>,
  ui: { repoOrder: [] as number[], inactiveCollapsed: true },
  style: undefined as string | undefined,
  containers: {} as Record<number, string[]>,
  dragHandler: null as null | ((e: { payload: any }) => void),
  listeners: {} as Record<string, (p: any) => void>,
}));
const patchSettings = vi.fn(async (_p: unknown) => {});
const activateRepo = vi.fn(async (_id: number) => ({}));
const deactivateRepo = vi.fn(async (_id: number) => ({}));
const select = vi.fn(async (_s: unknown) => {});

vi.mock("../stores/settings.svelte", () => ({
  settings: {
    get value() {
      return { ui: h.ui, sidebarStyle: h.style };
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
  openSettings: (section?: string) => select({ kind: "settings", section }),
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
  getCurrentWebview: () => ({
    onDragDropEvent: async (cb: (e: { payload: any }) => void) => {
      h.dragHandler = cb;
      return () => {};
    },
  }),
}));
vi.mock("../ipc", () => ({
  on: async (name: string, cb: (p: any) => void) => {
    h.listeners[name] = cb;
    return () => {};
  },
  activateRepo: (id: number) => activateRepo(id),
  deactivateRepo: (id: number) => deactivateRepo(id),
}));

import Sidebar from "./Sidebar.svelte";

const repo = (id: number, name: string) => ({ id, root: `/r/${name}`, name, identity: null, parent: null });

/** Rect of the i-th 40px row; like a browser, it follows the drop placeholder's temporary shift. */
const shifted = (r: HTMLElement, i: number) => {
  const top = i * 40 + Number(r.dataset.dropShift ?? 0);
  return { top, height: 40, bottom: top + 40, left: 0, right: 100, width: 100 } as DOMRect;
};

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
  h.style = undefined;
  h.repos = [repo(1, "alpha"), repo(2, "beta"), repo(3, "gamma"), repo(4, "delta")];
  h.inactive = new Set();
  h.running = {};
  h.containers = {};
  h.ui = { repoOrder: [], inactiveCollapsed: true };
  vi.clearAllMocks();
});
afterEach(() => cleanup());

describe("Sidebar", () => {
  it("sidebar_style_attribute_defaults_list", () => {
    const { container } = render(Sidebar);
    expect(container.querySelector(".sidebar")!.getAttribute("data-sidebar-style")).toBe("list");
  });

  it("sidebar_style_attribute_follows_setting", () => {
    h.style = "blocks";
    const { container } = render(Sidebar);
    expect(container.querySelector(".sidebar")!.getAttribute("data-sidebar-style")).toBe("blocks");
  });

  it("gear_opens_settings", async () => {
    render(Sidebar);
    await fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(select).toHaveBeenCalledWith({ kind: "settings", section: undefined });
  });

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
      r.getBoundingClientRect = () => shifted(r, i);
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
      r.getBoundingClientRect = () => shifted(r, i);
    });
    const mk = (t: string, y: number) => new PointerEvent(t, { clientY: y, bubbles: true, button: 0 });
    rows[1].querySelector(".lbl")!.dispatchEvent(mk("pointerdown", 60));
    window.dispatchEvent(mk("pointermove", 5));
    window.dispatchEvent(mk("pointerup", 5));
    await tick();
    expect(patchSettings).toHaveBeenCalledWith({ ui: { repoOrder: [1, 2, 4, 3] } });
  });
});

describe("Sidebar file drop position", () => {
  const rect = (top: number, bottom: number) =>
    ({ top, bottom, height: bottom - top, left: 0, right: 200, width: 200 }) as DOMRect;

  function setup() {
    h.inactive = new Set([4]);
    render(Sidebar);
    document.querySelector<HTMLElement>(".sb-wrap")!.getBoundingClientRect = () => rect(-30, 300);
    const active = document.querySelector<HTMLElement>(".active")!;
    active.getBoundingClientRect = () => rect(0, 120);
    Array.from(active.querySelectorAll<HTMLElement>("[data-repo-id]")).forEach((r, i) => {
      r.getBoundingClientRect = () => shifted(r, i);
    });
    return active;
  }
  const drag = async (type: string, y: number, x = 10) => {
    h.dragHandler!({ payload: { type, position: { x, y }, paths: ["/x"] } });
    await tick();
  };
  const added = async (ids: number[], skipped: unknown[] = []) => {
    for (const id of ids) h.repos.push(repo(id, `n${id}`));
    h.listeners["repos-added"]({ added: ids.map((id) => ({ id })), skipped });
    await tick();
  };
  const marker = () => document.querySelector(".active .drop-marker");

  afterEach(() => {
    (window as any).devicePixelRatio = 1;
  });

  it("over_shows_marker", async () => {
    setup();
    await drag("over", 50);
    expect(marker()).not.toBeNull();
  });

  it("over_outside_list_hides_marker", async () => {
    setup();
    await drag("over", 50);
    await drag("over", 50, 500);
    expect(marker()).toBeNull();
  });

  it("drop_inserts_added_at_position", async () => {
    setup();
    await drag("drop", 50);
    await added([9]);
    expect(patchSettings).toHaveBeenCalledWith({ ui: { repoOrder: [1, 9, 2, 3, 4] } });
  });

  it("drop_outside_sidebar_appends", async () => {
    setup();
    await drag("drop", 50, 500);
    await added([9]);
    expect(patchSettings).not.toHaveBeenCalled();
  });

  it("drop_all_skipped_no_reorder", async () => {
    setup();
    await drag("drop", 50);
    await added([], [{ path: "/x", reason: "duplicate" }]);
    await added([9]);
    expect(patchSettings).not.toHaveBeenCalled();
  });

  it("picker_add_after_outside_drop_appends", async () => {
    setup();
    await drag("drop", 50, 500);
    await added([9]);
    await added([10]);
    expect(patchSettings).not.toHaveBeenCalled();
  });

  it("leave_clears_marker_and_k", async () => {
    setup();
    await drag("over", 50);
    await drag("leave", 0);
    expect(marker()).toBeNull();
    await added([9]);
    expect(patchSettings).not.toHaveBeenCalled();
  });

  it("drop_position_is_css_px_on_macos_retina", async () => {
    // wry's WKWebView reports drag positions in points (CSS px) even though Tauri types them as
    // PhysicalPosition, so a Retina devicePixelRatio must not scale them.
    setup();
    (window as any).devicePixelRatio = 2;
    await drag("drop", 100);
    await added([9]);
    expect(patchSettings).toHaveBeenCalledWith({ ui: { repoOrder: [1, 2, 9, 3, 4] } });
  });

  it("drop_above_list_in_sidebar_goes_first", async () => {
    setup();
    await drag("drop", -5);
    await added([9]);
    expect(patchSettings).toHaveBeenCalledWith({ ui: { repoOrder: [9, 1, 2, 3, 4] } });
  });

  it("drop_below_list_in_sidebar_goes_after_last_active", async () => {
    setup();
    await drag("drop", 250);
    await added([9]);
    expect(patchSettings).toHaveBeenCalledWith({ ui: { repoOrder: [1, 2, 3, 9, 4] } });
  });

  it("banner_keeps_cards_visible", async () => {
    setup();
    await drag("enter", 50);
    expect(document.querySelector(".drop-ov")!.textContent).toContain("Drop to add 1 folder");
    expect(document.querySelector('[data-repo-id="1"]')).not.toBeNull();
  });
});
