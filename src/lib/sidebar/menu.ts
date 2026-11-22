import { features } from "../features";
import type { BranchGitHub } from "../stores/github.svelte";

export interface MenuItem {
  id: "switch" | "newBranch" | "merge" | "openPr" | "createPr" | "push" | "copyName" | "delete";
  label: string;
  disabled?: boolean;
  tooltip?: string;
}

export interface MenuCtx {
  name: string;
  isActive: boolean;
  isBase: boolean;
  ahead: number;
  operationBusy: boolean;
  pr: BranchGitHub | null;
  /** Name of the active branch, for the "Merge into <active>" label. */
  activeName?: string;
}

const BUSY_TIP = "A merge or rebase is in progress";

/** Context menu items of a branch row, in mock 06 order. Items of unbuilt specs are omitted. */
export function branchMenuItems(ctx: MenuCtx, f: Pick<typeof features, "remote" | "github"> = features): MenuItem[] {
  const items: MenuItem[] = [];
  const busy = ctx.operationBusy ? { disabled: true, tooltip: BUSY_TIP } : {};
  if (!ctx.isActive) items.push({ id: "switch", label: "Switch", ...busy });
  items.push({
    id: "newBranch",
    label: "New branch from this…",
    ...(ctx.operationBusy && !ctx.isActive ? { disabled: true, tooltip: BUSY_TIP } : {}),
  });
  if (f.remote && !ctx.isActive) {
    items.push({ id: "merge", label: `Merge into ${ctx.activeName ?? "active branch"}`, ...busy });
  }
  if (f.github) {
    items.push(
      ctx.pr?.pr
        ? { id: "openPr", label: `Open PR #${ctx.pr.pr.number} on GitHub` }
        : { id: "createPr", label: "Create PR" },
    );
  }
  if (f.remote && ctx.ahead > 0) items.push({ id: "push", label: "Push" });
  items.push({ id: "copyName", label: "Copy name" });
  if (f.remote && !ctx.isBase && !ctx.isActive) items.push({ id: "delete", label: "Delete…" });
  return items;
}
