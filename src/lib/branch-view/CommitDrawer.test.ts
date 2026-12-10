// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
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
  drawerRight.value = 0.78;
  drawerBottom.value = 0.55;
});

const inspector = (selected: string | null, info: any = null): any => ({
  selectedCommit: selected,
  info,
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

function mount(
  position: "right" | "bottom",
  selected: string | null = "abc",
  onsize?: (px: number) => void,
  extra: Record<string, unknown> = {},
) {
  const body = document.createElement("div");
  document.body.appendChild(body);
  return render(CommitDrawer, {
    target: body,
    props: {
      inspector: inspector(selected),
      position,
      detailsWidth: historyDetailsWidth,
      onsize,
      onstep: vi.fn(),
      onclose: vi.fn(),
      hasPrev: true,
      hasNext: true,
      ...extra,
    },
  });
}
const SHA = "1234567890abcdef1234567890abcdef12345678";
const commitInfo: any = {
  sha: SHA, parents: [], authorName: "Alex Rus", authorEmail: "a@x", authorTime: 1_700_000_000,
  committerTime: 1_700_000_000, subject: "the subject", body: "", files: [],
};
const header = () => within(screen.getByTestId("drawer-header"));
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
    expect(drawer().style.width).toBe("780px");
    expect(onsize).toHaveBeenLastCalledWith(780);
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
    expect(drawerRight.value).toBe(0.78);
  });

  it("drag_stores_fraction", async () => {
    mount("right");
    const handle = outer();
    await fireEvent.pointerDown(handle, { clientX: 300, pointerId: 1 });
    // 780 + 50 toward the list; stays under the 1000 - 160 list clamp
    await fireEvent.pointerMove(handle, { clientX: 250, pointerId: 1 });
    expect(drawer().style.width).toBe("830px");
    await fireEvent.pointerUp(handle, { clientX: 250, pointerId: 1 });
    expect(drawerRight.value).toBe(0.83);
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
    expect(drawer().style.width).toBe("780px");
    expect(drawer().classList.contains("resizing")).toBe(false);
    // A hover over the new handle must not resize it.
    await fireEvent.pointerMove(outer(), { clientX: 0, pointerId: 1 });
    expect(drawer().style.width).toBe("780px");
    expect(drawerRight.value).toBe(0.78);
  });

  it("header_shows_avatar_subject_and_short_hash", () => {
    const body = document.createElement("div");
    document.body.appendChild(body);
    render(CommitDrawer, {
      target: body,
      props: {
        inspector: inspector(SHA, commitInfo), position: "right", detailsWidth: historyDetailsWidth,
        onstep: vi.fn(), onclose: vi.fn(), hasPrev: true, hasNext: true,
      },
    });
    expect(header().getByText("AR")).toBeTruthy();
    expect(header().getByText("the subject")).toBeTruthy();
    expect(header().getByText("1234567")).toBeTruthy();
    expect(header().queryByText(SHA)).toBeNull();
    // header sits inside the drawer, above the details | diff split
    expect(drawer().contains(screen.getByTestId("drawer-header"))).toBe(true);
    expect(within(screen.getByTestId("commit-details")).queryByText("the subject")).toBeNull();
  });

  it("header_while_loading_shows_hash_only", () => {
    mount("right", SHA);
    expect(header().getByText("1234567")).toBeTruthy();
    expect(header().queryByText("the subject")).toBeNull();
    expect(screen.getByTestId("drawer-header").querySelector(".av")!.textContent!.trim()).toBe("");
  });

  it("step_buttons_call_onstep", async () => {
    const onstep = vi.fn();
    mount("right", "abc", undefined, { onstep });
    await fireEvent.click(header().getByRole("button", { name: "Previous commit" }));
    await fireEvent.click(header().getByRole("button", { name: "Next commit" }));
    expect(onstep.mock.calls).toEqual([[-1], [1]]);
  });

  it("step_buttons_disabled_at_ends", () => {
    mount("right", "abc", undefined, { hasPrev: false, hasNext: true });
    expect((header().getByRole("button", { name: "Previous commit" }) as HTMLButtonElement).disabled).toBe(true);
    expect((header().getByRole("button", { name: "Next commit" }) as HTMLButtonElement).disabled).toBe(false);
    cleanup();
    mount("bottom", "abc", undefined, { hasPrev: true, hasNext: false });
    expect((header().getByRole("button", { name: "Previous commit" }) as HTMLButtonElement).disabled).toBe(false);
    expect((header().getByRole("button", { name: "Next commit" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("close_button_in_header_calls_onclose", async () => {
    const onclose = vi.fn();
    mount("right", "abc", undefined, { onclose });
    const close = header().getByRole("button", { name: "Close details" });
    expect(close.getAttribute("title")).toBe("Close details");
    await fireEvent.click(close);
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it("backdrop_only_while_open_and_before_drawer", async () => {
    const { rerender } = mount("right");
    const backdrop = screen.getByTestId("drawer-backdrop");
    // sibling before the drawer, so the drawer stays a direct child of the tab body
    expect(backdrop.nextElementSibling).toBe(drawer());
    expect(backdrop.parentElement).toBe(drawer().parentElement);
    await rerender({ inspector: inspector(null) });
    expect(screen.queryByTestId("drawer-backdrop")).toBeNull();
  });
});
