// @vitest-environment jsdom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { createRawSnippet, tick } from "svelte";

const patchSettings = vi.fn(async (_patch: unknown) => {});
const mockState = vi.hoisted(() => ({ width: 350 }));
vi.mock("../stores/settings.svelte", () => ({
  settings: {
    get value() {
      return { ui: { sidebarWidth: mockState.width, lastSelection: null } };
    },
  },
  patchSettings: (p: unknown) => patchSettings(p),
}));

import TwoPane from "./TwoPane.svelte";

const pane = (text: string) => createRawSnippet(() => ({ render: () => `<span>${text}</span>` }));

beforeAll(() => {
  // jsdom has no PointerEvent; MouseEvent carries clientX.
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

afterEach(() => {
  cleanup();
  mockState.width = 350;
  patchSettings.mockClear();
});

function setup() {
  render(TwoPane, { sidebar: pane("side"), detail: pane("detail") });
  return {
    handle: screen.getByRole("separator"),
    sidebar: screen.getByTestId("sidebar") as HTMLElement,
  };
}

describe("TwoPane", () => {
  it("renders both snippets at the persisted width", () => {
    const { sidebar } = setup();
    expect(screen.getByText("side")).toBeTruthy();
    expect(screen.getByText("detail")).toBeTruthy();
    expect(sidebar.style.width).toBe("350px");
  });

  it("sidebar_keeps_details_room", () => {
    // A zoomed window can be narrower in CSS px than sidebar + details; the detail pane keeps 320px.
    const { sidebar } = setup();
    expect(sidebar.style.maxWidth).toBe("calc(100% - 320px)");
  });

  it("double_click_resets_to_350", async () => {
    const { handle, sidebar } = setup();
    await fireEvent.pointerDown(handle, { clientX: 100, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 160, pointerId: 1 });
    expect(sidebar.style.width).toBe("410px");
    await fireEvent.pointerUp(handle, { clientX: 160, pointerId: 1 });
    patchSettings.mockClear();
    await fireEvent.dblClick(handle);
    expect(sidebar.style.width).toBe("350px");
    expect(patchSettings).toHaveBeenCalledWith({ ui: { sidebarWidth: 350 } });
  });

  it("drag_clamps_to_560", async () => {
    const { handle, sidebar } = setup();
    await fireEvent.pointerDown(handle, { clientX: 100, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 900, pointerId: 1 });
    expect(sidebar.style.width).toBe("560px");
    await fireEvent.pointerUp(handle, { clientX: 900, pointerId: 1 });
    expect(patchSettings).toHaveBeenCalledTimes(1);
    expect(patchSettings).toHaveBeenCalledWith({ ui: { sidebarWidth: 560 } });
  });

  it("drag_clamps_to_260", async () => {
    const { handle, sidebar } = setup();
    await fireEvent.pointerDown(handle, { clientX: 500, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 0, pointerId: 1 });
    expect(sidebar.style.width).toBe("260px");
  });

  it("persists a whole number when the pointer has fractional coordinates", async () => {
    // HiDPI/trackpad pointers report fractional clientX; the backend stores sidebarWidth as u32.
    const { handle, sidebar } = setup();
    await fireEvent.pointerDown(handle, { clientX: 100, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 63.52734375, pointerId: 1 });
    expect(sidebar.style.width).toBe("314px");
    await fireEvent.pointerUp(handle, { clientX: 63.52734375, pointerId: 1 });
    expect(patchSettings).toHaveBeenCalledWith({ ui: { sidebarWidth: 314 } });
  });

  it("skips persisting when width is unchanged", async () => {
    const { handle } = setup();
    await fireEvent.pointerDown(handle, { clientX: 100, pointerId: 1 });
    await fireEvent.pointerUp(handle, { clientX: 100, pointerId: 1 });
    expect(patchSettings).not.toHaveBeenCalled();
  });

  it("new drag during a pending patch is not cut off", async () => {
    let resolveFirst!: () => void;
    patchSettings.mockImplementationOnce(() => new Promise<void>((r) => (resolveFirst = r)));
    const { handle, sidebar } = setup();
    await fireEvent.pointerDown(handle, { clientX: 100, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 140, pointerId: 1 });
    await fireEvent.pointerUp(handle, { clientX: 140, pointerId: 1 });
    // second drag starts while first patch is pending
    await fireEvent.pointerDown(handle, { clientX: 200, pointerId: 1 });
    resolveFirst();
    await tick();
    await fireEvent.pointerMove(handle, { clientX: 230, pointerId: 1 });
    expect(sidebar.style.width).toBe("420px");
  });

  it("rejected patch does not throw unhandled", async () => {
    const unhandled = vi.fn();
    (globalThis as any).process.on("unhandledRejection", unhandled);
    const err = vi.spyOn(console, "error").mockImplementation(() => {});
    patchSettings.mockImplementationOnce(() => Promise.reject(new Error("boom")));
    const { handle, sidebar } = setup();
    await fireEvent.pointerDown(handle, { clientX: 100, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 150, pointerId: 1 });
    await fireEvent.pointerUp(handle, { clientX: 150, pointerId: 1 });
    await tick();
    await new Promise((r) => setTimeout(r, 0));
    (globalThis as any).process.off("unhandledRejection", unhandled);
    expect(unhandled).not.toHaveBeenCalled();
    expect(err).toHaveBeenCalled();
    expect(sidebar.style.width).toBe("350px");
    err.mockRestore();
  });

  it("returning to the start width while an earlier patch is pending still persists it", async () => {
    let resolveA!: () => void;
    patchSettings.mockImplementationOnce(() => new Promise<void>((r) => (resolveA = r)));
    const { handle, sidebar } = setup();
    await fireEvent.pointerDown(handle, { clientX: 100, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 140, pointerId: 1 });
    await fireEvent.pointerUp(handle, { clientX: 140, pointerId: 1 }); // A: 390 pending
    await fireEvent.pointerDown(handle, { clientX: 200, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 160, pointerId: 1 });
    await fireEvent.pointerUp(handle, { clientX: 160, pointerId: 1 }); // B: back to 350
    expect(patchSettings).toHaveBeenLastCalledWith({ ui: { sidebarWidth: 350 } });
    resolveA();
    await tick();
    expect(sidebar.style.width).toBe("350px");
  });

  it("double click while a drag patch is pending is not clobbered by the stale persist", async () => {
    mockState.width = 300;
    let resolveA!: () => void;
    let resolveB!: () => void;
    patchSettings
      .mockImplementationOnce(() => new Promise<void>((r) => (resolveA = r)))
      .mockImplementationOnce(() => new Promise<void>((r) => (resolveB = r)));
    const { handle, sidebar } = setup();
    expect(sidebar.style.width).toBe("300px");
    await fireEvent.pointerDown(handle, { clientX: 100, pointerId: 1 });
    await fireEvent.pointerMove(handle, { clientX: 160, pointerId: 1 });
    await fireEvent.pointerUp(handle, { clientX: 160, pointerId: 1 }); // A pending
    await fireEvent.dblClick(handle); // B pending
    expect(sidebar.style.width).toBe("350px");
    resolveA();
    await tick();
    expect(sidebar.style.width).toBe("350px");
    resolveB();
    await tick();
  });
});
