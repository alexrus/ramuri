import { describe, expect, it } from "vitest";
import type { AgentDetail } from "../generated/AgentDetail";
import type { AgentEvent } from "../generated/AgentEvent";
import type { AgentInfo } from "../generated/AgentInfo";
import type { SubagentInfo } from "../generated/SubagentInfo";
import {
  axisLabels,
  groupSteps,
  percent,
  relPath,
  stepSummary,
  subagentLanes,
  toolKind,
  toolLabel,
  turnRange,
  type Range,
} from "./turn";

const T = (hm: string) => `2026-11-28T${hm}:00Z`;
const ms = (hm: string) => Date.parse(T(hm));
const text = (at: string, s: string): AgentEvent => ({
  at: T(at),
  kind: "text",
  text: s,
  pending: false,
  tool: null,
  target: null,
});
const tool = (at: string, name: string | null, target: string | null, pending = false): AgentEvent => ({
  at: T(at),
  kind: "tool",
  text: `${name} ${target}`,
  pending,
  tool: name,
  target,
});
const RANGE: Range = { start: ms("11:40"), end: ms("12:00") };

const info = (over: Partial<AgentInfo> = {}) => ({ state: "working", lastEntryAt: null, ...over }) as AgentInfo;
const det = (over: Partial<AgentDetail> = {}) =>
  ({ promptAt: T("11:40"), activity: [], activityDropped: false, ...over }) as AgentDetail;
const sub = (over: Partial<SubagentInfo> = {}) =>
  ({
    agentId: "a",
    description: "d",
    state: "done",
    startedAt: null,
    finishedAt: null,
    lastStepAt: null,
    stepTimes: [],
    steps: 0,
    ...over,
  }) as SubagentInfo;

describe("toolKind", () => {
  it("maps tools to kinds", () => {
    const k = (n: string | null) => toolKind(tool("11:40", n, "x"));
    expect(k("Read")).toBe("read");
    for (const n of ["Grep", "Glob", "WebSearch", "WebFetch"]) expect(k(n)).toBe("search");
    for (const n of ["Edit", "MultiEdit", "NotebookEdit"]) expect(k(n)).toBe("edit");
    expect(k("Write")).toBe("create");
    expect(k("Bash")).toBe("run");
    expect(k("Agent")).toBe("other");
    expect(k(null)).toBe("other");
  });
});

describe("relPath", () => {
  it("strips the cwd only on a directory boundary", () => {
    expect(relPath("/w/shop/src/a.ts", "/w/shop")).toBe("src/a.ts");
    expect(relPath("/w/shop/src/a.ts", "/w/shop/")).toBe("src/a.ts");
    expect(relPath("/w/shop-wt/a.ts", "/w/shop")).toBe("/w/shop-wt/a.ts");
    expect(relPath("src/a.ts", "/w/shop")).toBe("src/a.ts");
  });
});

describe("toolLabel", () => {
  it("shows what the tool works on", () => {
    expect(toolLabel(tool("11:40", "Read", "/w/shop/src/a.ts"), "/w/shop")).toBe("src/a.ts");
    expect(toolLabel(tool("11:40", "Bash", "npm test"), "/w/shop")).toBe("npm test");
    expect(toolLabel(tool("11:40", "Grep", "foo"), "/w/shop")).toBe("foo");
    expect(toolLabel(tool("11:40", "Agent", "Find callers"), "/w/shop")).toBe("Agent: Find callers");
  });
  it("falls back to the event text", () => {
    const e = { ...tool("11:40", "TodoWrite", null), text: "TodoWrite" };
    expect(toolLabel(e, "/w")).toBe("TodoWrite");
  });
});

describe("groupSteps", () => {
  it("starts a step at each text", () => {
    const s = groupSteps(
      [text("11:40", "A"), tool("11:41", "Read", "a"), tool("11:42", "Bash", "ls"), text("11:43", "B"), tool("11:44", "Edit", "b")],
      false,
    );
    expect(s.map((x) => [x.title, x.at, x.tools.length])).toEqual([
      ["A", T("11:40"), 2],
      ["B", T("11:43"), 1],
    ]);
  });
  it("names tools before the first text", () => {
    const s = groupSteps([tool("11:40", "Read", "a"), text("11:41", "A")], false);
    expect(s.map((x) => x.title)).toEqual(["Started working", "A"]);
  });
  it("leaves the final message out of a finished turn", () => {
    const ev = [text("11:40", "A"), tool("11:41", "Read", "a"), text("11:42", "B")];
    expect(groupSteps(ev, false)).toHaveLength(2);
    expect(groupSteps(ev, true).map((x) => x.title)).toEqual(["A"]);
    expect(groupSteps([text("11:42", "B")], true)).toEqual([]);
  });
});

