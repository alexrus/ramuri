import { describe, expect, it } from "vitest";
import type { RepoActivity } from "../generated/RepoActivity";
import type { RepoInfo } from "../generated/RepoInfo";
import { activeCardRepoIds, insertAt, normalizeOrder, orderedSections, reorder } from "./order";

const repo = (id: number): RepoInfo => ({ id, root: `/r/${id}`, name: `r${id}`, identity: null, parent: null });
const A = 1, x = 2, B = 3, y = 4, C = 5;

describe("order", () => {
  it("reorder_before_kth_in_section", () => {
    expect(reorder([A, x, B, y, C], [A, B, C], C, 0)).toEqual([C, A, x, B, y]);
  });

  it("reorder_other_section_untouched", () => {
    const out = reorder([A, x, B, y, C], [x, y], y, 0);
    expect(out).toEqual([A, y, x, B, C]);
    expect(out.filter((i) => [A, B, C].includes(i))).toEqual([A, B, C]);
  });

  it("reorder_to_end_goes_after_last", () => {
    expect(reorder([A, x, B, y, C], [A, B, C], A, 2)).toEqual([x, B, y, C, A]);
  });

  it("order_appends_new_drops_removed", () => {
    expect(normalizeOrder([3, 1, 9], [repo(1), repo(2), repo(3)])).toEqual([3, 1, 2]);
  });

  it("sections_split_by_activity_unknown_is_active", () => {
    const acts: Record<number, RepoActivity> = { 2: { kind: "inactive" }, 1: { kind: "active", reasons: [], until: null } };
    const r = orderedSections([repo(1), repo(2), repo(3)], [3, 2, 1], (id) => acts[id]);
    expect(r.active.map((i) => i.id)).toEqual([3, 1]);
    expect(r.inactive.map((i) => i.id)).toEqual([2]);
  });

  it("order_skips_children", () => {
    const child: RepoInfo = { ...repo(9), parent: 1 };
    const repos = [repo(1), child, repo(2)];
    expect(normalizeOrder([9, 2], repos)).toEqual([2, 1]);
    const r = orderedSections(repos, [9, 1, 2], () => undefined);
    expect(r.active.map((i) => i.id)).toEqual([1, 2]);
    expect(r.inactive).toEqual([]);
  });

  it("insert_at_before_kth", () => {
    expect(insertAt([1, 2, 3], [1, 2, 3], [9, 8], 1)).toEqual([1, 9, 8, 2, 3]);
  });
  it("insert_at_end_of_section", () => {
    expect(insertAt([1, 2, 3, 4], [1, 2], [9], 5)).toEqual([1, 2, 9, 3, 4]);
  });
  it("insert_at_ids_already_in_order", () => {
    expect(insertAt([1, 2, 9, 3], [1, 2, 9, 3], [9], 0)).toEqual([9, 1, 2, 3]);
  });
  it("insert_at_empty_section_appends", () => {
    expect(insertAt([4, 5], [], [9], 0)).toEqual([4, 5, 9]);
  });
  it("insert_at_skips_other_section", () => {
    // 2 is inactive; active section is [1, 3]
    expect(insertAt([1, 2, 3], [1, 3], [9], 1)).toEqual([1, 2, 9, 3]);
  });
});

describe("activeCardRepoIds", () => {
  it("active_cards_and_their_worktrees_only", () => {
    const child = (id: number, parent: number): RepoInfo => ({ ...repo(id), parent });
    const all = [repo(1), child(11, 1), repo(2), child(21, 2)];
    const acts: Record<number, RepoActivity> = { 1: { kind: "active", reasons: [], until: null }, 2: { kind: "inactive" } };
    expect(activeCardRepoIds(all, [], (id) => acts[id]).sort((a, b) => a - b)).toEqual([1, 11]);
  });
});
