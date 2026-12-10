import { closeTerminal, hideMainWindow, openTerminal } from "../ipc";
import type { RepoActivity } from "../generated/RepoActivity";
import type { RepoId } from "../generated/RepoId";
import type { RepoInfo } from "../generated/RepoInfo";
import type { RunningProcess } from "../generated/RunningProcess";
import type { TerminalInfo } from "../generated/TerminalInfo";
import { activity } from "../stores/activity.svelte";
import { select, selection } from "../stores/selection.svelte";
import { terminalById } from "../stores/terminals.svelte";
import { selectionRepoId, type Selection } from "../stores/selection-logic";
import { closeRequest } from "./closeRequest.svelte";

/**
 * The repo a new terminal opens in: the selected repo, or the repo of the selected
 * terminal / branch. `null` with no selection or an inactive repo (no card to show it).
 */
export function newTerminalTarget(sel: Selection, activity?: RepoActivity): RepoId | null {
  const repoId = selectionRepoId(sel);
  if (repoId === null || activity?.kind === "inactive") return null;
  return repoId;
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

/** File → New Terminal (⌘T): a terminal in the selected repo, when there is one. */
export function onMenuNewTerminal(): void {
  const sel = selection.value;
  const repoId = selectionRepoId(sel);
  const target = newTerminalTarget(sel, repoId === null ? undefined : activity.get(repoId));
  if (target === null) return;
  void openTerminalFor(target).catch((e) => console.error("open_terminal failed", e));
}

/** File → Close (⌘W): closes the selected terminal (asking when it runs), otherwise hides the window. */
export function onMenuClose(): void {
  const sel = selection.value;
  const t = sel.kind === "terminal" ? terminalById(sel.terminalId) : undefined;
  if (t) requestCloseTerminal(t);
  else void hideMainWindow().catch((e) => console.error("hide_main_window failed", e));
}

export interface QuitGroup {
  repoId: RepoId;
  name: string;
  labels: string[];
}

/**
 * The quit dialog's groups: one per repo, in the order the processes arrive (the core groups
 * them by repo). An empty label falls back to the terminal's shell name, then `?`.
 */
export function quitGroups(
  processes: RunningProcess[],
  repos: RepoInfo[],
  shellName: (terminalId: string) => string | undefined = () => undefined,
): QuitGroup[] {
  const groups: QuitGroup[] = [];
  for (const p of processes) {
    let g = groups.find((x) => x.repoId === p.repoId);
    if (!g) {
      const name = repos.find((r) => r.id === p.repoId)?.name ?? `Repo ${p.repoId}`;
      g = { repoId: p.repoId, name, labels: [] };
      groups.push(g);
    }
    g.labels.push(p.label || shellName(p.terminalId) || "?");
  }
  return groups;
}
