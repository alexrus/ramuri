import { untrack } from "svelte";
import type { RepoId } from "../generated/RepoId";
import type { RepoStats } from "../generated/RepoStats";
import type { StashList } from "../generated/StashList";
import {
  clearGithubInterest,
  getOpenPrs,
  getRepoStats,
  listStashes,
  setGithubInterest,
} from "../ipc";
import { seedOpenPrs } from "../stores/github.svelte";
import { repoStates } from "../stores/repoStates.svelte";
import { snapshots } from "../stores/snapshots.svelte";
import { baseTip, keepNewer } from "./logic";

type Stats = { version: number } & RepoStats;
type Stashes = { version: number } & StashList;

const empty = () => ({
  repoId: null as RepoId | null,
  stats: null as Stats | null,
  statsError: null as string | null,
  stashes: null as Stashes | null,
  stashError: null as string | null,
});

const state = $state(empty());
let stopEffects: (() => void) | null = null;

const message = (e: unknown): string =>
  e instanceof Error ? e.message : typeof e === "string" ? e : ((e as { message?: string })?.message ?? "Unknown error");

/** Results for a repo that is no longer shown are ignored. */
const shown = (repoId: RepoId) => state.repoId === repoId;

// Bumped per request; a reply counts only if it belongs to the latest request of a repo still shown.
let statsSeq = 0;
let stashSeq = 0;

async function loadStats(repoId: RepoId): Promise<void> {
  const seq = ++statsSeq;
  try {
    const next = await getRepoStats(repoId);
    if (seq !== statsSeq || !shown(repoId)) return;
    state.stats = keepNewer(state.stats, next);
    state.statsError = null;
  } catch (e) {
    if (seq === statsSeq && shown(repoId)) state.statsError = message(e);
  }
}

async function loadStashes(repoId: RepoId): Promise<void> {
  const seq = ++stashSeq;
  try {
    const next = await listStashes(repoId);
    if (seq !== stashSeq || !shown(repoId)) return;
    state.stashes = keepNewer(state.stashes, next);
    state.stashError = null;
  } catch (e) {
    if (seq === stashSeq && shown(repoId)) state.stashError = message(e);
  }
}

async function loadPrs(repoId: RepoId): Promise<void> {
  try {
    const list = await getOpenPrs(repoId);
    if (shown(repoId)) seedOpenPrs(repoId, list);
  } catch {
    // the open-prs event and the panel's own status line cover failures
  }
}

const fetchTime = (repoId: RepoId): number => {
  const at = repoStates.get(repoId)?.lastFetch?.at;
  return at ? Date.parse(at) : -Infinity;
};

/** One effect root while shown; each trigger compares with the value last seen. */
function watch(repoId: RepoId): void {
  let tip = untrack(() => baseTip(snapshots.get(repoId)?.data));
  let stashCount = untrack(() => snapshots.get(repoId)?.data?.stashCount ?? null);
  let seenFetch = untrack(() => fetchTime(repoId));
  stopEffects = $effect.root(() => {
    $effect(() => {
      const nextTip = baseTip(snapshots.get(repoId)?.data);
      if (nextTip === tip) return;
      tip = nextTip;
      untrack(() => void loadStats(repoId));
    });
    $effect(() => {
      // Plan's call: stashCount only; every version would spam git on each file save.
      const next = snapshots.get(repoId)?.data?.stashCount ?? null;
      if (next === stashCount) return;
      stashCount = next;
      untrack(() => void loadStashes(repoId));
    });
    $effect(() => {
      const at = fetchTime(repoId);
      if (!(at > seenFetch)) return;
      seenFetch = at;
      untrack(() => void loadStats(repoId));
    });
  });
}

function hide(): void {
  const repoId = state.repoId;
  if (repoId === null) return;
  stopEffects?.();
  stopEffects = null;
  statsSeq++;
  stashSeq++;
  Object.assign(state, empty());
  void clearGithubInterest(repoId)?.catch(() => {});
}

function show(repoId: RepoId): void {
  if (state.repoId === repoId) return;
  hide();
  state.repoId = repoId;
  void setGithubInterest(repoId, { history: null, repoDetails: true })?.catch(() => {});
  watch(repoId);
  void loadStats(repoId);
  void loadStashes(repoId);
  void loadPrs(repoId);
}

function reloadStashes(): void {
  if (state.repoId !== null) void loadStashes(state.repoId);
}

export const repoDetails = { state, show, hide, reloadStashes };
