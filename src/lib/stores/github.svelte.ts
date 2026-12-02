import { SvelteMap } from "svelte/reactivity";
import type { BranchGitHub } from "../generated/BranchGitHub";
import type { ChecksState } from "../generated/ChecksState";
import type { GitHubAuth } from "../generated/GitHubAuth";
import type { GitHubHealth } from "../generated/GitHubHealth";
import type { GitHubRepo } from "../generated/GitHubRepo";
import type { GitHubRepoStatus } from "../generated/GitHubRepoStatus";
import type { OpenPrList } from "../generated/OpenPrList";
import type { RepoGitHubState } from "../generated/RepoGitHubState";
import type { RepoId } from "../generated/RepoId";
import { getGithubAuth, getGithubHealth, getGithubStatuses, on } from "../ipc";
import { worstChecks } from "./checks";

export type { BranchGitHub, ChecksState, GitHubRepoStatus };

/** Status per repo, replaced whole by each `github-status` event. */
export const githubStatuses: Record<RepoId, GitHubRepoStatus> = $state({});

export const githubAuth: { value: GitHubAuth } = $state({
  value: { kind: "checking" },
});
export const githubHealth: { value: GitHubHealth | null } = $state({
  value: null,
});

/** Commit checks per repo then SHA; a missing SHA was never asked. */
const checks = new SvelteMap<RepoId, SvelteMap<string, ChecksState>>();
const prLists = new SvelteMap<RepoId, OpenPrList>();
/** Ids of the last `repos-changed` list: only these may be pruned, a repo not listed yet is new. */
let knownRepos = new Set<RepoId>();

export function branchGitHub(
  repoId: RepoId,
  name: string,
): BranchGitHub | null {
  return githubStatuses[repoId]?.branches[name] ?? null;
}

/** The worst checks state among the named branches (failed > running > passed > none). */
export function folderWorst(repoId: RepoId, names: string[]): ChecksState {
  return worstChecks(
    names.map((name) => branchGitHub(repoId, name)?.checks ?? "none"),
  );
}

export function repoGitHubState(
  repoId: RepoId,
): RepoGitHubState["kind"] | null {
  return githubStatuses[repoId]?.state.kind ?? null;
}

/** GitHub's metadata of the repo (owner, name, fork parent), if known. */
export function githubRepo(repoId: RepoId): GitHubRepo | null {
  return githubStatuses[repoId]?.repo ?? null;
}

/** `undefined`: never asked for this SHA. */
export function commitChecks(
  repoId: RepoId,
  sha: string,
): ChecksState | undefined {
  return checks.get(repoId)?.get(sha);
}

export function openPrs(repoId: RepoId): OpenPrList | null {
  return prLists.get(repoId) ?? null;
}

/** Fills the list only when no event set one yet, so a late fetch never overwrites a newer list. */
export function seedOpenPrs(repoId: RepoId, list: OpenPrList | null): void {
  if (list && !prLists.has(repoId)) prLists.set(repoId, list);
}

/** Checks and PR lists belong to the signed-in account: dropped on leaving it or switching login. */
function setAuth(a: GitHubAuth): void {
  const prev = githubAuth.value;
  githubAuth.value = a;
  const switched =
    a.kind === "signedIn" && prev.kind === "signedIn" && a.login !== prev.login;
  if (a.kind !== "signedIn" || switched) {
    checks.clear();
    prLists.clear();
  }
}

let initPromise: Promise<void> | null = null;

/**
 * Loads the snapshots, then follows the GitHub events. Events seen before a snapshot lands win.
 * Idempotent: later calls share the first call's promise; a failed init can be retried.
 */
export function initGitHub(): Promise<void> {
  initPromise ??= doInit().catch((e: unknown) => {
    initPromise = null;
    throw e;
  });
  return initPromise;
}

async function doInit(): Promise<void> {
  const freshStatus = new Set<RepoId>();
  let freshAuth = false;
  let freshHealth = false;
  let reposListed = false;
  await Promise.all([
    on("github-auth", (a) => {
      freshAuth = true;
      setAuth(a);
    }),
    on("github-status", (s) => {
      freshStatus.add(s.repoId);
      githubStatuses[s.repoId] = s;
    }),
    on("commit-checks", ({ repoId, changes }) => {
      let per = checks.get(repoId);
      if (!per) checks.set(repoId, (per = new SvelteMap()));
      for (const [sha, state] of Object.entries(changes)) per.set(sha, state);
    }),
    on("open-prs", ({ repoId, list }) => prLists.set(repoId, list)),
    on("repos-changed", (repos) => {
      const live = new Set(repos.map((r) => r.id));
      const gone = (id: RepoId) => knownRepos.has(id) && !live.has(id);
      for (const key of Object.keys(githubStatuses)) {
        const id = Number(key);
        if (gone(id)) delete githubStatuses[id];
      }
      for (const id of [...checks.keys()]) if (gone(id)) checks.delete(id);
      for (const id of [...prLists.keys()]) if (gone(id)) prLists.delete(id);
      knownRepos = live;
      reposListed = true;
    }),
    on("github-health", (h) => {
      freshHealth = true;
      githubHealth.value = h;
    }),
  ]);
  const [auth, statuses, health] = await Promise.all([
    getGithubAuth(),
    getGithubStatuses(),
    getGithubHealth(),
  ]);
  if (!freshAuth && auth) setAuth(auth);
  if (!freshHealth && health) githubHealth.value = health;
  for (const s of statuses ?? [])
    if (!freshStatus.has(s.repoId)) githubStatuses[s.repoId] = s;
  // No `repos-changed` yet: the snapshot's repos are live, so the first
  // removal after startup can prune them.
  if (!reposListed) for (const s of statuses ?? []) knownRepos.add(s.repoId);
}
