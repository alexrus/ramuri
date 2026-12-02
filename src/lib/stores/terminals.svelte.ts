import { listTerminals, on } from "../ipc";
import type { RepoId } from "../generated/RepoId";
import type { TerminalInfo } from "../generated/TerminalInfo";
import type { TerminalList } from "../generated/TerminalList";

let current = $state<TerminalList>({ rev: 0, lastId: 0, terminals: [] });

/** Listeners added after the store applies a list (selection re-resolve). */
const subscribers = new Set<() => void>();
export function onTerminalsChanged(fn: () => void): () => void {
  subscribers.add(fn);
  return () => subscribers.delete(fn);
}

/** Keeps the newest list: anything with `rev` at or below the held one is stale. */
function apply(list: TerminalList) {
  if (list.rev > current.rev) {
    current = list;
    subscribers.forEach((fn) => fn());
  }
}

/** Listen first, then fetch: an event landing before `list_terminals` resolves wins. */
export async function initTerminals(): Promise<void> {
  await on("terminals-changed", apply);
  apply(await listTerminals());
}

/** The repo's terminals in creation order (ids grow with creation). */
export function terminalsFor(repoId: RepoId): TerminalInfo[] {
  return current.terminals
    .filter((t) => t.repoId === repoId)
    .sort((a, b) => Number(a.id) - Number(b.id));
}

/** Every terminal of every repo (the xterm pool keeps one instance per entry). */
export function allTerminals(): TerminalInfo[] {
  return current.terminals;
}

export function terminalById(id: string): TerminalInfo | undefined {
  return current.terminals.find((t) => t.id === id);
}

/** Terminals with a running foreground process (Deactivate / Remove dialogs). */
export function runningTerminals(repoId: RepoId): TerminalInfo[] {
  return terminalsFor(repoId).filter((t) => t.running && t.dead === null);
}

/**
 * The terminal existed and is closed: its id was issued (at or below `lastId`) yet
 * it is not listed. An id above `lastId` may just not have reached the list yet.
 */
export function terminalGone(id: string): boolean {
  return terminalById(id) === undefined && Number(id) <= current.lastId;
}
