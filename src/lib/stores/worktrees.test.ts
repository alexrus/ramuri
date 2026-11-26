import { describe, expect, it } from "vitest";
import type { RepoInfo } from "../generated/RepoInfo";
import { childByRoot, childrenOf, ghRepoId, parentOf } from "./worktrees";

const repo = (id: number, parent: number | null = null): RepoInfo => ({
  id,
  root: `/r/${id}`,
  name: `r${id}`,
  identity: null,
  parent,
});
const repos = [repo(1), repo(2, 1), repo(3, 1), repo(4)];

describe("worktrees store helpers", () => {
  it("ghRepoId_maps_child_to_parent", () => {
    expect(ghRepoId(repos, 2)).toBe(1);
    expect(ghRepoId(repos, 1)).toBe(1);
    expect(ghRepoId(repos, 99)).toBe(99);
    expect(parentOf(repos, 3)).toBe(1);
    expect(parentOf(repos, 4)).toBeNull();
  });

  it("children_lookup", () => {
    expect(childrenOf(repos, 1).map((r) => r.id)).toEqual([2, 3]);
    expect(childByRoot(repos, 1, "/r/3")?.id).toBe(3);
    expect(childByRoot(repos, 4, "/r/3")).toBeNull();
    expect(childByRoot(repos, 1, "/nope")).toBeNull();
  });
});
