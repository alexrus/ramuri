import { closeTerminal, openTerminal } from "../ipc";
import type { RepoActivity } from "../generated/RepoActivity";
import type { RepoId } from "../generated/RepoId";
import type { TerminalInfo } from "../generated/TerminalInfo";
import { select } from "../stores/selection.svelte";
import type { Selection } from "../stores/selection-logic";
import { closeRequest } from "./closeRequest.svelte";

/**
 * The repo a new terminal opens in: the selected repo, or the repo of the selected
 * terminal / branch. `null` with no selection or an inactive repo (no card to show it).
 */
export function newTerminalTarget(sel: Selection, activity?: RepoActivity): RepoId | null {
  if (sel.kind === "none" || activity?.kind === "inactive") return null;
  return sel.repoId;
}

/** Opens a terminal in the repo and selects it. */
export async function openTerminalFor(repoId: RepoId): Promise<void> {
  const terminalId = await openTerminal(repoId);
  await select({ kind: "terminal", repoId, terminalId });
}

/** Idle or dead terminals close at once; a running one asks first. */
export function requestCloseTerminal(t: TerminalInfo): void {
  if (t.running && t.dead === null) closeRequest.open(t);
  else void closeTerminal(t.id).catch((e) => console.error("close_terminal failed", e));
}
