import { describe, expect, it } from "vitest";
import { bannerText, commitMergeState } from "./conflict";

const info = (over: any = {}): any => ({
  kind: { kind: "merge" },
  theirName: "feature",
  branch: null,
  ontoName: null,
  mergeMessage: null,
  conflicted: 2,
  ...over,
});

describe("conflict", () => {
  it("merge_banner_names_branches_and_count", () => {
    expect(bannerText(info(), "main")).toBe("Merging feature into main · 2 conflicted files");
    expect(bannerText(info({ conflicted: 1 }), "main")).toBe("Merging feature into main · 1 conflicted file");
  });
  it("rebase_banner_names_onto", () => {
    expect(
      bannerText(info({ kind: { kind: "rebase" }, branch: "main", ontoName: "origin/main", conflicted: 1 }), "main"),
    ).toBe("Rebasing main onto origin/main · 1 conflicted file");
  });
  it("cherry_pick_revert_and_none", () => {
    expect(bannerText(info({ kind: { kind: "cherryPick" } }), "main")).toBe(
      "A cherry-pick is in progress: finish or abort it in a terminal",
    );
    expect(bannerText(info({ kind: { kind: "revert" } }), "main")).toBe(
      "A revert is in progress: finish or abort it in a terminal",
    );
    expect(bannerText(info({ kind: { kind: "none" } }), "main")).toBeNull();
  });
  it("commit_merge_state", () => {
    expect(commitMergeState(0)).toEqual({ disabled: false, label: "Commit merge" });
    expect(commitMergeState(1)).toEqual({ disabled: true, label: "Resolve 1 conflict to commit" });
    expect(commitMergeState(2)).toEqual({ disabled: true, label: "Resolve 2 conflicts to commit" });
  });
});
