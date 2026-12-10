// @vitest-environment jsdom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import ResizeHandle from "./ResizeHandle.svelte";

beforeAll(() => {
  // jsdom has no PointerEvent; MouseEvent carries clientX/clientY.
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

afterEach(cleanup);

function setup(props: { width: number; axis?: "x" | "y"; reverse?: boolean }) {
  const onmove = vi.fn();
  const onend = vi.fn();
  const onreset = vi.fn();
  render(ResizeHandle, { clamp: (n: number) => n, label: "resize", onmove, onend, onreset, ...props });
  return { handle: screen.getByRole("separator"), onmove, onend, onreset };
}

describe("ResizeHandle", () => {
  it("x_default_unchanged", async () => {
    const { handle, onmove, onend } = setup({ width: 300 });
    await fireEvent.pointerDown(handle, { clientX: 100 });
    await fireEvent.pointerMove(handle, { clientX: 150 });
    expect(onmove).toHaveBeenLastCalledWith(350);
    await fireEvent.pointerUp(handle, { clientX: 150 });
    expect(onend).toHaveBeenCalledWith(350, true);
  });

  it("y_uses_clientY", async () => {
    const { handle, onend } = setup({ width: 200, axis: "y" });
    expect(handle.getAttribute("aria-orientation")).toBe("horizontal");
    await fireEvent.pointerDown(handle, { clientY: 100 });
    await fireEvent.pointerUp(handle, { clientY: 60 });
    expect(onend).toHaveBeenCalledWith(160, true);
  });

  it("reverse_grows_toward_list", async () => {
    const { handle, onend } = setup({ width: 200, axis: "y", reverse: true });
    await fireEvent.pointerDown(handle, { clientY: 100 });
    await fireEvent.pointerUp(handle, { clientY: 60 });
    expect(onend).toHaveBeenCalledWith(240, true);
  });

  it("drag_blocks_selection_everywhere", async () => {
    const { handle } = setup({ width: 200 });
    const down = new PointerEvent("pointerdown", { clientX: 100, bubbles: true, cancelable: true });
    handle.dispatchEvent(down);
    // no native selection gesture starts from the handle
    expect(down.defaultPrevented).toBe(true);
    // `.selectable` areas opt back into selection, so the block must reach them too
    expect(document.body.classList.contains("resizing")).toBe(true);
    await fireEvent.pointerUp(handle, { clientX: 120 });
    expect(document.body.classList.contains("resizing")).toBe(false);
  });

  it("unmount_mid_drag_unblocks_selection", async () => {
    const { handle } = setup({ width: 200 });
    await fireEvent.pointerDown(handle, { clientX: 100 });
    cleanup();
    expect(document.body.classList.contains("resizing")).toBe(false);
    expect(document.body.style.userSelect).toBe("");
  });

  it("dblclick_resets", async () => {
    const { handle, onreset } = setup({ width: 200 });
    await fireEvent.dblClick(handle);
    expect(onreset).toHaveBeenCalledTimes(1);
  });
});
