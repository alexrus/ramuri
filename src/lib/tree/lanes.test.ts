import { describe, expect, it } from "vitest";
import { emptyLanes, laneCount, layoutPage } from "./lanes";

const c = (sha: string, ...parents: string[]) => ({ sha, parents });

describe("layoutPage", () => {
  it("linear history stays in lane 0", () => {
    const { rows } = layoutPage([c("C", "B"), c("B", "A"), c("A")], emptyLanes);
    expect(rows.map((r) => r.lane)).toEqual([0, 0, 0]);
    expect(rows.map((r) => r.after)).toEqual([["B"], ["A"], []]);
  });

  it("fork and merge", () => {
    const { rows } = layoutPage(
      [c("M", "A", "B"), c("A", "R"), c("B", "R"), c("R")],
      emptyLanes,
    );
    const [m, a, b, r] = rows;
    expect(m.lane).toBe(0);
    expect(m.after).toEqual(["A", "B"]);
    expect(a.lane).toBe(0);
    expect(a.after).toEqual(["R", "B"]);
    expect(b.lane).toBe(1);
    expect(b.after).toEqual(["R", "R"]);
    expect(r.lane).toBe(0);
    expect(r.before).toEqual(["R", "R"]);
    expect(r.after).toEqual([]);
  });

  it("octopus merge takes lanes 0,1,2", () => {
    const { rows } = layoutPage([c("O", "A", "B", "C")], emptyLanes);
    expect(rows[0].lane).toBe(0);
    expect(rows[0].after).toEqual(["A", "B", "C"]);
  });

  it("two branches converging on the same parent free the second slot", () => {
    const { rows } = layoutPage(
      [c("X", "P"), c("Y", "P"), c("P", "Q")],
      emptyLanes,
    );
    expect(rows.map((r) => r.lane)).toEqual([0, 1, 0]);
    expect(rows.map((r) => r.after)).toEqual([["P"], ["P", "P"], ["Q"]]);
  });

  it("root commit leaves a null slot that is reused", () => {
    const { rows } = layoutPage(
      [c("T1", "R1"), c("T2", "R2"), c("R1"), c("T3", "R3")],
      emptyLanes,
    );
    expect(rows.map((r) => r.lane)).toEqual([0, 1, 0, 0]);
    expect(rows[2].after).toEqual([null, "R2"]);
    expect(rows[3].before).toEqual([null, "R2"]);
    expect(rows[3].after).toEqual(["R3", "R2"]);
  });

  it("page boundary in the middle of a merge", () => {
    const all = [c("M", "A", "B"), c("A", "R"), c("B", "R"), c("R")];
    const whole = layoutPage(all, emptyLanes).rows;
    const p1 = layoutPage(all.slice(0, 2), emptyLanes);
    const p2 = layoutPage(all.slice(2), p1.state);
    expect([...p1.rows, ...p2.rows]).toEqual(whole);
  });

  it("parent never loaded", () => {
    const { rows, state } = layoutPage([c("B", "A")], emptyLanes);
    expect(rows[0].after).toEqual(["A"]);
    expect(state.slots).toEqual(["A"]);
  });

  it("does not mutate the input state", () => {
    const input = { slots: ["X", null, "Y"] as (string | null)[] };
    const snapshot = JSON.parse(JSON.stringify(input));
    layoutPage([c("X", "Z"), c("Y")], input);
    expect(input).toEqual(snapshot);
    expect(emptyLanes.slots).toEqual([]);
  });
});

describe("laneCount", () => {
  it("is max of before, after and lane + 1", () => {
    const { rows } = layoutPage([c("M", "A", "B"), c("A", "R")], emptyLanes);
    expect(laneCount(rows)).toBe(2);
    expect(laneCount([])).toBe(0);
  });
});
