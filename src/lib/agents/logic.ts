import type { AgentInfo } from "../generated/AgentInfo";
import type { SubagentInfo } from "../generated/SubagentInfo";
import type { RepoId } from "../generated/RepoId";
import type { AgentHost } from "../generated/AgentHost";
import type { TerminalInfo } from "../generated/TerminalInfo";

/** Which not-working agents the list keeps (Agents settings checkboxes). */
export type ShowRule = { cacheWarm: boolean; open: boolean; desktop: boolean };

const ms = (iso: string) => new Date(iso).getTime();

export function isWaiting(a: AgentInfo): boolean {
  return a.state === "needsPermission" || a.state === "asksQuestion";
}

/**
 * How long a not-working Codex session shows after its last entry under "cache warm"
 * (Codex has no prompt cache to time); same as the backend's stale-after rule.
 */
export const CODEX_RECENT_MS = 30 * 60_000;

/**
 * Working agents always show. Others, unless hidden, show while the cache is warm,
 * or while their process runs (outside Claude Desktop, or in it), as each box allows.
 * Codex: waiting shows until closed (its `open` needs hooks); other states show under
 * "cache warm" for [CODEX_RECENT_MS] after the last entry, or while open.
 */
export function isVisible(a: AgentInfo, rule: ShowRule, now: Date): boolean {
  if (a.state === "working") return true;
  if (a.hidden) return false;
  if (a.tool === "codex") {
    if (isWaiting(a)) return !a.closed && !a.stale;
    const recent = a.lastEntryAt !== null && ms(a.lastEntryAt) + CODEX_RECENT_MS > now.getTime();
    return (rule.cacheWarm && recent) || (rule.open && a.open);
  }
  const desktop = a.entrypoint === "claude-desktop";
  return (
    (rule.cacheWarm && a.cacheExpiresAt !== null && ms(a.cacheExpiresAt) > now.getTime()) ||
    (rule.open && a.open && !desktop) ||
    (rule.desktop && a.open && desktop)
  );
}

const group = (a: AgentInfo) => (isWaiting(a) ? 0 : a.state === "working" ? 1 : 2);

/** Waiting (longest first), working (newest first), done (newest first). */
export function sortAgents(list: AgentInfo[]): AgentInfo[] {
  return [...list].sort((x, y) => {
    const g = group(x) - group(y);
    if (g !== 0) return g;
    const d = ms(x.stateSince) - ms(y.stateSince);
    return group(x) === 0 ? d : -d;
  });
}

/** Orange rows across every sidebar card: waiting and visible by `rule`. The Dock badge count. */
export function waitingVisibleCount(list: AgentInfo[], repoIds: RepoId[], rule: ShowRule, now: Date): number {
  const ids = new Set<RepoId>(repoIds);
  return list.filter((a) => ids.has(a.repoId) && isWaiting(a) && isVisible(a, rule, now)).length;
}

export function agentsForCard(
  list: AgentInfo[],
  cardId: RepoId,
  childIds: RepoId[],
  rule: ShowRule,
  now: Date,
): AgentInfo[] {
  const ids = new Set<RepoId>([cardId, ...childIds]);
  return sortAgents(list.filter((a) => ids.has(a.repoId) && isVisible(a, rule, now)));
}

export function cardCounts(list: AgentInfo[]): { waiting: number; working: number } {
  return {
    waiting: list.filter(isWaiting).length,
    working: list.filter((a) => a.state === "working").length,
  };
}

export function cacheLabel(expiresAt: string | null, now: Date): string | null {
  if (expiresAt === null) return null;
  const left = ms(expiresAt) - now.getTime();
  if (left <= 0) return "cold";
  if (left < 60_000) return "<1m";
  return `${Math.ceil(left / 60_000)}m`;
}

function age(since: string, now: Date): string {
  const t = ms(since);
  if (Number.isNaN(t)) return "";
  const m = Math.floor((now.getTime() - t) / 60_000);
  return m < 1 ? "<1m" : `${m}m`;
}

