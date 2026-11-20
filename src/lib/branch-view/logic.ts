import type { RepoData } from "../generated/RepoData";

export type Tab = "changes" | "history";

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
