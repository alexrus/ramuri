import type { GitHubAuth } from "../generated/GitHubAuth";
import type { GitHubRepoStatus } from "../generated/GitHubRepoStatus";
import type { OpenPr } from "../generated/OpenPr";
import type { OpenPrList } from "../generated/OpenPrList";
import type { PrStatus } from "../generated/PrStatus";

export type PrTab = "review" | "mine" | "all";
export const PR_TABS: PrTab[] = ["review", "mine", "all"];

export type PrBoxState =
  | { kind: "signedOut" }
  | { kind: "noGitHub" }
  | { kind: "unavailable"; text: string }
  | { kind: "list" };

const matches = (p: OpenPr, tab: PrTab): boolean =>
  tab === "all" || (tab === "review" ? p.reviewRequested : p.mine);

export function tabRows(list: OpenPrList, tab: PrTab): OpenPr[] {
  return list.prs.filter((p) => matches(p, tab));
}

export function tabCounts(list: OpenPrList): Record<PrTab, number> {
  return {
    review: tabRows(list, "review").length,
    mine: tabRows(list, "mine").length,
    all: list.prs.length,
  };
}

export function emptyLine(tab: PrTab): string {
  if (tab === "review") return "No pull requests waiting for your review";
  if (tab === "mine") return "You have no open pull requests";
  return "No open pull requests";
}

export function prBoxState(status: GitHubRepoStatus | undefined, auth: GitHubAuth): PrBoxState {
  const state = status?.state;
  if (state?.kind === "noGitHubRemote") return { kind: "noGitHub" };
  if (state?.kind === "signedOut") return { kind: "signedOut" };
  if (state?.kind === "unavailable") {
    const text = auth.kind === "signedIn" ? `${state.message} with ${auth.login}'s account` : state.message;
    return { kind: "unavailable", text };
  }
  if (!state && auth.kind !== "signedIn" && auth.kind !== "checking") return { kind: "signedOut" };
  return { kind: "list" };
}

export const PR_STATUS_LABEL: Record<PrStatus["kind"], string> = {
  draft: "Draft",
  conflicts: "Conflicts",
  ciFailed: "CI failed",
  ciRunning: "CI running",
  changesRequested: "Changes requested",
  awaitingReview: "Awaiting review",
  readyToMerge: "Ready to merge",
};
