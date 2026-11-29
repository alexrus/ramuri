import { startClock } from "../agents/clock.svelte";
import { agentHooksStatus, listAgents, on } from "../ipc";
import type { AgentInfo } from "../generated/AgentInfo";
import type { AgentList } from "../generated/AgentList";
import type { HooksStatus } from "../generated/HooksStatus";

let current = $state<AgentList>({ rev: 0, agents: [] });

/** Hooks state of the Claude Code integration; null until first refresh. */
export const hooksStatus = $state<{ value: HooksStatus | null }>({ value: null });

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
