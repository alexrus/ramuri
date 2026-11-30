import { describe, expect, it } from "vitest";
import { branchMenuItems } from "./menu";

const ctx = {
  name: "f/x",
  isActive: false,
  isBase: false,
  ahead: 0,
  behind: 0,
  operationBusy: false,
  pr: null,
  github: "ok" as "hidden" | "ok",
  hasOriginUpstream: true,
  hasUpstream: true,
  canCreatePr: true,
  // The worktree items have their own tests; the order tests above them stay unchanged.
  isMainCheckout: false,
};
const prOf = (state: "open" | "merged", number = 44): any => ({
  pr: {
    number,
    url: "u",
    title: "t",
    state: { kind: state },
    isDraft: false,
    headSha: "abc",
    baseRef: "main",
  },
  checks: "none",
  merged: state === "merged",
});
const all = {
  remote: true,
  github: true,
  terminals: false,
  allBranchesModal: false,
};
const none = {
  remote: false,
  github: false,
  terminals: false,
  allBranchesModal: false,
};
const ids = (c: Parameters<typeof branchMenuItems>[0], f = all) =>
  branchMenuItems(c, f).map((i) => i.id);

describe("menu", () => {
  it("menu_active_hides_switch_merge", () => {
    const r = ids({ ...ctx, isActive: true });
    expect(r).not.toContain("switch");
    expect(r).not.toContain("merge");
    expect(r).toContain("newBranch");
  });

  it("menu_base_hides_delete", () => {
    expect(ids({ ...ctx, isBase: true })).not.toContain("delete");
    expect(ids(ctx)).toContain("delete");
  });

  it("create_pr_hidden_on_base", () => {
    expect(ids({ ...ctx, isBase: true })).not.toContain("createPr");
    expect(ids({ ...ctx, isBase: true, isActive: true })).not.toContain("createPr");
    expect(ids({ ...ctx, isBase: true, hasOriginUpstream: false })).not.toContain("createPr");
    expect(ids({ ...ctx, isBase: true, pr: prOf("open") })).toContain("openPr");
    expect(ids(ctx)).toContain("createPr");
  });

  it("menu_shows_remote_after_spec_4", () => {
    const r = ids({ ...ctx, ahead: 1 });
    expect(r).toContain("merge");
    expect(r).toContain("push");
    expect(r).toContain("delete");
  });

  it("menu_merge_hidden_on_active_disabled_during_operation", () => {
    expect(ids({ ...ctx, isActive: true })).not.toContain("merge");
    const m = branchMenuItems({ ...ctx, operationBusy: true }, all).find(
      (i) => i.id === "merge",
    )!;
    expect(m.disabled).toBe(true);
    expect(m.tooltip).toBeTruthy();
  });

  it("rename_item", () => {
    const r = ids(ctx);
    expect(r.indexOf("rename")).toBe(r.indexOf("delete") - 1);
    expect(ids({ ...ctx, isActive: true })).toContain("rename");
    expect(ids({ ...ctx, isBase: true })).toContain("rename");
    const label = branchMenuItems(ctx, all).find((i) => i.id === "rename")!.label;
    expect(label).toBe("Rename…");
  });

  it("rename_hidden_on_detached_head", () => {
    expect(ids({ ...ctx, name: "HEAD", isActive: true })).not.toContain("rename");
  });

  it("rename_busy", () => {
    const m = branchMenuItems({ ...ctx, operationBusy: true }, all).find((i) => i.id === "rename")!;
    expect(m.disabled).toBe(true);
    expect(m.tooltip).toBe("A merge or rebase is in progress");
  });

  it("menu_delete_hidden_on_base_and_active", () => {
    expect(ids({ ...ctx, isBase: true })).not.toContain("delete");
    expect(ids({ ...ctx, isActive: true })).not.toContain("delete");
  });

  it("new_branch_from_other_disabled_during_operation", () => {
    const find = (c: Parameters<typeof branchMenuItems>[0]) =>
      branchMenuItems(c, all).find((i) => i.id === "newBranch")!;
    const other = find({ ...ctx, operationBusy: true });
    expect(other.disabled).toBe(true);
    expect(other.tooltip).toBeTruthy();
    expect(
      find({ ...ctx, isActive: true, operationBusy: true }).disabled,
    ).toBeUndefined();
  });

  it("menu_hides_unbuilt_specs", () => {
    expect(ids(ctx, none)).toEqual(["switch", "newBranch", "copyName"]);
  });

  it("menu_order_and_labels", () => {
    const items = branchMenuItems(
      {
        ...ctx,
        ahead: 1,
        pr: {
          pr: {
            number: 44,
            url: "u",
            title: "t",
            state: { kind: "open" },
            isDraft: false,
            headSha: "abc",
            baseRef: "main",
          },
          checks: "none",
          merged: false,
        },
        activeName: "feature_1",
      },
      all,
    );
    expect(items.map((i) => i.label)).toEqual([
      "Switch",
      "New branch from this…",
      "Merge into feature_1",
      "Open PR #44 on GitHub",
      "Push",
      "Copy name",
      "Rename…",
      "Delete…",
    ]);
    expect(ids(ctx).slice(3, 5)).toEqual(["createPr", "copyName"]);
  });

  it("menu_push_only_when_ahead", () => {
    expect(ids(ctx)).not.toContain("push");
    expect(ids({ ...ctx, ahead: 2 })).toContain("push");
  });

  it("menu_publish_when_no_upstream", () => {
    const l = ids({ ...ctx, hasUpstream: false, hasOriginUpstream: false });
    expect(l).toContain("publish");
    expect(l).not.toContain("push");
    expect(branchMenuItems({ ...ctx, hasUpstream: false }, all).find((i) => i.id === "publish")!.label).toBe("Publish");
    expect(ids(ctx)).not.toContain("publish");
    expect(ids({ ...ctx, hasUpstream: false }, none)).not.toContain("publish");
  });

  it("menu_publish_after_pull_slot", () => {
    const l = ids({ ...ctx, hasUpstream: false });
    expect(l.indexOf("publish")).toBe(l.indexOf("copyName") - 1);
  });

  it("menu_pull_only_when_behind", () => {
    expect(ids(ctx)).not.toContain("pull");
    expect(ids({ ...ctx, behind: 3 })).toContain("pull");
    expect(ids({ ...ctx, behind: 3 }, none)).not.toContain("pull");
  });

  it("menu_pull_before_push", () => {
    const l = ids({ ...ctx, ahead: 1, behind: 1 });
    expect(l.indexOf("pull")).toBe(l.indexOf("push") - 1);
    expect(branchMenuItems({ ...ctx, behind: 1 }, all).find((i) => i.id === "pull")!.label).toBe("Pull");
  });

  it("menu_pull_disabled_during_operation", () => {
    const p = branchMenuItems({ ...ctx, behind: 1, operationBusy: true }, all).find((i) => i.id === "pull")!;
    expect(p).toMatchObject({ disabled: true, tooltip: "A merge or rebase is in progress" });
  });

  it("menu_pull_disabled_for_worktree_branch", () => {
    const p = branchMenuItems({ ...ctx, behind: 1, worktree: "wt-a" }, all).find((i) => i.id === "pull")!;
    expect(p).toMatchObject({ disabled: true, tooltip: "Checked out in worktree wt-a" });
  });

  it("menu_switch_disabled_during_operation", () => {
    const sw = branchMenuItems({ ...ctx, operationBusy: true }, all).find(
      (i) => i.id === "switch",
    )!;
    expect(sw.disabled).toBe(true);
    expect(sw.tooltip).toBeTruthy();
  });

  it("menu_shows_github_after_spec_5", () => {
    const item = branchMenuItems({ ...ctx, pr: prOf("open") }, all).find(
      (i) => i.id === "openPr",
    )!;
    expect(item.label).toBe("Open PR #44 on GitHub");
  });

  it("context_menu_open_vs_create_vs_hidden", () => {
    expect(ids(ctx)).toContain("createPr");
    expect(ids(ctx)).not.toContain("openPr");
    const merged = ids({ ...ctx, pr: prOf("merged") });
    expect(merged).toContain("createPr");
    expect(merged).not.toContain("openPr");
    const hidden = ids({ ...ctx, github: "hidden", pr: prOf("open") });
    expect(hidden).not.toContain("createPr");
    expect(hidden).not.toContain("openPr");
  });

  it("create_pr_disabled_without_upstream_tooltip", () => {
    const item = branchMenuItems({ ...ctx, hasOriginUpstream: false }, all).find(
      (i) => i.id === "createPr",
    )!;
    expect(item.disabled).toBe(true);
    expect(item.tooltip).toBe("Publish the branch first");
    const ok = branchMenuItems(ctx, all).find((i) => i.id === "createPr")!;
    expect(ok.disabled).toBeUndefined();
  });

  it("create_pr_hidden_when_compare_url_unknown", () => {
    expect(ids({ ...ctx, canCreatePr: false })).not.toContain("createPr");
    expect(ids({ ...ctx, canCreatePr: false, pr: prOf("open") })).toContain("openPr");
  });

  it("worktree_items_follow_new_branch", () => {
    const main = { ...ctx, isMainCheckout: true };
    const r = ids(main);
    const i = r.indexOf("newBranch");
    expect(r.slice(i, i + 3)).toEqual(["newBranch", "checkoutWorktree", "newBranchWorktree"]);
    const labels = branchMenuItems(main, all).map((x) => x.label);
    expect(labels).toContain("Check out in new worktree");
    expect(labels).toContain("New branch from this in new worktree…");
    // Not tied to the remote / GitHub features.
    expect(ids(main, none)).toEqual(["switch", "newBranch", "checkoutWorktree", "newBranchWorktree", "copyName"]);
  });

  it("checkout_worktree_disabled_on_active_branch", () => {
    const m = branchMenuItems({ ...ctx, isMainCheckout: true, isActive: true }, all).find((x) => x.id === "checkoutWorktree")!;
    expect(m.disabled).toBe(true);
    expect(m.tooltip).toBe("Checked out in the main checkout");
    const nb = branchMenuItems({ ...ctx, isMainCheckout: true, isActive: true }, all).find((x) => x.id === "newBranchWorktree")!;
    expect(nb.disabled).toBeUndefined();
  });

  it("checkout_worktree_disabled_on_worktree_branch", () => {
    const m = branchMenuItems({ ...ctx, isMainCheckout: true, worktree: "wt-a" }, all).find((x) => x.id === "checkoutWorktree")!;
    expect(m.disabled).toBe(true);
    expect(m.tooltip).toBe("Checked out in worktree wt-a");
  });

  it("checkout_worktree_absent_for_detached_head", () => {
    const r = ids({ ...ctx, isMainCheckout: true, name: "HEAD", isActive: true });
    expect(r).not.toContain("checkoutWorktree");
    expect(r).toContain("newBranchWorktree");
  });

  it("worktree_items_absent_outside_main_checkout", () => {
    const r = ids({ ...ctx, isMainCheckout: false });
    expect(r).not.toContain("checkoutWorktree");
    expect(r).not.toContain("newBranchWorktree");
  });
});
