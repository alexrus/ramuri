import { startClock } from "../ui/clock.svelte";
import { agentHooksStatus, listAgents, on } from "../ipc";
import type { AgentInfo } from "../generated/AgentInfo";
import type { AgentList } from "../generated/AgentList";
import type { HooksDirStatus } from "../generated/HooksDirStatus";

let current = $state<AgentList>({ rev: 0, agents: [] });

/** Hooks state per watched Claude Code folder (the default one first); null until first refresh. */
export const hooksStatus = $state<{ value: HooksDirStatus[] | null }>({ value: null });

const subscribers = new Set<() => void>();
export function onAgentsChanged(fn: () => void): () => void {
  subscribers.add(fn);
  return () => subscribers.delete(fn);
}

/** Keeps the newest list: anything with `rev` at or below the held one is stale. */
function apply(list: AgentList) {
  if (list.rev > current.rev) {
    current = list;
    subscribers.forEach((fn) => fn());
  }
}

let unlisten: (() => void) | null = null;

/**
 * Listen first, then fetch: an event landing before `list_agents` resolves wins.
 * Idempotent (a repeat call replaces the listener) and never throws: a failed fetch is
 * logged and later `agents-changed` events still fill the list.
 */
export async function initAgents(): Promise<void> {
  startClock();
  unlisten?.();
  unlisten = await on("agents-changed", apply);
  try {
    apply(await listAgents());
  } catch (e) {
    console.error("list_agents failed", e);
  }
}

export function allAgents(): AgentInfo[] {
  return current.agents;
}

/** True once a list from the core's first scan arrived (`rev > 0`); before that, a missing agent may still show up. */
export function agentsLoaded(): boolean {
  return current.rev > 0;
}

export function agentById(sessionId: string): AgentInfo | null {
  return current.agents.find((a) => a.sessionId === sessionId) ?? null;
}

export async function refreshHooksStatus(): Promise<void> {
  hooksStatus.value = await agentHooksStatus();
}

/** The default Claude Code folder (first hooks row); null until known. */
export function defaultClaudeDir(): string | null {
  return hooksStatus.value?.find((r) => r.tool === "claude")?.dir ?? null;
}

/** The default Codex home (first Codex hooks row); null until known. */
export function defaultCodexDir(): string | null {
  return hooksStatus.value?.find((r) => r.tool === "codex")?.dir ?? null;
}

/**
 * Names the tools whose watched folders lack the current hooks, for the install hint; null
 * hides it. A Codex home without sessions (the default `~/.codex` of a Claude-only user)
 * does not count.
 */
export function hooksHintTools(rows: HooksDirStatus[] | null): string | null {
  const need = (rows ?? []).filter((r) => r.status !== "installed" && (r.tool !== "codex" || r.hasSessions));
  const claude = need.some((r) => r.tool === "claude");
  const codex = need.some((r) => r.tool === "codex");
  if (claude && codex) return "Claude Code and Codex";
  return claude ? "Claude Code" : codex ? "Codex" : null;
}
