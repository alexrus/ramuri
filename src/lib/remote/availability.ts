import type { RepoData } from "../generated/RepoData";

export type Avail = { disabled: boolean; tooltip: string | null };

export function remoteButtons(
  data: RepoData,
  branch: string,
  remotes: string[],
): { pull: Avail; push: Avail & { label: string } } {
  const local = data.localBranches.find((b) => b.name === branch);
  // Detached HEAD (or "HEAD" during a rebase): nothing to pull into or push.
  if (!local) {
    const off: Avail = { disabled: true, tooltip: "Not on a branch" };
    return { pull: off, push: { ...off, label: "Push" } };
  }
  const upstream = local.upstream ?? null;

  let pull: Avail = { disabled: false, tooltip: null };
  if (!upstream) pull = { disabled: true, tooltip: "No upstream" };
  else if (data.operation.kind !== "none")
    pull = { disabled: true, tooltip: "A merge or rebase is in progress" };

  const label = upstream && upstream.ahead > 0 ? `Push ${upstream.ahead}` : "Push";
  let push: Avail = { disabled: false, tooltip: null };
  if (upstream) {
    if (upstream.ahead === 0) push = { disabled: true, tooltip: null };
  } else if (!remotes.includes("origin")) {
    push = { disabled: true, tooltip: "No origin remote" };
  }
  return { pull, push: { ...push, label } };
}