describe("stepSummary", () => {
  const r = (n: number) => Array.from({ length: n }, (_, i) => tool("11:40", "Read", `f${i}`));
  it("counts by kind", () => {
    expect(stepSummary([...r(3), tool("11:40", "Bash", "ls")])).toBe("Read 3 files, ran 1 command");
    expect(
      stepSummary([
        tool("11:40", "Read", "a"),
        tool("11:40", "Grep", "a"),
        tool("11:40", "Edit", "a"),
        tool("11:40", "Write", "b"),
        tool("11:40", "Bash", "a"),
        tool("11:40", "Agent", "a"),
      ]),
    ).toBe("Read 1 file, searched 1 time, edited 1 file, created 1 file, ran 1 command, used 1 other tool");
    expect(stepSummary([])).toBe("");
  });
  it("counts a file once", () => {
    expect(stepSummary([tool("11:40", "Edit", "/a"), tool("11:41", "Edit", "/a")])).toBe("Edited 1 file");
  });
});

describe("turnRange", () => {
  const now = new Date(T("12:00"));
  it("runs from the prompt to now while working", () => {
    expect(turnRange(det(), info(), now)).toEqual(RANGE);
  });
  it("ends at the last entry when done", () => {
    expect(turnRange(det(), info({ state: "done", lastEntryAt: T("11:55") }), now)).toEqual({
      start: ms("11:40"),
      end: ms("11:55"),
    });
  });
  it("starts at the oldest kept event when the start was dropped", () => {
    const d = det({ activityDropped: true, activity: [tool("11:46", "Read", "a")] });
    expect(turnRange(d, info(), now)?.start).toBe(ms("11:46"));
  });
  it("reaches a late event", () => {
    const d = det({ activity: [{ ...tool("12:00", "Read", "a"), at: "2026-11-28T12:00:20Z" }] });
    expect(turnRange(d, info(), now)?.end).toBe(ms("12:00") + 20_000);
  });
  it("is null without any time, and ignores 1970", () => {
    expect(turnRange(det({ promptAt: null }), info(), now)).toBeNull();
    const epoch = { ...tool("11:40", "Read", "a"), at: "1970-01-01T00:00:00Z" };
    expect(turnRange(det({ promptAt: null, activity: [epoch] }), info(), now)).toBeNull();
    const r = turnRange(det({ promptAt: null, activity: [epoch, tool("11:50", "Read", "a")] }), info(), now);
    expect(r?.start).toBe(ms("11:50"));
  });
  it("is one second wide at least", () => {
    const r = turnRange(det(), info(), new Date(T("11:40")));
    expect(r?.end).toBe(ms("11:40") + 1000);
  });
});

describe("percent", () => {
  it("clamps to the range", () => {
    expect(percent(T("11:50"), RANGE)).toBe(50);
    expect(percent(T("11:00"), RANGE)).toBe(0);
    expect(percent(T("13:00"), RANGE)).toBe(100);
  });
});

describe("subagentLanes", () => {
  it("keeps only overlapping subagents, by start", () => {
    const lanes = subagentLanes(
      [
        sub({ agentId: "old", startedAt: T("11:00"), finishedAt: T("11:30") }),
        sub({ agentId: "run", state: "running", startedAt: T("11:50") }),
        sub({ agentId: "mid", startedAt: T("11:30"), finishedAt: T("11:50") }),
      ],
      RANGE,
    );
    expect(lanes.map((l) => [l.sub.agentId, l.from, l.to])).toEqual([
      ["mid", 0, 50],
      ["run", 50, 100],
    ]);
  });
  it("leaves out ticks before the range", () => {
    const [l] = subagentLanes(
      [sub({ startedAt: T("11:30"), finishedAt: T("11:50"), stepTimes: [T("11:35"), T("11:45")] })],
      RANGE,
    );
    expect(l.ticks).toEqual([25]);
  });
  it("fills in missing times", () => {
    const [a] = subagentLanes([sub({ state: "running", stepTimes: [T("11:50")] })], RANGE);
    expect(a.from).toBe(50);
    const [b] = subagentLanes([sub({ state: "running" })], RANGE);
    expect(b.from).toBe(0);
    const [c] = subagentLanes([sub({ state: "stopped", startedAt: T("11:40"), lastStepAt: T("11:50") })], RANGE);
    expect(c.to).toBe(50);
  });
});

describe("axisLabels", () => {
  it("keeps labels apart and numbers real", () => {
    const steps = Array.from({ length: 40 }, (_, i) => ({
      title: `s${i}`,
      at: new Date(RANGE.start + i * 30_000).toISOString(),
      tools: [],
    }));
    const l = axisLabels(steps, RANGE);
    expect(l[0].n).toBe(1);
    for (let i = 1; i < l.length; i++) expect(l[i].left - l[i - 1].left).toBeGreaterThanOrEqual(9);
    expect(l.every((x) => x.n >= 1 && x.n <= 40)).toBe(true);
    expect(l[1].n).toBeGreaterThan(2);
  });
  it("widens the gap for a narrow track and right-aligns what would run past the end", () => {
    const steps = Array.from({ length: 20 }, (_, i) => ({
      title: `s${i}`,
      at: new Date(RANGE.start + i * 60_000).toISOString(),
      tools: [],
    }));
    const l = axisLabels(steps, RANGE, 30);
    for (let i = 1; i < l.length; i++) {
      expect(l[i].left - l[i - 1].left).toBeGreaterThanOrEqual(l[i].end ? 60 : 30);
    }
    expect(l.filter((x) => x.end).length).toBeLessThanOrEqual(1);
    expect(l.filter((x) => !x.end).every((x) => x.left <= 70)).toBe(true);
  });
});
