import { getRepoGraph } from "../ipc";
import type { GraphCommit } from "../generated/GraphCommit";
import type { GraphRef } from "../generated/GraphRef";
import type { GraphScope } from "../generated/GraphScope";
import type { RepoGraphPage } from "../generated/RepoGraphPage";
import type { RepoId } from "../generated/RepoId";
import { emptyLanes, layoutPage, type LaneRow, type LaneState } from "../tree/lanes";
import { extendAncestors, graphKey, pillsBySha, type Pill } from "../tree/logic";
import { CommitInspector } from "./commitInspector.svelte";
import { onSnapshotsChanged, snapshots } from "./snapshots.svelte";

export interface TreeOptions {
  scope: "all" | "local" | "this";
  remotes: boolean;
  tags: boolean;
  focus: string | null;
}

/** Most pages one seek (Focus, branch tip) loads before it gives up (D6). */
export const SEEK_PAGE_LIMIT = 20;

const DEFAULT_OPTIONS: TreeOptions = { scope: "all", remotes: true, tags: true, focus: null };

/** Toolbar state per repo, for the app run. */
const optionsByRepo = new Map<RepoId, TreeOptions>();

// --- what is open ---
let curRepoId = $state<RepoId | null>(null);
let curBranch = $state("");
let options = $state.raw<TreeOptions>(DEFAULT_OPTIONS);
let unsubscribe: (() => void) | null = null;
/** Repo `treeCommits` holds a selection for. */
let selectionRepo: RepoId | null = null;

// --- loaded pages ---
/** What the loaded pages were requested for; null when nothing reusable is held. */
let loaded: { repoId: RepoId; scope: string; graphKey: string } | null = null;
let rows = $state.raw<LaneRow[]>([]);
let commits = $state.raw<Map<string, GraphCommit>>(new Map());
let rowIndex = new Map<string, number>();
let lanes: LaneState = emptyLanes;
let tips: string[] | null = null;
let nextOffset: number | null = 0;
let refs = $state.raw<GraphRef[] | null>(null);
let unpushed = $state.raw<Set<string>>(new Set());
let detachedHead = $state<string | null>(null);
let localBranches = $state.raw<string[]>([]);
let focusSet = $state.raw<Set<string> | null>(null);
let focusTip: string | null = null;
let loading = $state(false);
let pageLoading = $state(false);
let error = $state<string | null>(null);
let done = $state(false);
let scrollTarget = $state<number | null>(null);
/** The graph changed while the user was deep in it or had a commit open: Refresh reloads it (D7). */
let stale = $state(false);
/** Pages appended since the last clear. */
let pageCount = 0;

/** Bumped on every reload / close / repo switch: older responses are dropped. */
let gen = 0;
let inFlight: Promise<void> | null = null;
/** Row to scroll to once its page is loaded. */
let pending: "branch" | "focus" | null = null;
/** Pages the current seek has requested. */
let seekPages = 0;
/** The first page in flight seeks a scroll target (`openTree` / scope / retry / Focus), not a snapshot reload. */
let seekOnLoad = false;
/** After a reload: drop the selection if its sha is not loaded once seeking ends. */
let checkSelection = false;

export const treeCommits = new CommitInspector(() =>
  curRepoId === null ? null : { repoId: curRepoId, key: `tree:${curRepoId}` },
);

const aheadBehind = (repoId: RepoId | null) => {
  const m = new Map<string, { ahead: number; behind: number }>();
  const d = repoId === null ? null : snapshots.get(repoId)?.data;
  for (const b of d?.localBranches ?? []) {
    if (b.upstream) m.set(b.name, { ahead: b.upstream.ahead, behind: b.upstream.behind });
  }
  return m;
};

const pills = $derived.by((): Map<string, Pill[]> => {
  if (!refs) return new Map();
  return pillsBySha(refs, {
    remotes: options.remotes,
    tags: options.tags,
    branch: curBranch,
    detachedHead,
    aheadBehind: aheadBehind(curRepoId),
  });
});

export const tree = {
  get rows() {
    return rows;
  },
  get commits() {
    return commits;
  },
  get pills() {
    return pills;
  },
  get unpushed() {
    return unpushed;
  },
  get options() {
    return options;
  },
  get localBranches() {
    return localBranches;
  },
  get focusSet() {
    return focusSet;
  },
  get loading() {
    return loading;
  },
  get pageLoading() {
    return pageLoading;
  },
  get error() {
    return error;
  },
  get done() {
    return done;
  },
  get scrollTarget() {
    return scrollTarget;
  },
  get stale() {
    return stale;
  },
};

const msg = (e: unknown) => (e instanceof Error ? e.message : typeof e === "string" ? e : JSON.stringify(e));

function scopeOf(o: TreeOptions, branch: string): GraphScope {
  if (o.scope === "local") return { kind: "local" };
  if (o.scope === "this") return { kind: "thisBranch", name: branch };
  return { kind: "all" };
}

