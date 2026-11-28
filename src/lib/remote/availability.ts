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

  // Nothing configured: the push creates the branch on origin and sets the upstream, so it is
  // labeled Publish. A configured upstream whose tracking ref is gone still pushes to the config.
  const publish = !upstream && !local.upstreamConfigured;
  const label = publish ? "Publish ↑" : upstream && upstream.ahead > 0 ? `Push ↑ ${upstream.ahead}` : "Push ↑";
  const pullLabel = upstream && upstream.behind > 0 ? `Pull ↓ ${upstream.behind}` : "Pull ↓";
  // A configured upstream without a tracking ref keeps the enabled default: push follows the config.
  let push: Avail = { disabled: false, tooltip: null };
  if (upstream) {
    if (upstream.ahead === 0) push = { disabled: true, tooltip: null };
  } else if (publish) {
    push = remotes.includes("origin")
      ? { disabled: false, tooltip: "Push to origin and set upstream" }
      : { disabled: true, tooltip: "No origin remote" };
  }
  return { pull: { ...pull, label: pullLabel }, push: { ...push, label } };
}
