import type { AgentInfo } from "../generated/AgentInfo";
import type { KeepFinished } from "../generated/KeepFinished";
import type { RepoId } from "../generated/RepoId";
import type { TerminalInfo } from "../generated/TerminalInfo";

export type KeepRule = { keep: KeepFinished; minutes: number };

const ms = (iso: string) => new Date(iso).getTime();

export function isWaiting(a: AgentInfo): boolean {
  return a.state === "needsPermission" || a.state === "asksQuestion";
}

/** Hidden done or waiting agents never show; working ones always do; done ones follow the keep rule. */
export function isVisible(a: AgentInfo, rule: KeepRule, now: Date): boolean {
  if (a.hidden && a.state !== "working") return false;
  if (a.state !== "done") return true;
  switch (rule.keep) {
    case "cacheWarm":
      return a.cacheExpiresAt !== null && ms(a.cacheExpiresAt) > now.getTime();
    case "minutes":
      return ms(a.stateSince) + rule.minutes * 60_000 > now.getTime();
    case "untilHidden":
      return true;
  }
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

export function agentsForCard(
  list: AgentInfo[],
  cardId: RepoId,
  childIds: RepoId[],
  rule: KeepRule,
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
      return t ? `asks a question · ${t}` : "asks a question";
    case "done":
      if (a.stale) return "done · no activity";
      return t ? `done · ${t} ago` : "done";
  }
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

/** Panel text when only background subagents keep the agent working, else null. */
export function backgroundLabel(a: AgentInfo): string | null {
  if (!a.waitingForBackground || a.backgroundAgents <= 0) return null;
  return `waiting for ${plural(a.backgroundAgents, "background subagent")}`;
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
      text: a.state === "needsPermission" ? "needs permission" : "asks a question",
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

/** The one Ramuri terminal running `claude` in the agent's folder, else null. */
export function ramuriTerminalFor(a: AgentInfo, terminals: TerminalInfo[]): string | null {
  const m = terminals.filter(
    (t) => t.repoId === a.repoId && t.cwd === a.cwd && t.foreground?.label === "claude",
  );
  return m.length === 1 ? m[0].id : null;
}

export function whereLabel(a: AgentInfo, inRamuri: boolean): string | null {
  if (a.entrypoint === "cli") return inRamuri ? "Ramuri terminal" : "terminal";
  if (a.entrypoint === "claude-desktop") return "Claude desktop";
  return a.entrypoint;
}
