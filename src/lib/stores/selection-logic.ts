import type { ContainerKey } from "../generated/ContainerKey";
import type { RepoId } from "../generated/RepoId";
import type { RepoInfo } from "../generated/RepoInfo";
import type { RepoSnapshot } from "../generated/RepoSnapshot";

export type Selection =
  | { kind: "none" }
  | { kind: "repo"; repoId: RepoId }
  | { kind: "branch"; repoId: RepoId; name: string }
  | { kind: "terminal"; repoId: RepoId; terminalId: string }
  | { kind: "allBranches"; repoId: RepoId }
  | { kind: "container"; repoId: RepoId; key: ContainerKey }
  | { kind: "composeGroup"; repoId: RepoId; project: string }
  | { kind: "agent"; repoId: RepoId; sessionId: string }
  | { kind: "files"; repoId: RepoId; source: RepoId }
  /** Not persisted: `parseSelection` has no case for it (needs a `repoId`). */
  | { kind: "settings"; section?: string };

/** What the agents store currently knows; a missing agent drops its selection. */
export interface AgentLookup {
  hasAgent(sessionId: string): boolean;
}

/** What the container store currently knows; used to drop selections whose target is gone. */
export interface ContainerLookup {
  hasContainer(repoId: RepoId, key: ContainerKey): boolean;
  hasGroup(repoId: RepoId, project: string): boolean;
}

export const NONE: Selection = { kind: "none" };

export function selectionRepoId(sel: Selection): RepoId | null {
  return sel.kind === "none" || sel.kind === "settings" ? null : sel.repoId;
}

/** Parses a persisted value; any invalid shape becomes `none`. */
export function parseSelection(raw: unknown): Selection {
  if (typeof raw !== "object" || raw === null) return NONE;
  const o = raw as Record<string, unknown>;
  const id = o.repoId;
  if (typeof id !== "number") return NONE;
  switch (o.kind) {
    case "repo":
    case "allBranches":
      return { kind: o.kind, repoId: id };
    case "branch":
      return typeof o.name === "string" ? { kind: "branch", repoId: id, name: o.name } : NONE;
    case "terminal":
      return typeof o.terminalId === "string"
        ? { kind: "terminal", repoId: id, terminalId: o.terminalId }
        : NONE;
    case "container": {
      const k = o.key as Record<string, unknown> | null;
      return typeof k === "object" &&
        k !== null &&
        typeof k.project === "string" &&
        typeof k.service === "string" &&
        typeof k.number === "number"
        ? { kind: "container", repoId: id, key: { project: k.project, service: k.service, number: k.number } }
        : NONE;
    }
    case "composeGroup":
      return typeof o.project === "string" ? { kind: "composeGroup", repoId: id, project: o.project } : NONE;
    case "agent":
      return typeof o.sessionId === "string" ? { kind: "agent", repoId: id, sessionId: o.sessionId } : NONE;
    case "files":
      return typeof o.source === "number" ? { kind: "files", repoId: id, source: o.source } : NONE;
    default:
      return NONE;
  }
}

/** Repos whose files the card can show: the card repo first, then its linked worktrees. */
export function fileSources(repoId: RepoId, repos: RepoInfo[]): RepoInfo[] {
  const self = repos.find((r) => r.id === repoId);
  return [...(self ? [self] : []), ...repos.filter((r) => r.parent === repoId)];
}

/**
 * Fallback rules: removed repo -> none; terminal that no longer exists -> repo; branch missing from a
 * snapshot that has data -> repo (the `HEAD` sentinel lives while detached, an
 * unborn branch while it is `head`); a snapshot without data keeps the selection.
 * A linked worktree (child) has no repo view: its "repo" fallback is its head branch view
 * (see `repoFallback`). `repos` detects removal and children; `hasTerminal` says whether a
 * terminal id exists.
 */
export function resolveSelection(
  sel: Selection,
  repos: RepoInfo[],
  snaps: Map<RepoId, RepoSnapshot>,
  hasTerminal: (id: string) => boolean,
  containers?: ContainerLookup,
  agents?: AgentLookup,
): Selection {
  if (sel.kind === "none" || sel.kind === "settings") return sel;
  if (!repos.some((r) => r.id === sel.repoId)) return NONE;
  return narrowSelection(sel, snaps, hasTerminal, containers, repos, agents);
}

/** Branch view name of a head: "HEAD" when detached. */
export const headName = (head: { kind: string; name?: string }): string => (head.kind === "detached" ? "HEAD" : (head.name ?? "HEAD"));

/**
 * Where a selection inside `repoId` falls back to. A main repo: its repo view. A linked
 * worktree: its head branch view, as when clicking its worktree row ("HEAD" when
 * detached); its parent's repo view while the child has no snapshot data.
 */
export function repoFallback(repoId: RepoId, snaps: Map<RepoId, RepoSnapshot>, repos: RepoInfo[] = []): Selection {
  const parent = repos.find((r) => r.id === repoId)?.parent ?? null;
  if (parent === null) return { kind: "repo", repoId };
  const head = snaps.get(repoId)?.data?.head;
  if (!head) return { kind: "repo", repoId: parent };
  return { kind: "branch", repoId, name: headName(head) };
}

/**
 * The missing-terminal -> repo and missing-branch -> repo rules only; never applies the
 * "removed repo -> none" rule (used when the repo list may be stale). "repo" is
 * `repoFallback`, which needs `repos` to tell a linked worktree apart.
 */
export function narrowSelection(
  sel: Selection,
  snaps: Map<RepoId, RepoSnapshot>,
  hasTerminal: (id: string) => boolean,
  containers?: ContainerLookup,
  repos: RepoInfo[] = [],
  agents?: AgentLookup,
): Selection {
  const fallback = (id: RepoId): Selection => repoFallback(id, snaps, repos);
  if (agents && sel.kind === "agent") {
    return agents.hasAgent(sel.sessionId) ? sel : fallback(sel.repoId);
  }
  // Missing container -> its group if present, else the repo; missing group -> repo.
  if (containers && sel.kind === "container") {
    if (containers.hasContainer(sel.repoId, sel.key)) return sel;
    return containers.hasGroup(sel.repoId, sel.key.project)
      ? { kind: "composeGroup", repoId: sel.repoId, project: sel.key.project }
      : fallback(sel.repoId);
  }
  if (containers && sel.kind === "composeGroup") {
    return containers.hasGroup(sel.repoId, sel.project) ? sel : fallback(sel.repoId);
  }
  if (sel.kind === "files") {
    return repos.length === 0 || fileSources(sel.repoId, repos).some((r) => r.id === sel.source)
      ? sel
      : { kind: "files", repoId: sel.repoId, source: sel.repoId };
  }
  if (sel.kind === "terminal") {
    return hasTerminal(sel.terminalId) ? sel : fallback(sel.repoId);
  }
  if (sel.kind === "branch") {
    const data = snaps.get(sel.repoId)?.data;
    if (data) {
      // "HEAD" is the detached row; an unborn branch is not in `localBranches` yet.
      const kept =
        sel.name === "HEAD"
          ? data.head.kind === "detached"
          : data.localBranches.some((b) => b.name === sel.name) ||
            (data.head.kind === "unborn" && data.head.name === sel.name);
      if (!kept) return fallback(sel.repoId);
    }
  }
  return sel;
}

export function sameSelection(a: Selection, b: Selection): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}
