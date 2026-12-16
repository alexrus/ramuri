import type { AgentDetail } from "../generated/AgentDetail";
import type { AgentEvent } from "../generated/AgentEvent";
import type { AgentInfo } from "../generated/AgentInfo";
import type { SubagentInfo } from "../generated/SubagentInfo";
import { clockTime } from "./logic";

export type ToolKind = "read" | "search" | "edit" | "create" | "run" | "other";
export type Step = { title: string; at: string; tools: AgentEvent[] };
/** Epoch ms; `end > start`. */
export type Range = { start: number; end: number };
/** `from`, `to` and `ticks` are percents of the range, 0-100. */
export type Lane = { sub: SubagentInfo; from: number; to: number; ticks: number[] };
/** `n` is the 1-based step number. */
/** `end`: the label would run past the right edge, so it ends at `left` instead of starting there. */
export type AxisLabel = { n: number; at: string; left: number; end: boolean };

const KINDS: Record<string, ToolKind> = {
  Read: "read",
  Grep: "search",
  Glob: "search",
  WebSearch: "search",
  WebFetch: "search",
  Edit: "edit",
  MultiEdit: "edit",
  NotebookEdit: "edit",
  Write: "create",
  Bash: "run",
};

export const toolKind = (e: AgentEvent): ToolKind => (e.tool && KINDS[e.tool]) || "other";

/** The path under `cwd`; anything else stays as it is. */
export function relPath(path: string, cwd: string): string {
  const dir = cwd.replace(/\/+$/, "");
  return dir && path.startsWith(`${dir}/`) ? path.slice(dir.length + 1) : path;
}

export function toolLabel(e: AgentEvent, cwd: string): string {
  if (!e.target) return e.text;
  const kind = toolKind(e);
  if (kind === "read" || kind === "edit" || kind === "create") return relPath(e.target, cwd);
  const one = e.target.split(/\s+/).filter(Boolean).join(" ");
  return e.tool === "Agent" || e.tool === "Task" ? `Agent: ${one}` : one;
}

/** Each text starts a step; tools before the first text form "Started working". */
export function groupSteps(activity: AgentEvent[], done: boolean): Step[] {
  const steps: Step[] = [];
  for (const e of activity) {
    if (e.kind === "text") {
      steps.push({ title: e.text, at: e.at, tools: [] });
    } else {
      if (steps.length === 0) steps.push({ title: "Started working", at: e.at, tools: [] });
      steps[steps.length - 1].tools.push(e);
    }
  }
  // A finished turn shows its last message as the result, not as a step.
  const last = steps.at(-1);
  if (done && last && last.tools.length === 0 && activity.at(-1)?.kind === "text") steps.pop();
  return steps;
}

const WORDS: [ToolKind, string, string, boolean][] = [
  ["read", "read", "file", true],
  ["search", "searched", "time", false],
  ["edit", "edited", "file", true],
  ["create", "created", "file", true],
  ["run", "ran", "command", false],
  ["other", "used", "other tool", false],
];

/** "Read 3 files, ran 1 command". Files count once however often they are touched. */
export function stepSummary(tools: AgentEvent[]): string {
  const parts: string[] = [];
  for (const [kind, verb, noun, byTarget] of WORDS) {
    const of = tools.filter((t) => toolKind(t) === kind);
    const n = byTarget ? new Set(of.map((t, i) => t.target ?? `#${i}`)).size : of.length;
    if (n > 0) parts.push(`${verb} ${n} ${noun}${n > 1 ? "s" : ""}`);
  }
  const s = parts.join(", ");
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/** A time before 2000 is a missing timestamp (recorded as 1970). */
const VALID_AFTER = Date.parse("2000-01-01T00:00:00Z");
const valid = (iso: string | null | undefined): number | null => {
  const t = iso ? Date.parse(iso) : NaN;
  return t > VALID_AFTER ? t : null;
};

/** Prompt to now while the agent works, to its last entry when done; `null` without any time. */
export function turnRange(d: AgentDetail, a: AgentInfo, now: Date): Range | null {
  const times = d.activity.map((e) => valid(e.at)).filter((t): t is number => t !== null);
  const first = times.length ? Math.min(...times) : null;
  const start = d.activityDropped ? (first ?? valid(d.promptAt)) : (valid(d.promptAt) ?? first);
  if (start === null) return null;
  let end = a.state === "done" ? (valid(a.lastEntryAt) ?? now.getTime()) : now.getTime();
  if (times.length) end = Math.max(end, ...times);
  return { start, end: end > start ? end : start + 1000 };
}

export function percent(at: string, r: Range): number {
  const t = Date.parse(at);
  if (Number.isNaN(t)) return 0;
  return Math.min(100, Math.max(0, ((t - r.start) / (r.end - r.start)) * 100));
}

const pct = (t: number, r: Range) => percent(new Date(t).toISOString(), r);

/** Subagents whose run overlaps the range, by start time. */
export function subagentLanes(subs: SubagentInfo[], r: Range): Lane[] {
  const running = (s: SubagentInfo) => s.state === "running" || s.state === "needsPermission";
  return subs
    .map((sub) => {
      const start = valid(sub.startedAt) ?? valid(sub.stepTimes[0]) ?? r.start;
      const end = running(sub) ? r.end : (valid(sub.finishedAt) ?? valid(sub.lastStepAt) ?? start);
      return { sub, start, end };
    })
    .filter((x) => x.start < r.end && x.end > r.start)
    .sort((x, y) => x.start - y.start)
    .map(({ sub, start, end }) => ({
      sub,
      from: pct(start, r),
      to: pct(end, r),
      ticks: sub.stepTimes
        .map((t) => Date.parse(t))
        .filter((t) => t >= r.start && t <= r.end)
        .map((t) => pct(t, r)),
    }));
}

const MIN_LABEL_GAP = 9;

/**
 * Step numbers and times for the axis. `minGap` is the room one label needs, in percent of the track;
 * a label closer than that to the last one kept is skipped. A label too near the right edge ends at its
 * time instead, and needs twice the room.
 */
export function axisLabels(steps: Step[], r: Range, minGap = MIN_LABEL_GAP): AxisLabel[] {
  const out: AxisLabel[] = [];
  steps.forEach((s, i) => {
    const left = percent(s.at, r);
    const end = left > 100 - minGap;
    const prev = out[out.length - 1];
    if (!prev || left - prev.left >= (end ? 2 * minGap : minGap)) {
      out.push({ n: i + 1, at: clockTime(s.at), left, end });
    }
  });
  return out;
}
