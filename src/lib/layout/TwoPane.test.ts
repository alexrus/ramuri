// @vitest-environment jsdom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";

const patchSettings = vi.fn(async (_patch: unknown) => {});
vi.mock("../stores/settings.svelte", () => ({
  settings: { value: { ui: { sidebarWidth: 350, lastSelection: null } } },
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
});
