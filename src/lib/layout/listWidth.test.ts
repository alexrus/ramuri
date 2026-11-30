import { describe, expect, it } from "vitest";
import {
  changesListWidth,
  clampListWidth,
  historyDetailsWidth,
  historyListWidth,
  treeDetailsWidth,
  treeListWidth,
} from "./listWidth.svelte";

describe("clampListWidth", () => {
  it("clamps_to_min", () => expect(clampListWidth(150, 1000, 200)).toBe(200));
  it("clamps_to_container_minus_details", () => expect(clampListWidth(900, 1000, 200)).toBe(680));
  it("no_max_when_container_unknown", () => expect(clampListWidth(900, 0, 200)).toBe(900));
  it("min_wins_when_container_too_small", () => expect(clampListWidth(300, 400, 200)).toBe(200));
  it("passes_through_in_range", () => expect(clampListWidth(420, 1000, 200)).toBe(420));
  it("custom_details_min", () => expect(clampListWidth(900, 1000, 200, 560)).toBe(440));
});

describe("list width defaults", () => {
  it("history_300_min_200", () => expect([historyListWidth.default, historyListWidth.min]).toEqual([300, 200]));
  it("history_details_335_min_335", () =>
    expect([historyDetailsWidth.default, historyDetailsWidth.min]).toEqual([335, 335]));
  it("changes_340_min_270", () => expect([changesListWidth.default, changesListWidth.min]).toEqual([340, 270]));
  it("tree_520_min_320", () => expect([treeListWidth.default, treeListWidth.min]).toEqual([520, 320]));
  it("tree_details_335_min_335", () => expect([treeDetailsWidth.default, treeDetailsWidth.min]).toEqual([335, 335]));
});
