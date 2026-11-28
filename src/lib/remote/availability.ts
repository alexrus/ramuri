import type { RepoData } from "../generated/RepoData";

export type Avail = { disabled: boolean; tooltip: string | null };

export function remoteButtons(
  data: RepoData,
  branch: string,
  remotes: string[],
): { pull: Avail & { label: string }; push: Avail & { label: string } } {
  const local = data.localBranches.find((b) => b.name === branch);
  // Detached HEAD (or "HEAD" during a rebase): nothing to pull into or push.
  if (!local) {
    const off: Avail = { disabled: true, tooltip: "Not on a branch" };
    return { pull: { ...off, label: "Pull ↓" }, push: { ...off, label: "Push ↑" } };
  }
  const upstream = local.upstream ?? null;

  let pull: Avail = { disabled: false, tooltip: null };
  if (!upstream) pull = { disabled: true, tooltip: "No upstream" };
  else if (data.operation.kind !== "none")
    pull = { disabled: true, tooltip: "A merge or rebase is in progress" };

  // No upstream: the push creates the branch on origin and sets the upstream, so it is labeled Publish.
  const label = !upstream ? "Publish ↑" : upstream.ahead > 0 ? `Push ↑ ${upstream.ahead}` : "Push ↑";
  const pullLabel = upstream && upstream.behind > 0 ? `Pull ↓ ${upstream.behind}` : "Pull ↓";
  let push: Avail = { disabled: false, tooltip: null };
  if (upstream) {
    if (upstream.ahead === 0) push = { disabled: true, tooltip: null };
  } else if (!remotes.includes("origin")) {
    push = { disabled: true, tooltip: "No origin remote" };
  } else {
    push = { disabled: false, tooltip: "Push to origin and set upstream" };
  }
  return { pull: { ...pull, label: pullLabel }, push: { ...push, label } };
}
