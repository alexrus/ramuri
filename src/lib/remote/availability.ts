import type { RepoData } from "../generated/RepoData";
import type { IconName } from "../ui/icons";

export type Avail = { disabled: boolean; tooltip: string | null };
export type BtnLabel = { text: string; icon: IconName };

export function remoteButtons(
  data: RepoData,
  branch: string,
  remotes: string[],
): { pull: Avail & { label: BtnLabel }; push: Avail & { label: BtnLabel } } {
  const local = data.localBranches.find((b) => b.name === branch);
  // Detached HEAD (or "HEAD" during a rebase): nothing to pull into or push.
  if (!local) {
    const off: Avail = { disabled: true, tooltip: "Not on a branch" };
    return { pull: { ...off, label: { text: "Pull", icon: "down" } }, push: { ...off, label: { text: "Push", icon: "up" } } };
  }
  const upstream = local.upstream ?? null;

  let pull: Avail = { disabled: false, tooltip: null };
  if (!upstream) pull = { disabled: true, tooltip: "No upstream" };
  else if (data.operation.kind !== "none")
    pull = { disabled: true, tooltip: "A merge or rebase is in progress" };

  // Nothing configured: the push creates the branch on origin and sets the upstream, so it is
  // labeled Publish. A configured upstream whose tracking ref is gone still pushes to the config.
  const publish = !upstream && !local.upstreamConfigured;
  const label: BtnLabel = {
    text: publish ? "Publish" : upstream && upstream.ahead > 0 ? `Push ${upstream.ahead}` : "Push",
    icon: "up",
  };
  const pullLabel: BtnLabel = {
    text: upstream && upstream.behind > 0 ? `Pull ${upstream.behind}` : "Pull",
    icon: "down",
  };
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