function currentGraphKey(repoId: RepoId): string {
  const d = snapshots.get(repoId)?.data;
  return d ? graphKey(d) : "";
}

const localTip = (name: string) => refs?.find((r) => r.kind === "local" && r.name === name)?.sha ?? null;

function targetSha(kind: "branch" | "focus"): string | null {
  if (kind === "focus") return focusTip;
  return curBranch === "HEAD" ? detachedHead : localTip(curBranch);
}

function clearPages() {
  rows = [];
  commits = new Map();
  rowIndex = new Map();
  lanes = emptyLanes;
  tips = null;
  nextOffset = 0;
  refs = null;
  unpushed = new Set();
  detachedHead = null;
  localBranches = [];
  focusSet = null;
  focusTip = null;
  done = false;
  scrollTarget = null;
  pageCount = 0;
}

function appendPage(page: RepoGraphPage) {
  const from = rows.length;
  const laid = layoutPage(page.commits, lanes);
  lanes = laid.state;
  const nextCommits = new Map(commits);
  for (const c of page.commits) nextCommits.set(c.sha, c);
  laid.rows.forEach((r, i) => rowIndex.set(r.sha, from + i));
  commits = nextCommits;
  rows = [...rows, ...laid.rows];
  pageCount++;
  nextOffset = page.nextOffset;
  done = page.nextOffset === null;
  localBranches = focusChips();
  if (focusTip !== null && (focusSet || rowIndex.has(focusTip))) {
    // the set starts once the focus tip's row is loaded
    const s = new Set(focusSet ?? []);
    extendAncestors(s, rows, focusSet ? from : 0, focusTip);
    focusSet = s;
  }
}

/** Local branches for Focus; scope `this` lists only those whose tip is loaded. */
function focusChips(): string[] {
  const locals = (refs ?? []).filter((x) => x.kind === "local");
  const shown = options.scope === "this" ? locals.filter((x) => commits.has(x.sha)) : locals;
  return shown.map((x) => x.name);
}

function startSeek(kind: "branch" | "focus") {
  pending = kind;
  seekPages = 0;
}

/** Recomputes `focusSet` from scratch for the current focus option; null (nothing dimmed) until the tip row is loaded. */
function applyFocus() {
  const name = options.focus;
  focusTip = name === null ? null : localTip(name);
  if (focusTip === null || !rowIndex.has(focusTip)) {
    focusSet = null;
    return;
  }
  const s = new Set<string>();
  extendAncestors(s, rows, 0, focusTip);
  focusSet = s;
}

/** Seeking ended (found, absent, or nothing to seek). */
function settle() {
  pending = null;
  if (!checkSelection) return;
  checkSelection = false;
  const sel = treeCommits.selectedCommit;
  if (sel !== null && !commits.has(sel)) treeCommits.close();
}

/** Moves the pending scroll target forward: scroll when its row exists, else load the next page. */
function advance() {
  if (curRepoId === null || loading || error !== null) return;
  if (pending === null) {
    settle();
    return;
  }
  const sha = targetSha(pending);
  const i = sha === null ? undefined : rowIndex.get(sha);
  if (i !== undefined) {
    // every found target is a new scroll: passing through null lets the view scroll to the same row again
    scrollTarget = null;
    scrollTarget = i;
  }
  if (i !== undefined || sha === null || done || seekPages >= SEEK_PAGE_LIMIT) {
    // a focus tip that was not found dims nothing
    if (i === undefined && pending === "focus") focusSet = null;
    settle();
    return;
  }
  seekPages++;
  void nextPage();
}

/**
 * Drops the held pages and loads the first one; `clear` empties the view right away.
 * `seek`: scroll to the branch / focus tip once loaded. A snapshot reload never seeks,
 * so the view does not jump while the user reads the graph.
 */
async function reload(clear: boolean, seek: boolean) {
  if (curRepoId === null) return;
  const repoId = curRepoId;
  const scope = scopeOf(options, curBranch);
  const g = ++gen;
  inFlight = null;
  pageLoading = false;
  loaded = { repoId, scope: JSON.stringify(scope), graphKey: currentGraphKey(repoId) };
  stale = false;
  if (clear) clearPages();
  error = null;
  loading = true;
  pending = null;
  seekOnLoad = seek;
  checkSelection = true;
  try {
    const r = await getRepoGraph(repoId, scope, null, 0);
    if (g !== gen || curRepoId !== repoId) return;
    clearPages();
    tips = r.tips;
    refs = r.refs ?? [];
    unpushed = new Set(r.unpushed ?? []);
    detachedHead = r.detachedHead;
    applyFocus();
    appendPage(r);
    loading = false;
    // read now: Focus or a branch switch may have asked for a seek while the page loaded
    if (seekOnLoad) startSeek(focusTip !== null ? "focus" : "branch");
    else pending = null;
    seekOnLoad = false;
    advance();
  } catch (e) {
    if (g !== gen || curRepoId !== repoId) return;
    // nothing reusable: a reopen reloads
    loaded = null;
    clearPages();
    error = msg(e);
    loading = false;
  }
}

