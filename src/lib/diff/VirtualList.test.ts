// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { createRawSnippet, tick } from "svelte";
import VirtualList from "./VirtualList.svelte";

const row = createRawSnippet((i: () => number) => ({
  render: () => `<span data-row="${i()}">row ${i()}</span>`,
}));

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function stubViewport(h: number) {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(h);
}

describe("VirtualList", () => {
  it("renders window plus overscan and moves on scroll", async () => {
    stubViewport(200);
    const { container } = render(VirtualList, { count: 1000, rowHeight: 20, overscan: 5, row });
    await tick();
    const ids = () => [...container.querySelectorAll("[data-row]")].map((e) => Number(e.getAttribute("data-row")));
    expect(ids()[0]).toBe(0);
    expect(ids().length).toBe(10 + 5);
    const scroller = container.querySelector(".scroller") as HTMLElement;
    scroller.scrollTop = 2000;
    await fireEvent.scroll(scroller);
    expect(ids()[0]).toBe(100 - 5);
    expect(ids().at(-1)).toBe(100 + 10 + 5 - 1);
  });

  it("onEnd fires when the last row renders", async () => {
    stubViewport(200);
    const onEnd = vi.fn();
    const { container } = render(VirtualList, { count: 30, rowHeight: 20, overscan: 2, row, onEnd });
    await tick();
    expect(onEnd).not.toHaveBeenCalled();
    const scroller = container.querySelector(".scroller") as HTMLElement;
    scroller.scrollTop = 400;
    await fireEvent.scroll(scroller);
    expect(onEnd).toHaveBeenCalled();
  });
});

describe("VirtualList scrollToIndex", () => {
  it("scroll_inset_bottom", async () => {
    stubViewport(600);
    const { container, rerender } = render(VirtualList, {
      count: 100,
      rowHeight: 30,
      row,
      scrollToIndex: null,
      endInset: 300,
    });
    await tick();
    const scroller = container.querySelector(".scroller") as HTMLElement;
    const spacer = container.querySelector(".spacer") as HTMLElement;
    // 100 rows * 30 px, plus the inset
    expect(spacer.style.height).toBe("3300px");
    await rerender({ scrollToIndex: 50 });
    await tick();
    // centered within the 300 px left above the inset
    expect(scroller.scrollTop).toBe(50 * 30 - (300 - 30) / 2);
    expect(scroller.scrollTop).toBe(1365);
  });

  it("VirtualList scrollToIndex scrolls the row into view", async () => {
    stubViewport(200);
    const { container, rerender } = render(VirtualList, {
      count: 1000,
      rowHeight: 20,
      overscan: 5,
      row,
      scrollToIndex: null,
    });
    await tick();
    const scroller = container.querySelector(".scroller") as HTMLElement;
    const ids = () => [...container.querySelectorAll("[data-row]")].map((e) => Number(e.getAttribute("data-row")));
    expect(scroller.scrollTop).toBe(0);
    await rerender({ scrollToIndex: 500 });
    await tick();
    // centered: 500 * 20 - (200 - 20) / 2
    expect(scroller.scrollTop).toBe(9910);
    expect(ids()).toContain(500);
    // null never scrolls
    scroller.scrollTop = 0;
    await fireEvent.scroll(scroller);
    await rerender({ scrollToIndex: null });
    await tick();
    expect(scroller.scrollTop).toBe(0);
    await rerender({ scrollToIndex: 3 });
    await tick();
    // near the top it cannot center: clamps at 0
    expect(scroller.scrollTop).toBe(0);
    expect(ids()).toContain(3);
  });
});

describe("VirtualList onRange", () => {
  it("onRange_reports_window_and_follows_scroll", async () => {
    stubViewport(200);
    const onRange = vi.fn();
    const { container } = render(VirtualList, { count: 1000, rowHeight: 20, overscan: 5, row, onRange });
    await tick();
    expect(onRange).toHaveBeenLastCalledWith(0, 15);
    const scroller = container.querySelector(".scroller") as HTMLElement;
    scroller.scrollTop = 2000;
    await fireEvent.scroll(scroller);
    expect(onRange).toHaveBeenLastCalledWith(95, 115);
    const calls = onRange.mock.calls.length;
    await fireEvent.scroll(scroller);
    expect(onRange.mock.calls.length).toBe(calls);
  });
});

