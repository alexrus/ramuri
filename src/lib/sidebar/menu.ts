import { features } from "../features";
import type { BranchGitHub } from "../stores/github.svelte";

export interface MenuItem {
  id:
    | "switch"
    | "newBranch"
    | "checkoutWorktree"
    | "newBranchWorktree"
    | "merge"
    | "openPr"
    | "createPr"
    | "pull"
    | "push"
    | "publish"
    | "copyName"
    | "rename"
    | "delete";
  label: string;
  disabled?: boolean;
  tooltip?: string;
}

export interface MenuCtx {
  name: string;
  isActive: boolean;
  isBase: boolean;
  ahead: number;
  behind: number;
  operationBusy: boolean;
  pr: BranchGitHub | null;
  /** `hidden` unless the repo has usable GitHub data. */
  github: "hidden" | "ok";
  /** Whether the branch has an upstream on origin (Create PR needs a pushed branch). */
  hasOriginUpstream: boolean;
  /** Whether the branch has an upstream on any remote; without one, Push becomes Publish. */
  hasUpstream: boolean;
  /** False when no compare URL can be built (not a fork and no known base): Create PR is hidden (it is also hidden on the base branch). */
  canCreatePr: boolean;
  /** Name of the active branch, for the "Merge into <active>" label. */
  activeName?: string;
  /** Only a main checkout (`RepoInfo.parent === null`) creates worktrees: the worktree items need it. */
  isMainCheckout: boolean;
  /** Folder of the linked worktree that has the branch checked out: Switch and Delete are blocked. */
  worktree?: string;
}

const BUSY_TIP = "A merge or rebase is in progress";
const MAIN_TIP = "Checked out in the main checkout";

/** Tooltip of Switch and Delete for a branch that lives in a worktree. */
export const worktreeTip = (folder: string): string => `Checked out in worktree ${folder}`;

/** Context menu items of a branch row, in mock 06 order. Items of unbuilt specs are omitted. */
export function branchMenuItems(ctx: MenuCtx, f: Pick<typeof features, "remote" | "github"> = features): MenuItem[] {
  const items: MenuItem[] = [];
  const busy = ctx.operationBusy ? { disabled: true, tooltip: BUSY_TIP } : {};
  const locked = ctx.worktree ? { disabled: true, tooltip: worktreeTip(ctx.worktree) } : busy;
  if (!ctx.isActive) items.push({ id: "switch", label: "Switch", ...locked });
  items.push({
    id: "newBranch",
    label: "New branch from this…",
    ...(ctx.operationBusy && !ctx.isActive ? { disabled: true, tooltip: BUSY_TIP } : {}),
  });
  if (ctx.isMainCheckout) {
    // "HEAD" is the detached row: no branch to check out (git refuses a branch checked out elsewhere).
    if (ctx.name !== "HEAD") {
      const taken = ctx.isActive
        ? { disabled: true, tooltip: MAIN_TIP }
        : ctx.worktree
          ? { disabled: true, tooltip: worktreeTip(ctx.worktree) }
          : {};
      items.push({ id: "checkoutWorktree", label: "Check out in new worktree", ...taken });
    }
    items.push({ id: "newBranchWorktree", label: "New branch from this in new worktree…" });
  }
  if (f.remote && !ctx.isActive) {
    items.push({ id: "merge", label: `Merge into ${ctx.activeName ?? "active branch"}`, ...busy });
  }
  if (f.github && ctx.github === "ok") {
    const open = ctx.pr?.pr?.state.kind === "open" ? ctx.pr.pr : null;
    if (open) items.push({ id: "openPr", label: `Open PR #${open.number} on GitHub` });
    else if (ctx.canCreatePr && !ctx.isBase)
      items.push({
        id: "createPr",
        label: "Create PR",
        ...(ctx.hasOriginUpstream ? {} : { disabled: true, tooltip: "Publish the branch first" }),
      });
  }
  if (f.remote && ctx.behind > 0) items.push({ id: "pull", label: "Pull", ...locked });
  if (f.remote && ctx.ahead > 0) items.push({ id: "push", label: "Push" });
  if (f.remote && !ctx.hasUpstream) items.push({ id: "publish", label: "Publish" });
  items.push({ id: "copyName", label: "Copy name" });
  // "HEAD" is the detached row: no branch to rename.
  if (f.remote && ctx.name !== "HEAD") items.push({ id: "rename", label: "Rename…", ...busy });
  if (f.remote && !ctx.isBase && !ctx.isActive) items.push({ id: "delete", label: "Delete…", ...(ctx.worktree ? locked : {}) });
  return items;
}
