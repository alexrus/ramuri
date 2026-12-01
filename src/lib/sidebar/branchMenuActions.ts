import type { RepoData } from "../generated/RepoData";
import type { RepoId } from "../generated/RepoId";
import { createPrUrl, openGithubUrl } from "../ipc";
import { branchGitHub, githubRepo, repoGitHubState } from "../stores/github.svelte";
import { remoteOps, type Scope } from "../remote/remoteOps.svelte";
import { select, selection } from "../stores/selection.svelte";
import { waitForBranch } from "../all-branches/afterSwitch";
import { folderName } from "../all-branches/rows";
import { parentOf } from "../stores/worktrees";
import { cardRows } from "./cardRows";
import { branchMenuItems, type MenuCtx, type MenuItem } from "./menu";

export { branchMenuItems };

/** What the context menu of branch `name` needs to know (shared by the sidebar card and the All branches modal). */
export function menuCtxFor(repoId: RepoId, name: string, data: RepoData): MenuCtx {
  const rows = cardRows(data);
  const activeName = rows.active.selectName;
  const local = data.localBranches.find((b) => b.name === name);
  const upstream = local?.upstream;
  // Mirrors `create_pr_url`: a fork targets its parent; otherwise the base is needed.
  const meta = githubRepo(repoId);
  return {
    name,
    isActive: name === activeName,
    // From `data.base`, not `rows.base`: that row is null when the base is active or not local.
    isBase: name === data.base?.name,
    ahead: upstream?.ahead ?? 0,
    behind: upstream?.behind ?? 0,
    operationBusy: data.operation.kind !== "none",
    pr: branchGitHub(repoId, name),
    github: repoGitHubState(repoId) === "ok" ? "ok" : "hidden",
    hasOriginUpstream: upstream?.refName.startsWith("refs/remotes/origin/") ?? false,
    hasUpstream: upstream != null || (local?.upstreamConfigured ?? false),
    canCreatePr: !!meta && (meta.parent !== null || !!data.base),
    isMainCheckout: parentOf(selection.repos, repoId) === null,
    activeName,
    ...(local?.checkedOutIn ? { worktree: folderName(local.checkedOutIn) } : {}),
  };
}

/**
 * The PR item ("Open PR #N on GitHub" or "Create PR") of branch `name`, or null when hidden.
 * `ghId` and `data` belong to the repo that holds the GitHub data: a worktree's parent.
 */
export function prItem(ghId: RepoId, name: string, data: RepoData): MenuItem | null {
  // A detached HEAD ("HEAD") or an unknown branch has nothing to open.
  if (!data.localBranches.some((b) => b.name === name)) return null;
  const items = branchMenuItems(menuCtxFor(ghId, name, data));
  return items.find((i) => i.id === "openPr" || i.id === "createPr") ?? null;
}

/** Opens the open PR of `name`, or GitHub's compare page to create one. Errors are ignored on purpose: no noise. */
export function runPrItem(ghId: RepoId, name: string, id: "openPr" | "createPr", onError: (e: unknown) => void = () => {}): void {
  if (id === "openPr") {
    const url = branchGitHub(ghId, name)?.pr?.url;
    if (url) void openGithubUrl(url).catch(onError);
  } else {
    void createPrUrl(ghId, name)
      .then((url) => openGithubUrl(url))
      .catch(onError);
  }
}

export interface MenuHooks {
  switchTo(name: string): void;
  remove(name: string): void;
  rename(name: string): void;
  newBranch(name: string): void;
  checkoutWorktree(name: string): void;
  newBranchWorktree(name: string): void;
  scope: Scope;
  /** Where a failed Open PR / Create PR is reported; without it the failure is ignored. */
  prError?(e: unknown): void;
}

/** Runs a context menu item of branch `name`; the host supplies the parts that need its UI. */
export function runMenuItem(repoId: RepoId, name: string, id: MenuItem["id"], hooks: MenuHooks): void {
  if (id === "switch") hooks.switchTo(name);
  else if (id === "newBranch") hooks.newBranch(name);
  else if (id === "checkoutWorktree") hooks.checkoutWorktree(name);
  else if (id === "newBranchWorktree") hooks.newBranchWorktree(name);
  else if (id === "merge") void remoteOps.merge(repoId, name, hooks.scope);
  else if (id === "pull") void remoteOps.pull(repoId, name, hooks.scope);
  else if (id === "push" || id === "publish") void remoteOps.push(repoId, name, hooks.scope);
  else if (id === "openPr" || id === "createPr") runPrItem(repoId, name, id, hooks.prError);
  else if (id === "rename") hooks.rename(name);
  else if (id === "delete") hooks.remove(name);
  else if (id === "copyName") void navigator.clipboard?.writeText(name);
}

/** What the rename dialog warns about: the tracking ref (`origin/x`) and the open PR of branch `name`. */
export function renameInfo(repoId: RepoId, name: string, data: RepoData | null): { upstream: string | null; prNumber: number | null } {
  const ref = data?.localBranches.find((b) => b.name === name)?.upstream?.refName ?? null;
  const pr = branchGitHub(repoId, name)?.pr;
  return {
    upstream: ref === null ? null : ref.replace(/^refs\/remotes\//, ""),
    prNumber: pr?.state.kind === "open" ? pr.number : null,
  };
}

/**
 * Keeps the selection on a renamed branch. Waits for a snapshot that lists `newName`: selecting it
 * earlier would fall back to the repo. That same snapshot makes the selection store drop the old
 * name first (its listener runs before ours), so the repo fallback still counts as "not moved on".
 */
export async function followRename(repoId: RepoId, oldName: string, newName: string): Promise<void> {
  const unchanged = (repoFallbackOk: boolean) => {
    const sel = selection.value;
    if (sel.kind === "branch") return sel.repoId === repoId && sel.name === oldName;
    return repoFallbackOk && sel.kind === "repo" && sel.repoId === repoId;
  };
  if (!unchanged(false)) return;
  await waitForBranch(repoId, newName);
  if (unchanged(true)) await select({ kind: "branch", repoId, name: newName });
}