describe("VirtualList measured", () => {
  function stubSlotHeight(h: () => number) {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return { height: this.classList.contains("slot") ? h() : 0 } as DOMRect;
    });
  }
  function stubWidth(w: () => number) {
    vi.spyOn(HTMLElement.prototype, "clientWidth", "get").mockImplementation(() => w());
  }
  const settle = async () => {
    for (let k = 0; k < 4; k++) await tick();
  };
  const spacerOf = (c: HTMLElement) => c.querySelector(".spacer") as HTMLElement;
  const idsOf = (c: HTMLElement) => [...c.querySelectorAll("[data-row]")].map((e) => Number(e.getAttribute("data-row")));

  it("measured mode uses reported heights", async () => {
    stubViewport(200);
    stubSlotHeight(() => 40);
    const { container } = render(VirtualList, { count: 100, rowHeight: 20, overscan: 0, row, measured: true });
    await settle();
    // only rows that were ever rendered are measured (0..4 at 40); the rest keep the 20px estimate
    expect(spacerOf(container).style.height).toBe(`${5 * 40 + 95 * 20}px`);
    const slot3 = container.querySelector('[data-row="3"]')!.parentElement as HTMLElement;
    expect(slot3.style.top).toBe("120px");
    expect(slot3.style.height).toBe("");
    expect(idsOf(container)).toEqual([0, 1, 2, 3, 4]);
  });

  it("measured spacer is full width", async () => {
    stubViewport(200);
    stubSlotHeight(() => 40);
    const { container } = render(VirtualList, { count: 10, rowHeight: 20, row, measured: true });
    await settle();
    // `.spacer.measured` sets `width: 100%` instead of `max-content`, so content can wrap
    expect(spacerOf(container).classList.contains("measured")).toBe(true);
  });

  it("clears heights on width change", async () => {
    stubViewport(200);
    let h = 40;
    let w = 300;
    stubSlotHeight(() => h);
    stubWidth(() => w);
    const { container } = render(VirtualList, { count: 100, rowHeight: 20, overscan: 0, row, measured: true });
    await settle();
    expect(spacerOf(container).style.height).toBe("2100px");
    h = 50;
    w = 500;
    await fireEvent.scroll(container.querySelector(".scroller") as HTMLElement);
    await settle();
    // only the still-mounted rows 0..4 are remeasured at 50; the rest fall back to 20
    expect(spacerOf(container).style.height).toBe(`${5 * 50 + 95 * 20}px`);
  });

  it("stays filled after switching to measured mid-scroll", async () => {
    stubViewport(200);
    stubSlotHeight(() => 40);
    const { container, rerender } = render(VirtualList, { count: 1000, rowHeight: 20, overscan: 0, row });
    await tick();
    const scroller = container.querySelector(".scroller") as HTMLElement;
    scroller.scrollTop = 1000;
    await fireEvent.scroll(scroller);
    await rerender({ measured: true });
    await settle();
    expect(idsOf(container)[0]).toBe(50);
  });
});

describe("VirtualList measured invalidation and anchoring", () => {
  function stubSlotHeight(h: () => number) {
    vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      return { height: this.classList.contains("slot") ? h() : 0 } as DOMRect;
    });
  }
  const settle = async () => {
    for (let k = 0; k < 4; k++) await tick();
  };
  const idsOf = (c: HTMLElement) => [...c.querySelectorAll("[data-row]")].map((e) => Number(e.getAttribute("data-row")));

  it("remeasures mounted rows when the row count changes", async () => {
    stubViewport(200);
    stubSlotHeight(() => 40);
    const { container, rerender } = render(VirtualList, { count: 100, rowHeight: 20, overscan: 0, row, measured: true });
    await settle();
    await rerender({ count: 101 });
    await settle();
    const slot3 = container.querySelector('[data-row="3"]')!.parentElement as HTMLElement;
    // still-mounted wrapped rows keep their real height instead of the 20px estimate
    expect(slot3.style.top).toBe("120px");
  });

  it("keeps the top row when switching from measured to fixed", async () => {
    stubViewport(200);
    stubSlotHeight(() => 40);
    const { container, rerender } = render(VirtualList, { count: 1000, rowHeight: 20, overscan: 0, row, measured: true });
    await settle();
    const scroller = container.querySelector(".scroller") as HTMLElement;
    for (let y = 200; y <= 2000; y += 200) {
      scroller.scrollTop = y;
      await fireEvent.scroll(scroller);
      await settle();
    }
    expect(idsOf(container)[0]).toBe(50);
    await rerender({ measured: false });
    await settle();
    expect(scroller.scrollTop).toBe(1000);
    expect(idsOf(container)[0]).toBe(50);
  });

  it("keeps the top row when rows above it get measured", async () => {
    stubViewport(200);
    stubSlotHeight(() => 40);
    const { container } = render(VirtualList, { count: 1000, rowHeight: 20, overscan: 5, row, measured: true });
    await settle();
    const scroller = container.querySelector(".scroller") as HTMLElement;
    scroller.scrollTop = 2000; // row 100 at the 20px estimate
    await fireEvent.scroll(scroller);
    await settle();
    // overscan rows 95..99 measured at 40 above the anchor: scroll shifts by their growth
    expect(scroller.scrollTop).toBe(2100);
  });
});
