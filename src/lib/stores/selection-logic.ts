import type { RepoId } from "../generated/RepoId";
import type { RepoInfo } from "../generated/RepoInfo";
import type { RepoSnapshot } from "../generated/RepoSnapshot";

export type Selection =
  | { kind: "none" }
  | { kind: "repo"; repoId: RepoId }
  | { kind: "branch"; repoId: RepoId; name: string }
  | { kind: "terminal"; repoId: RepoId; terminalId: string }
  | { kind: "allBranches"; repoId: RepoId };

export const NONE: Selection = { kind: "none" };

export function selectionRepoId(sel: Selection): RepoId | null {
  return sel.kind === "none" ? null : sel.repoId;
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
    default:
      return NONE;
  }
}

/**
 * Fallback rules: removed repo -> none; terminal that no longer exists -> repo; branch missing from a
 * snapshot that has data -> repo (the `HEAD` sentinel lives while detached, an
 * unborn branch while it is `head`); a snapshot without data keeps the selection.
 * `repos` is only used to detect removal; `hasTerminal` says whether a terminal id exists.
 */
export function resolveSelection(
  sel: Selection,
  repos: RepoInfo[],
  snaps: Map<RepoId, RepoSnapshot>,
  hasTerminal: (id: string) => boolean,
): Selection {
  if (sel.kind === "none") return sel;
  if (!repos.some((r) => r.id === sel.repoId)) return NONE;
  return narrowSelection(sel, snaps, hasTerminal);
}

/**
 * The missing-terminal -> repo and missing-branch -> repo rules only; never applies the
 * "removed repo -> none" rule (used when the repo list may be stale).
 */
export function narrowSelection(
  sel: Selection,
  snaps: Map<RepoId, RepoSnapshot>,
  hasTerminal: (id: string) => boolean,
): Selection {
  if (sel.kind === "terminal") {
    return hasTerminal(sel.terminalId) ? sel : { kind: "repo", repoId: sel.repoId };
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
      if (!kept) return { kind: "repo", repoId: sel.repoId };
    }
  }
  return sel;
}

export function sameSelection(a: Selection, b: Selection): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}
