// @vitest-environment jsdom
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { dragReorder } from "./dragReorder";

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

function setup(onDrop = vi.fn()) {
  const node = document.createElement("div");
  for (const id of [1, 2, 3]) {
    const row = document.createElement("div");
    row.dataset.repoId = String(id);
    // like a browser, the rect follows the placeholder's temporary shift
    row.getBoundingClientRect = () => {
      const top = (id - 1) * 40 + Number(row.dataset.dropShift ?? 0);
      return { top, height: 40, bottom: top + 40, left: 0, right: 100, width: 100 } as DOMRect;
    };
    node.appendChild(row);
  }
  document.body.appendChild(node);
  const action = dragReorder(node, { ids: () => [1, 2, 3], onDrop });
  return { node, onDrop, action, row: (id: number) => node.children[id - 1] as HTMLElement };
}

const ptr = (type: string, y: number) => new PointerEvent(type, { clientY: y, bubbles: true, button: 0 });

afterEach(() => (document.body.innerHTML = ""));

describe("dragReorder", () => {
  it("ignores movement under the 4px threshold", () => {
    const { row, onDrop } = setup();
    row(3).dispatchEvent(ptr("pointerdown", 100));
    window.dispatchEvent(ptr("pointermove", 98));
    window.dispatchEvent(ptr("pointerup", 98));
    expect(onDrop).not.toHaveBeenCalled();
  });

  it("drops the third row above the first as index 0 and shows a marker meanwhile", () => {
    const { node, row, onDrop } = setup();
    row(3).dispatchEvent(ptr("pointerdown", 100));
    window.dispatchEvent(ptr("pointermove", 5));
    expect(node.querySelector(".drop-marker")).not.toBeNull();
    window.dispatchEvent(ptr("pointerup", 5));
    expect(onDrop).toHaveBeenCalledWith(3, 0);
    expect(node.querySelector(".drop-marker")).toBeNull();
  });

  it("drops the first row below the last as the end index", () => {
    const { row, onDrop } = setup();
    row(1).dispatchEvent(ptr("pointerdown", 10));
    window.dispatchEvent(ptr("pointermove", 118));
    window.dispatchEvent(ptr("pointerup", 118));
    expect(onDrop).toHaveBeenCalledWith(1, 2);
  });

  it("starts a drag from a name button", () => {
    const { row, onDrop } = setup();
    const b = document.createElement("button");
    row(3).appendChild(b);
    b.dispatchEvent(ptr("pointerdown", 100));
    window.dispatchEvent(ptr("pointermove", 5));
    window.dispatchEvent(ptr("pointerup", 5));
    expect(onDrop).toHaveBeenCalledWith(3, 0);
  });

  it("swallows the click that follows a drag", () => {
    const { node, row } = setup();
    const b = document.createElement("button");
    row(3).appendChild(b);
    const onClick = vi.fn();
    b.addEventListener("click", onClick);
    b.dispatchEvent(ptr("pointerdown", 100));
    window.dispatchEvent(ptr("pointermove", 5));
    window.dispatchEvent(ptr("pointerup", 5));
    b.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(onClick).not.toHaveBeenCalled();
    expect(node.querySelector(".drop-marker")).toBeNull();
  });

  it("pointercancel clears the marker and drops nothing", () => {
    const { node, row, onDrop } = setup();
    row(3).dispatchEvent(ptr("pointerdown", 100));
    window.dispatchEvent(ptr("pointermove", 5));
    expect(node.querySelector(".drop-marker")).not.toBeNull();
    window.dispatchEvent(ptr("pointercancel", 5));
    expect(node.querySelector(".drop-marker")).toBeNull();
    window.dispatchEvent(ptr("pointerup", 5));
    expect(onDrop).not.toHaveBeenCalled();
  });

  it("does not start a drag from a data-no-drag element and never sets draggable", () => {
    const { node, row, onDrop } = setup();
    const b = document.createElement("button");
    b.dataset.noDrag = "";
    row(2).appendChild(b);
    b.dispatchEvent(ptr("pointerdown", 50));
    window.dispatchEvent(ptr("pointermove", 90));
    window.dispatchEvent(ptr("pointerup", 90));
    expect(onDrop).not.toHaveBeenCalled();
    expect(node.querySelector("[draggable]")).toBeNull();
  });
});
