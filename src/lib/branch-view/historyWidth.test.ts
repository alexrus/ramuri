import { describe, expect, it } from "vitest";
import { clampHistoryListWidth } from "./historyWidth.svelte";

describe("clampHistoryListWidth", () => {
  it("clamps_to_min", () => expect(clampHistoryListWidth(150, 1000)).toBe(200));
  it("clamps_to_container_minus_details", () => expect(clampHistoryListWidth(900, 1000)).toBe(680));
  it("no_max_when_container_unknown", () => expect(clampHistoryListWidth(900, 0)).toBe(900));
  it("min_wins_when_container_too_small", () => expect(clampHistoryListWidth(300, 400)).toBe(200));
  it("passes_through_in_range", () => expect(clampHistoryListWidth(420, 1000)).toBe(420));
});
