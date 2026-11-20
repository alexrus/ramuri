// Stub until Spec 5: the exported API is fixed, Spec 5 replaces the implementation.
import type { ChecksState } from "../generated/ChecksState";
import type { RepoId } from "../generated/RepoId";

export type { ChecksState };

/** Spec 5 shape; `pr` is loosely typed until Spec 5 generates it. */
export interface BranchGitHub {
  pr: { number: number; url: string } | null;
  checks: ChecksState;
  merged: boolean;
}

export interface GitHubRepoStatus {
  repoId: RepoId;
  branches: Record<string, BranchGitHub>;
}

export const githubStatuses: Record<RepoId, GitHubRepoStatus> = {};

export function branchGitHub(repoId: RepoId, name: string): BranchGitHub | null {
  return githubStatuses[repoId]?.branches[name] ?? null;
}

const SEVERITY: ChecksState[] = ["none", "passed", "running", "failed"];

/** The worst checks state among the named branches (failed > running > passed > none). */
export function folderWorst(repoId: RepoId, names: string[]): ChecksState {
  let worst: ChecksState = "none";
  for (const name of names) {
    const checks = branchGitHub(repoId, name)?.checks ?? "none";
    if (SEVERITY.indexOf(checks) > SEVERITY.indexOf(worst)) worst = checks;
  }
  return worst;
}
