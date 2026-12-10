// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import CommitDrawer from "./CommitDrawer.svelte";
import { drawerBottom, drawerRight } from "../layout/drawerSize.svelte";
import { historyDetailsWidth } from "../layout/listWidth.svelte";

const box = { w: 1000, h: 800 };
let observers: (() => void)[] = [];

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
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => box.w });
  Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => box.h });
});

beforeEach(() => {
  observers = [];
  box.w = 1000;
  box.h = 800;
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(cb: () => void) {
        observers.push(cb);
      }
      observe() {}
      disconnect() {}
    },
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  drawerRight.value = 0.7;
  drawerBottom.value = 0.55;
});

const inspector = (selected: string | null): any => ({
  selectedCommit: selected,
  info: null,
  detailsError: null,
  selectedFile: null,
  diff: null,
  diffError: null,
  loadingDiff: false,
  groups: () => [],
  close: vi.fn(),
  toggleGroup: vi.fn(),
  selectFile: vi.fn(),
  retryDiff: vi.fn(),
  showFullDiff: vi.fn(),
});

function mount(position: "right" | "bottom", selected: string | null = "abc", onsize?: (px: number) => void) {
  const body = document.createElement("div");
  document.body.appendChild(body);
  return render(CommitDrawer, {
    target: body,
    props: { inspector: inspector(selected), position, detailsWidth: historyDetailsWidth, onsize },
  });
}
const drawer = () => screen.getByTestId("commit-drawer") as HTMLElement;
const outer = () => screen.getAllByRole("separator").find((s) => s.getAttribute("aria-label") !== "Resize commit details")!;

describe("CommitDrawer", () => {
  it("hidden_without_selection", () => {
    mount("right", null);
    expect(screen.queryByTestId("commit-drawer")).toBeNull();
  });

  it("right_sets_width", () => {
    const onsize = vi.fn();
    mount("right", "abc", onsize);
    expect(drawer().style.width).toBe("700px");
    expect(onsize).toHaveBeenLastCalledWith(700);
  });

  it("bottom_sets_height", () => {
    mount("bottom");
    expect(drawer().style.height).toBe("440px");
    expect(outer().getAttribute("aria-orientation")).toBe("horizontal");
  });

  it("clamp_does_not_store", async () => {
    mount("right");
    box.w = 500;
    observers.forEach((cb) => cb());
    await tick();
    expect(drawer().style.width).toBe("340px");
    expect(drawerRight.value).toBe(0.7);
  });

  it("drag_stores_fraction", async () => {
    mount("right");
    const handle = outer();
    await fireEvent.pointerDown(handle, { clientX: 300, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 200, pointerId: 1 });
    expect(drawer().style.width).toBe("800px");
    await fireEvent.pointerUp(handle, { clientX: 200, pointerId: 1 });
    expect(drawerRight.value).toBe(0.8);
  });

  it("close_mid_drag_cleans_up", async () => {
    const { rerender } = mount("right");
    await fireEvent.pointerDown(outer(), { clientX: 300, pointerId: 1 });
    await fireEvent.pointerMove(outer(), { clientX: 200, pointerId: 1 });
    expect(document.body.style.userSelect).toBe("none");
    // Selection cleared (reload, branch switch, Esc) while the pointer is still down.
    await rerender({ inspector: inspector(null) });
    expect(screen.queryByTestId("commit-drawer")).toBeNull();
    expect(document.body.style.userSelect).toBe("");
    await rerender({ inspector: inspector("abc") });
    expect(drawer().style.width).toBe("700px");
    expect(drawer().classList.contains("resizing")).toBe(false);
    // A hover over the new handle must not resize it.
    await fireEvent.pointerMove(outer(), { clientX: 0, pointerId: 1 });
    expect(drawer().style.width).toBe("700px");
    expect(drawerRight.value).toBe(0.7);
  });
});