export function stateLabel(a: AgentInfo, now: Date): string {
  const t = age(a.stateSince, now);
  switch (a.state) {
    case "working":
      return t ? `working · ${t}` : "working";
    case "needsPermission":
      return t ? `needs permission · ${t}` : "needs permission";
    case "asksQuestion":
      return t ? `needs your attention · ${t}` : "needs your attention";
    case "done":
      if (a.stale) return "done · no activity";
      return t ? `done · ${t} ago` : "done";
  }
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** Panel text when only background subagents keep the agent working, else null. */
export function backgroundLabel(a: AgentInfo): string | null {
  if (!a.waitingForBackground) return null;
  const parts = [
    a.backgroundAgents > 0 ? plural(a.backgroundAgents, "background subagent") : null,
    a.backgroundCommands > 0 ? plural(a.backgroundCommands, "background command") : null,
  ].filter((p) => p !== null);
  return parts.length > 0 ? `waiting for ${parts.join(", ")}` : null;
}

export type RowMeta = {
  text: string | null;
  kind: "why" | "where" | "cache" | "hint" | "background" | null;
  cache: string | null;
};

/** Cache shows on done and waiting rows (answer while it is warm), never on working ones. */
export function rowMeta(a: AgentInfo, worktreeName: string | null, now: Date): RowMeta {
  const cache = cacheLabel(a.cacheExpiresAt, now);
  const waiting = isWaiting(a);
  if (waiting) {
    return {
      text: "waiting",
      kind: "why",
      cache,
    };
  }
  if (a.waitingForBackground && a.backgroundAgents > 0) {
    return { text: plural(a.backgroundAgents, "subagent"), kind: "background", cache: null };
  }
  const showCache = a.state === "done";
  if (a.mayNeedYou) return { text: "may need you", kind: "hint", cache: showCache ? cache : null };
  if (worktreeName) return { text: worktreeName, kind: "where", cache: showCache ? cache : null };
  if (showCache && cache !== null) return { text: cache, kind: "cache", cache: null };
  return { text: null, kind: null, cache: null };
}

/** The one live Ramuri terminal running `claude` in the agent's folder, else null. */
export function ramuriTerminalFor(a: AgentInfo, terminals: TerminalInfo[]): string | null {
  const m = terminals.filter(
    (t) => t.repoId === a.repoId && t.cwd === a.cwd && t.foreground?.label === "claude" && t.dead == null,
  );
  return m.length === 1 ? m[0].id : null;
}

export type GoTarget =
  | { kind: "ramuri"; terminalId: string; repoId: TerminalInfo["repoId"]; label: "Show terminal" }
  | { kind: "external"; label: string }
  | null;

const ramuriTarget = (t: TerminalInfo | null): GoTarget =>
  t === null ? null : { kind: "ramuri", terminalId: t.id, repoId: t.repoId, label: "Show terminal" };

/** Where "Go to session" leads: a Ramuri terminal, another app, or nowhere (never a guess). */
export function goTarget(a: AgentInfo, host: AgentHost | null, terminals: TerminalInfo[]): GoTarget {
  if (a.closed) return null;
  if (host) {
    const t = terminals.find((x) => x.shellPid === host.sid && x.dead == null);
    if (t) return ramuriTarget(t);
    switch (host.place.kind) {
      case "claudeDesktop":
        return { kind: "external", label: "Open in Claude" };
      case "terminalApp":
        return { kind: "external", label: "Show in Terminal" };
      case "vsCode":
        return { kind: "external", label: "Open VS Code" };
      case "codexDesktop":
        return { kind: "external", label: "Open in Codex" };
      case "other":
        return null;
    }
  }
  const id = ramuriTerminalFor(a, terminals);
  return ramuriTarget(terminals.find((x) => x.id === id) ?? null);
}

export function whereLabel(a: AgentInfo, target: GoTarget, host: AgentHost | null): string | null {
  if (target?.kind === "ramuri") return "Ramuri terminal";
  switch (host?.place.kind) {
    case "terminalApp":
      return "Terminal.app";
    case "vsCode":
      return "VS Code";
    case "claudeDesktop":
      return "Claude desktop";
    case "codexDesktop":
      return "Codex app";
  }
  if (a.tool === "codex" && a.entrypoint !== null) {
    // Codex `originator`: `codex_cli_rs`, `codex_work_desktop`, `codex_vscode`, ...
    if (a.entrypoint.includes("desktop")) return "Codex app";
    if (a.entrypoint.includes("vscode")) return "VS Code";
    if (a.entrypoint.includes("cli")) return "terminal";
  }
  if (a.entrypoint === "cli") return "terminal";
  if (a.entrypoint === "claude-desktop") return "Claude desktop";
  return a.entrypoint;
}

const isRunning = (s: SubagentInfo) => s.state === "running" || s.state === "needsPermission";

export function subagentHeader(list: SubagentInfo[]): string {
  const running = list.filter(isRunning).length;
  const done = list.length - running;
  const parts = ["Subagents"];
  if (running > 0) parts.push(`${running} running`);
  if (done > 0) parts.push(`${done} done`);
  return parts.join(" · ");
}

export const secondsAge = (since: string, now: Date): string => {
  const t = ms(since);
  if (Number.isNaN(t)) return "";
  const s = Math.max(0, Math.floor((now.getTime() - t) / 1000));
  return s < 60 ? `${s}s` : age(since, now);
};

const clockTime = (iso: string): string => {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? "" : d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
};

/** Length of a finished subagent's run, "" when a time is missing. */
function runLength(s: SubagentInfo): string {
  if (!s.startedAt || !s.finishedAt) return "";
  return age(s.startedAt, new Date(s.finishedAt));
}

/** Running uses `now`; finished states use `finishedAt` (the backend leaves it null for live ones). */
export function subagentLine(s: SubagentInfo, now: Date): string {
  const steps = plural(s.steps, "step");
  if (isRunning(s)) {
    const parts: string[] = [];
    if (s.state === "needsPermission") {
      parts.push("needs permission");
    } else {
      const dur = s.startedAt ? age(s.startedAt, now) : "";
      parts.push(dur ? `running ${dur}` : "running");
    }
    parts.push(steps);
    const last = s.lastStepAt ? secondsAge(s.lastStepAt, now) : "";
    if (last) parts.push(`last step ${last} ago`);
    return parts.join(" · ");
  }
  if (s.state === "stopped") return `stopped · no activity · ${steps}`;
  const dur = runLength(s);
  const at = s.finishedAt ? clockTime(s.finishedAt) : "";
  const head = s.state === "failed" ? "failed after" : "done in";
  return [dur ? `${head} ${dur}` : s.state === "failed" ? "failed" : "done", at, steps].filter(Boolean).join(" · ");
}

export const SPARK_BUCKETS = 8;
const SPARK_BUCKET_MS = 30_000;

/** Step counts for the last 4 minutes in 30 s buckets, oldest first. */
export function sparkBuckets(times: string[], now: Date): number[] {
  const out = new Array<number>(SPARK_BUCKETS).fill(0);
  for (const iso of times) {
    const a = now.getTime() - ms(iso);
    if (Number.isNaN(a) || a >= SPARK_BUCKETS * SPARK_BUCKET_MS) continue;
    // A slightly future time (clock skew, stale now) still counts as the newest step.
    out[SPARK_BUCKETS - 1 - Math.max(0, Math.floor(a / SPARK_BUCKET_MS))]++;
  }
  return out;
}

/** Short model name: `claude-opus-5-5` gives `Opus 5.5`; unknown ids stay as they are. */
export function modelLabel(id: string): string {
  const m = /^claude-(opus|sonnet|haiku|fable)-(\d+)-(\d+)/.exec(id);
  if (!m) return id;
  return `${m[1][0].toUpperCase()}${m[1].slice(1)} ${m[2]}.${m[3]}`;
}

/** Compact token count: `950`, `142k`, `3.1M`. */
export function formatTokens(n: number): string {
  if (n < 1000) return String(n);
  if (n < 1_000_000) return `${Math.round(n / 1000)}k`;
  return `${(n / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
}

/** How full the context is: amber from 70%, red from 90%. */
export function contextLevel(tokens: number, window: number): { percent: number; level: "ok" | "warn" | "high" } {
  const percent = window > 0 ? Math.floor((tokens / window) * 100) : 0;
  return { percent, level: percent >= 90 ? "high" : percent >= 70 ? "warn" : "ok" };
}

/** Time between two instants: `5m`, `1h 12m`. */
export function durationLabel(fromIso: string, toIso: string): string {
  const mins = Math.max(0, Math.floor((new Date(toIso).getTime() - new Date(fromIso).getTime()) / 60_000));
  const h = Math.floor(mins / 60);
  return h > 0 ? `${h}h ${mins % 60}m` : `${mins}m`;
}
