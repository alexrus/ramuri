// Stub until Spec 6: the exported API is fixed, Spec 6 replaces the implementation.
import { listTerminals, on } from "../ipc";
import type { RepoId } from "../generated/RepoId";
import type { TerminalInfo } from "../generated/TerminalInfo";
import type { TerminalList } from "../generated/TerminalList";

let current = $state<TerminalList>({ rev: 0, terminals: [] });

/** Keeps the newest list: anything with `rev` at or below the held one is stale. */
function apply(list: TerminalList) {
  if (list.rev > current.rev) current = list;
}

export async function initTerminals(): Promise<void> {
  await on("terminals-changed", apply);
  apply(await listTerminals());
}

/** The repo's terminals in creation order. */
export function terminalsFor(repoId: RepoId): TerminalInfo[] {
  return current.terminals
    .filter((t) => t.repoId === repoId)
    .sort((a, b) => a.createdAt.localeCompare(b.createdAt));
}

/** Terminals with a running foreground process (Deactivate / Remove dialogs). */
export function runningTerminals(repoId: RepoId): TerminalInfo[] {
  return terminalsFor(repoId).filter((t) => t.running);
}
