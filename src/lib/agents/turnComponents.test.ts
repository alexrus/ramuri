// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { AgentEvent } from "../generated/AgentEvent";
import type { SubagentInfo } from "../generated/SubagentInfo";
import ToolLine from "./ToolLine.svelte";
import TurnLanes from "./TurnLanes.svelte";
import TurnSteps from "./TurnSteps.svelte";
import { subagentLine } from "./logic";
import type { Range, Step } from "./turn";

afterEach(cleanup);

const T = (hm: string) => `2026-11-28T${hm}:00Z`;
const ev = (at: string, tool: string | null, target: string | null, pending = false): AgentEvent => ({
  at: T(at),
  kind: tool ? "tool" : "text",
  text: tool ? `${tool} ${target}` : "words",
  pending,
  tool,
  target,
});
const RANGE: Range = { start: Date.parse(T("11:40")), end: Date.parse(T("12:00")) };
const step = (at: string, title: string, tools: AgentEvent[] = []): Step => ({ title, at: T(at), tools });
const sub = (over: Partial<SubagentInfo> = {}): SubagentInfo => ({
  agentId: "abc1234",
  description: "Find callers",
  agentType: null,
  model: null,
  background: null,
  state: "done",
  startedAt: T("11:45"),
  finishedAt: T("11:50"),
  steps: 3,
  lastStepAt: T("11:50"),
  current: null,
  recent: [],
  stepTimes: [T("11:46")],
  ...over,
});
const lanes = (over: Record<string, unknown> = {}) =>
  render(TurnLanes, {
    steps: [step("11:40", "A"), step("11:50", "B")],
    activity: [],
    subagents: [],
    range: RANGE,
    dropped: false,
    tone: "working",
    highlighted: null,
    cwd: "/w/shop",
    ...over,
  });

describe("ToolLine", () => {
  it("spins while pending, else shows its kind's icon", () => {
    const a = render(ToolLine, { event: ev("11:40", "Bash", "ls", true), cwd: "/w" });
    expect(a.container.querySelector("svg.spin")).not.toBeNull();
    cleanup();
    const b = render(ToolLine, { event: ev("11:40", "Read", "/w/a.ts"), cwd: "/w" });
    expect(b.container.querySelector("svg.spin")).toBeNull();
    expect(b.container.querySelector("svg")).not.toBeNull();
  });
  it("shows the note and the full target", () => {
    const { container } = render(ToolLine, {
      event: ev("11:40", "Read", "/w/shop/src/a.ts"),
      cwd: "/w/shop",
      note: "running, or waiting for permission",
    });
    expect(screen.getByText("running, or waiting for permission")).toBeTruthy();
    expect(screen.getByText("src/a.ts")).toBeTruthy();
    expect(container.querySelector("[title='/w/shop/src/a.ts']")).not.toBeNull();
  });
});

describe("TurnLanes", () => {
  it("shows only the main lane without subagents", () => {
    const { container } = lanes();
    expect(container.querySelectorAll(".lane:not(.ax)")).toHaveLength(1);
    expect(screen.getByText("Main agent")).toBeTruthy();
  });
  it("draws one tick per main tool, by kind", () => {
    const { container } = lanes({
      activity: [
        ev("11:41", "Read", "/w/a"),
        ev("11:42", "Grep", "x"),
        ev("11:43", "Write", "/w/b"),
        ev("11:44", "Edit", "/w/c"),
        ev("11:45", "Bash", "ls"),
        ev("11:46", "Agent", "d"),
        ev("11:47", null, null),
      ],
    });
    const ticks = [...container.querySelectorAll(".lane:not(.ax) .tk")];
    expect(ticks.map((t) => ["read", "edit", "run", "other"].find((k) => t.classList.contains(k)))).toEqual(["read", "read", "edit", "edit", "run", "other"]);
    expect(ticks[4].getAttribute("title")).toContain("ls");
  });
  it("marks the highlighted step's range", () => {
    const { container } = lanes({ highlighted: 1 });
    const band = container.querySelector(".band") as HTMLElement;
    expect(band.style.left).toBe("50%");
    expect(band.style.width).toBe("50%");
    cleanup();
    expect(lanes({ highlighted: null }).container.querySelector(".band")).toBeNull();
  });
  it("states a cut-off start", () => {
    lanes({ dropped: true });
    expect(screen.getByText("Earlier activity is not shown")).toBeTruthy();
    cleanup();
    lanes({ dropped: false });
    expect(screen.queryByText("Earlier activity is not shown")).toBeNull();
  });
  it("describes a finished subagent on focus", () => {
    const s = sub();
    lanes({ subagents: [s] });
    const name = screen.getByText("Find callers");
    expect(name.getAttribute("tabindex")).toBe("0");
    const tip = document.getElementById(name.getAttribute("aria-describedby")!)!;
    expect(tip.textContent).toBe(subagentLine(s, new Date()));
    expect(tip.textContent).toContain("done in");
  });
});

describe("TurnSteps", () => {
  const steps = [step("11:40", "First", [ev("11:41", "Read", "/w/a")]), step("11:50", "Second", [ev("11:51", "Bash", "ls")]), step("11:55", "Bare")];
  const props = (over: Record<string, unknown> = {}) => ({ steps, current: 0, cwd: "/w", onhighlight: vi.fn(), ...over });
  it("shows number, title, summary and time", () => {
    const { container } = render(TurnSteps, props());
    const first = container.querySelectorAll(".s")[0];
    expect(first.textContent).toContain("1");
    expect(first.textContent).toContain("First");
    expect(first.textContent).toContain("Read 1 file");
    expect(first.querySelector(".fnt")?.textContent).toMatch(/\d{1,2}:\d{2}/);
  });
  it("opens only the current step, and follows it", async () => {
    const { container, rerender } = render(TurnSteps, props());
    const open = () => [...container.querySelectorAll("details")].map((d) => d.open);
    expect(open()).toEqual([true, false]);
    await rerender(props({ current: 1 }));
    expect(open()).toEqual([false, true]);
  });
  it("reports hover and focus", async () => {
    const p = props();
    const { container } = render(TurnSteps, p);
    const s0 = container.querySelectorAll(".s")[0];
    await fireEvent.mouseEnter(s0);
    expect(p.onhighlight).toHaveBeenLastCalledWith(0);
    await fireEvent.mouseLeave(s0);
    expect(p.onhighlight).toHaveBeenLastCalledWith(null);
    await fireEvent.focusIn(s0);
    expect(p.onhighlight).toHaveBeenLastCalledWith(0);
    await fireEvent.focusOut(s0);
    expect(p.onhighlight).toHaveBeenLastCalledWith(null);
  });
  it("has no details for a step without tools", () => {
    const { container } = render(TurnSteps, props());
    expect(container.querySelectorAll(".s")[2].querySelector("details")).toBeNull();
  });
});
