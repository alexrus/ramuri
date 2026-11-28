import { describe, expect, it } from "vitest";
import type { LocalBranch } from "../generated/LocalBranch";
import type { RepoData } from "../generated/RepoData";
import { prefixSuggestions } from "./branchName";

const lb = (name: string): LocalBranch => ({ name, tipSha: "", tipTime: "", isHead: false, upstream: null, upstreamConfigured: false, mergedIntoBase: false, checkedOutIn: null });
const d = (names: string[]) => ({ localBranches: names.map(lb) }) as RepoData;

describe("branchName", () => {
  it("prefix_suggestions_ranked", () => {
    const data = d(["feat/a", "feat/b", "fix/a", "other/x", "plain"]);
    expect(prefixSuggestions(data, "f")).toEqual(["feat/", "fix/"]);
    expect(prefixSuggestions(data, "")).toEqual(["feat/", "fix/", "other/"]);
  });

  it("prefix_ties_sorted_by_name", () => {
    expect(prefixSuggestions(d(["b/1", "a/1"]), "")).toEqual(["a/", "b/"]);
  });

  it("prefix_excludes_exact_typed_prefix_and_nested", () => {
    expect(prefixSuggestions(d(["a/b/c"]), "a")).toEqual(["a/"]);
    expect(prefixSuggestions(d(["a/b"]), "a/")).toEqual([]);
  });
});
