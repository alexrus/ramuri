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
