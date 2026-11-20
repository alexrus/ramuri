import { describe, expect, it } from "vitest";
import { branchMenuItems } from "./menu";

const ctx = { name: "f/x", isActive: false, isBase: false, ahead: 0, operationBusy: false, pr: null };
const all = { remote: true, github: true, terminals: false, allBranchesModal: false };
const none = { remote: false, github: false, terminals: false, allBranchesModal: false };
const ids = (c: Parameters<typeof branchMenuItems>[0], f = all) => branchMenuItems(c, f).map((i) => i.id);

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

  it("menu_hides_unbuilt_specs", () => {
    expect(ids(ctx, none)).toEqual(["switch", "newBranch", "copyName"]);
  });

  it("menu_order_and_labels", () => {
    const items = branchMenuItems(
      { ...ctx, ahead: 1, pr: { pr: { number: 44, url: "u" }, checks: "none", merged: false }, activeName: "feature_1" },
      all,
    );
    expect(items.map((i) => i.label)).toEqual([
      "Switch",
      "New branch from this…",
      "Merge into feature_1",
      "Open PR #44 on GitHub",
      "Push",
      "Copy name",
      "Delete…",
    ]);
    expect(ids(ctx).slice(3, 5)).toEqual(["createPr", "copyName"]);
  });

  it("menu_push_only_when_ahead", () => {
    expect(ids(ctx)).not.toContain("push");
    expect(ids({ ...ctx, ahead: 2 })).toContain("push");
  });

  it("menu_switch_disabled_during_operation", () => {
    const sw = branchMenuItems({ ...ctx, operationBusy: true }, all).find((i) => i.id === "switch")!;
    expect(sw.disabled).toBe(true);
    expect(sw.tooltip).toBeTruthy();
  });
});
