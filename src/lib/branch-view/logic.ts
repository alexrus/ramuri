import type { BranchHistory } from "../generated/BranchHistory";
import type { RepoData } from "../generated/RepoData";

export type Tab = "changes" | "history" | "tree";

export function isCheckedOut(data: RepoData, name: string): boolean {
  const h = data.head;
  if (h.kind === "detached") return name === "HEAD";
  return h.name === name;
}

export function defaultTab(data: RepoData, name: string): Tab {
  return isCheckedOut(data, name) && data.worktree.changedPaths > 0 ? "changes" : "history";
}

export function headerTitle(repoName: string, data: RepoData | null, name: string): string {
  if (name === "HEAD" && data?.head.kind === "detached") {
    return `${repoName} / ${data.head.sha.slice(0, 7)} (detached)`;
  }
  return `${repoName} / ${name}`;
}

/** Tip of a remote-tracking ref given as `refs/remotes/<remote>/<name>`. */
function remoteTip(data: RepoData, refName: string): string {
  const rest = refName.replace(/^refs\/remotes\//, "");
  const found = data.remoteBranches.find((r) => `${r.remote}/${r.name}` === rest);
  return found?.tipSha ?? "";
}

/** Changes only when something the history of `name` depends on moves. */
export function historyKey(data: RepoData, name: string): string {
  const local = data.localBranches.find((b) => b.name === name);
  const tip =
    name === "HEAD" && data.head.kind === "detached" ? data.head.sha : (local?.tipSha ?? "");
  const upstream = local?.upstream ? remoteTip(data, local.upstream.refName) : "";
  const base = data.base?.name ?? "";
  const baseTip = data.localBranches.find((b) => b.name === base)?.tipSha ?? "";
  const originBaseTip = base ? remoteTip(data, `origin/${base}`) : "";
  return [tip, upstream, baseTip, originBaseTip].join("|");
}

export interface Held {
  key: string;
  version: number;
}

export function accept(held: Held | null, incoming: Held): boolean {
  if (!held || held.key !== incoming.key) return true;
  return incoming.version >= held.version;
}

export type EmptyHistoryNote = { kind: "sameAsBase" | "inBase"; base: string };

/** Why a local non-base branch shows no history: nothing of its own, or all of it is in the base. */
export function emptyHistoryNote(
  data: RepoData | null,
  name: string,
  history: BranchHistory | null,
  loading: boolean,
  error: string | null,
): EmptyHistoryNote | null {
  if (!data || !data.base || !history || loading || error) return null;
  if (history.groups.some((g) => g.total > 0 || g.commits.length > 0)) return null;
  const base = data.base.name;
  if (name === base || name === "HEAD") return null;
  const branch = data.localBranches.find((b) => b.name === name);
  if (!branch) return null;
  const baseTip =
    data.localBranches.find((b) => b.name === base)?.tipSha ??
    data.remoteBranches.find((r) => r.remote === "origin" && r.name === base)?.tipSha;
  return { kind: baseTip === branch.tipSha ? "sameAsBase" : "inBase", base };
}
