import { describe, expect, it } from "vitest";
import { drawerBottom, drawerPx, drawerRight } from "./drawerSize.svelte";

describe("drawerSize", () => {
  it("defaults", () => {
    expect(drawerRight.default).toBe(0.78);
    expect(drawerRight.value).toBe(0.78);
    expect(drawerBottom.default).toBe(0.55);
  });
  it("fraction_of_container", () => {
    expect(drawerPx(0.7, 1000, 655)).toBe(700);
  });
  it("min_applies", () => {
    expect(drawerPx(0.3, 1000, 655)).toBe(655);
  });
  it("list_keeps_160_over_min", () => {
    expect(drawerPx(0.7, 700, 655)).toBe(540);
  });
  it("unknown_container_returns_min", () => {
    expect(drawerPx(0.7, 0, 200)).toBe(200);
  });
});