/** Loads the page after the loaded ones; concurrent callers share the request in flight. */
function nextPage(): Promise<void> {
  if (inFlight) return inFlight;
  // after a failed page only Retry loads again (no request on every scroll near the end)
  if (curRepoId === null || loading || error !== null || done || tips === null || nextOffset === null) {
    return Promise.resolve();
  }
  const repoId = curRepoId;
  const g = gen;
  const offset = nextOffset;
  const scope = scopeOf(options, curBranch);
  pageLoading = true;
  let run: Promise<void> | null = null;
  run = (async () => {
    try {
      const r = await getRepoGraph(repoId, scope, tips, offset);
      if (g !== gen || curRepoId !== repoId || nextOffset !== offset) return;
      appendPage(r);
      error = null;
      inFlight = null;
      pageLoading = false;
      // a page that adds nothing cannot bring the target closer
      if (r.commits.length === 0 && pending !== null) {
        if (pending === "focus" && (focusTip === null || !rowIndex.has(focusTip))) focusSet = null;
        pending = null;
      }
      advance();
    } catch (e) {
      if (g !== gen || curRepoId !== repoId) return;
      error = msg(e);
    } finally {
      if (g === gen && inFlight === run) {
        inFlight = null;
        pageLoading = false;
      }
    }
  })();
  inFlight = run;
  return run;
}

function onSnapshot() {
  if (curRepoId === null || !loaded || loaded.repoId !== curRepoId) return;
  const d = snapshots.get(curRepoId)?.data;
  if (!d) return;
  const k = graphKey(d);
  if (k === loaded.graphKey) return;
  // a reload keeps only page 1 and may drop the selection: deep in the graph or with
  // a commit open, wait for Refresh instead (D7)
  if (pageCount > 1 || treeCommits.selectedCommit !== null) {
    stale = true;
    return;
  }
  void reload(false, false);
}

/** Reloads page 1 for the current graph (no seek); the selection stays if its commit is loaded. */
/** Scrolls the graph to row `i`, even when it is already the target (e.g. keyboard moves). */
export function scrollToRow(i: number): void {
  // null first: the same index again still re-scrolls
  scrollTarget = null;
  scrollTarget = i;
}

export function refreshTree(): void {
  if (curRepoId === null) return;
  void reload(false, false);
}

export function openTree(repoId: RepoId, branch: string): void {
  unsubscribe ??= onSnapshotsChanged(onSnapshot);
  // Tree's selection survives a close / reopen of the same repo
  const keepSelection = selectionRepo === repoId;
  if (!keepSelection) treeCommits.reset();
  selectionRepo = repoId;
  curRepoId = repoId;
  curBranch = branch;
  // a close dropped the details / diff still loading: ask again
  if (keepSelection) treeCommits.resume();
  options = optionsByRepo.get(repoId) ?? DEFAULT_OPTIONS;
  const scope = scopeOf(options, branch);
  const keep =
    loaded !== null &&
    loaded.repoId === repoId &&
    options.scope !== "this" &&
    loaded.scope === JSON.stringify(scope) &&
    loaded.graphKey === currentGraphKey(repoId);
  if (!keep) {
    void reload(true, true);
    return;
  }
  // same pages: only emphasis and the scroll target change
  if (loading) {
    seekOnLoad = true;
    return;
  }
  startSeek("branch");
  advance();
}

/** The view is gone: stop listening and drop every in-flight result. */
export function closeTree(): void {
  // already closed: a second close changes nothing
  if (curRepoId === null && unsubscribe === null) return;
  unsubscribe?.();
  unsubscribe = null;
  gen++;
  // a first page still loading leaves nothing reusable
  if (loading) loaded = null;
  inFlight = null;
  pageLoading = false;
  loading = false;
  pending = null;
  seekOnLoad = false;
  // `checkSelection` is kept: the next settle (reopen) still checks the selection
  curRepoId = null;
  treeCommits.invalidate();
}

export function setTreeOption<K extends keyof TreeOptions>(k: K, v: TreeOptions[K]): void {
  if (curRepoId === null || options[k] === v) return;
  options = { ...options, [k]: v };
  optionsByRepo.set(curRepoId, options);
  if (k === "scope") {
    void reload(true, true);
  } else if (k === "focus") {
    if (loading) {
      if (v !== null) seekOnLoad = true; // the first page applies focus and seeks it
      return;
    }
    applyFocus();
    if (focusTip === null) return;
    startSeek("focus");
    advance();
  }
  // remotes / tags: `pills` recomputes
}

export function loadMoreTree(): Promise<void> {
  return nextPage();
}

export function retryTree(): void {
  if (curRepoId === null || error === null) return;
  if (tips === null) {
    void reload(true, true);
    return;
  }
  error = null;
  if (pending !== null) advance();
  else void nextPage();
}
