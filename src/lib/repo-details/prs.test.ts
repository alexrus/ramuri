import { describe, expect, it } from "vitest";
import type { OpenPr } from "../generated/OpenPr";
import type { OpenPrList } from "../generated/OpenPrList";
import type { GitHubRepoStatus } from "../generated/GitHubRepoStatus";
import { emptyLine, failedLine, prBoxState, tabCounts, tabRows } from "./prs";

const pr = (number: number, extra: Partial<OpenPr> = {}): OpenPr => ({
  number,
  url: `https://github.com/o/r/pull/${number}`,
  title: `t${number}`,
  authorLogin: "a",
  headRef: "h",
  baseRef: "main",
  createdAt: "2026-01-01T00:00:00Z",
  isDraft: false,
  reviewRequested: false,
  mine: false,
  status: { kind: "awaitingReview" },
  ...extra,
});
const list = (prs: OpenPr[]): OpenPrList => ({
  fetchedAt: "2026-01-01T00:00:00Z",
  stale: false,
  viewerLogin: "me",
  prs,
  truncated: false,
  reviewRequestedFailed: false,
  parentUnreachable: false,
});
const status = (state: GitHubRepoStatus["state"]): GitHubRepoStatus => ({
  repoId: 1,
  fetchedAt: null,
  state,
  stale: false,
  repo: null,
  branches: {},
});

describe("prs", () => {
  const l = list([pr(1, { reviewRequested: true }), pr(2, { mine: true }), pr(3), pr(4, { mine: true, reviewRequested: true })]);

  it("pr_tabs_count_and_filter", () => {
    expect(tabCounts(l)).toEqual({ review: 2, mine: 2, all: 4 });
    expect(tabRows(l, "review").map((p) => p.number)).toEqual([1, 4]);
    expect(tabRows(l, "mine").map((p) => p.number)).toEqual([2, 4]);
    expect(tabRows(l, "all").map((p) => p.number)).toEqual([1, 2, 3, 4]);
  });

  it("review_failed_line_and_count", () => {
    const failed = { ...l, reviewRequestedFailed: true };
    expect(tabCounts(failed)).toEqual({ review: null, mine: 2, all: 4 });
    expect(failedLine(failed, "review")).toBe("Couldn't load review requests");
    expect(failedLine(failed, "mine")).toBeNull();
    expect(failedLine(l, "review")).toBeNull();
  });

  it("parent_unreachable_line_and_counts", () => {
    const unreachable = { ...list([]), parentUnreachable: true };
    expect(failedLine(unreachable, "review")).toBe("Can't reach the parent repository");
    expect(failedLine(unreachable, "mine")).toBe("Can't reach the parent repository");
    expect(failedLine(unreachable, "all")).toBe("Can't reach the parent repository");
    expect(tabCounts(unreachable)).toEqual({ review: null, mine: null, all: null });
  });

  it("pr_empty_lines", () => {
    expect(emptyLine("review")).toBe("No pull requests waiting for your review");
    expect(emptyLine("mine")).toBe("You have no open pull requests");
    expect(emptyLine("all")).toBe("No open pull requests");
  });

  it("pr_box_state_variants", () => {
    const signedIn = { kind: "signedIn", login: "alex" } as const;
    expect(prBoxState(status({ kind: "signedOut" }), { kind: "signedOut" })).toEqual({ kind: "signedOut" });
    expect(prBoxState(undefined, { kind: "ghMissing" })).toEqual({ kind: "signedOut" });
    expect(prBoxState(status({ kind: "noGitHubRemote" }), signedIn)).toEqual({ kind: "noGitHub" });
    expect(prBoxState(status({ kind: "ok" }), signedIn)).toEqual({ kind: "list" });
    expect(prBoxState(undefined, signedIn)).toEqual({ kind: "list" });
    expect(prBoxState(status({ kind: "unavailable", message: "Can't access o/r" }), signedIn)).toEqual({
      kind: "unavailable",
      text: "Can't access o/r with alex's account",
    });
    expect(prBoxState(status({ kind: "unavailable", message: "Can't access o/r" }), { kind: "tokenRejected" })).toEqual({
      kind: "unavailable",
      text: "Can't access o/r",
    });
  });

  it("checking_without_status_is_list", () => {
    expect(prBoxState(undefined, { kind: "checking" })).toEqual({ kind: "list" });
  });
});
