// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/svelte";
import { tick } from "svelte";
import BranchMenu from "./BranchMenu.svelte";

const items = [{ id: "switch", label: "Switch" }] as never;

beforeEach(() => {
  vi.stubGlobal("innerWidth", 1000);
  vi.stubGlobal("innerHeight", 800);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
    width: 236,
    height: 150,
    top: 0,
    left: 0,
    right: 236,
    bottom: 150,
    x: 0,
    y: 0,
    toJSON() {},
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function menuAt(x: number, y: number) {
  const { container } = render(BranchMenu, { title: "b", items, x, y, onPick: () => {}, onClose: () => {} });
  await tick();
  return container.querySelector<HTMLElement>(".ctx")!;
}

describe("BranchMenu", () => {
  it("keeps_position_when_it_fits", async () => {
    const el = await menuAt(100, 100);
    expect(el.style.left).toBe("100px");
    expect(el.style.top).toBe("100px");
  });

  it("clamps_to_window_edges", async () => {
    const el = await menuAt(990, 790);
    expect(el.style.left).toBe("760px");
    expect(el.style.top).toBe("646px");
  });
});
