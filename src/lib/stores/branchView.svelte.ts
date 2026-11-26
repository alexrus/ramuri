import { SvelteMap, SvelteSet } from "svelte/reactivity";
import {
  cancelGeneration,
  commit,
  detectGenerators,
  discard,
  generateCommitMessage,
  getBranchHistory,
  getCommit,
  getCommitFileDiff,
  getFileDiff,
  getWorktreeFiles,
  on,
  stage,
  unstage,
} from "../ipc";
import type { BranchHistory } from "../generated/BranchHistory";
import type { CommitFile } from "../generated/CommitFile";
import type { CommitInfo } from "../generated/CommitInfo";
import type { DiffSide } from "../generated/DiffSide";
import type { FileDiff } from "../generated/FileDiff";
import type { GeneratorAvailability } from "../generated/GeneratorAvailability";
import type { GeneratorJobEvent } from "../generated/GeneratorJobEvent";
import type { GenPhase } from "../generated/GenPhase";
import type { GitOutput } from "../generated/GitOutput";
import type { JobId } from "../generated/JobId";
import type { RepoId } from "../generated/RepoId";
import type { WorktreeFile } from "../generated/WorktreeFile";
import { accept, defaultTab, historyKey, isCheckedOut, type Held, type Tab } from "../branch-view/logic";
import {
  amendAllowed,
  displayLists,
  genErrorText,
  groupFiles,
  headSha,
  isUntracked,
  nextSelected,
  splitLists,
  stagePaths,
  groupStagePaths,
  viewSettings,
  type FileGroupView,
  type Selected,
  type Side,
} from "../branch-view/changes";
import { mergePage } from "../branch-view/history";
import { onSnapshotsChanged, snapshots } from "./snapshots.svelte";
import { onSettingsChanged, settings } from "./settings.svelte";

let tab = $state<Tab>("history");
let files = $state<WorktreeFile[] | null>(null);
let history = $state<BranchHistory | null>(null);
let filesError = $state<string | null>(null);
let historyError = $state<string | null>(null);
let loadingFiles = $state(false);
let loadingHistory = $state(false);

let cur: { repoId: RepoId; name: string } | null = null;
let branchKey = "";
let heldFiles: Held | null = null;
let heldHistory: Held | null = null;
let seenVersion = -1;
let loadedHistoryKey: string | null = null;
let historyGen = 0;
let pageLoading = false;
let unsubscribe: (() => void) | null = null;
/** `fileGroups` the files were grouped with (by value): file `group` indexes depend on it. */
let seenGroups = "";
// True until a snapshot with data picked the default tab (or the user picked one).
let pendingDefault = false;

// --- Changes tab (Task 10) ---
type Cli = "claude" | "codex";
interface Generation {
  jobId: JobId | null;
  startedAt: number;
  prevText: string;
  cli: Cli;
  /** Cancel clicked before the job id was known. */
  cancel: boolean;
}
export interface GenError {
  cli: Cli;
  text: string;
  stderr: string;
}

let curRepoId = $state<RepoId | null>(null);
/** Draft commit message per repo, for the app run. */
const drafts = new SvelteMap<RepoId, string>();
/** Amend is on for a repo while it has an entry: the field's text before Amend was checked. */
const amendPrev = new SvelteMap<RepoId, string>();
const generations = new SvelteMap<RepoId, Generation>();
const genErrors = new SvelteMap<RepoId, GenError>();
let toggledGroups = $state(new Map<string, boolean>());
let selectedFile = $state<Selected | null>(null);
let diff = $state<FileDiff | null>(null);
let diffError = $state<string | null>(null);
let loadingDiff = $state(false);
let diffFull = false;
let diffGen = 0;
/** Per repo: a commit started on one repo reports there even after switching away. */
const commitErrors = new SvelteMap<RepoId, string>();
const committing = new SvelteSet<RepoId>();
// History tab: commit details
let selectedCommit = $state<string | null>(null);
let commitInfo = $state<CommitInfo | null>(null);
let detailsError = $state<string | null>(null);
let selectedCommitFile = $state<string | null>(null);
/** Group header toggles of the open commit; cleared for every commit opened. */
let commitToggledGroups = $state(new Map<string, boolean>());
/** Group names as of the request: `CommitFile.group` indexes this list, not later settings. */
let commitGroupNames: string[] = [];
let commitDiff = $state<FileDiff | null>(null);
let commitDiffError = $state<string | null>(null);
let loadingCommitDiff = $state(false);
let commitDiffFull = false;
let commitGen = 0;
let commitDiffGen = 0;
let actionError = $state<string | null>(null);
let generators = $state<GeneratorAvailability | null>(null);
let genListening: Promise<unknown> | null = null;
/** Generator events that arrived before `generateCommitMessage` returned their job id. */
let earlyEvents: GeneratorJobEvent[] = [];

export const branchView = {
  get tab() {
    return tab;
  },
  get files() {
    return files;
  },
  get history() {
    return history;
  },
  get filesError() {
    return filesError;
  },
  get historyError() {
    return historyError;
  },
  get loadingFiles() {
    return loadingFiles;
  },
  get loadingHistory() {
    return loadingHistory;
  },
  get draft() {
    return curRepoId === null ? "" : (drafts.get(curRepoId) ?? "");
  },
  get amend() {
    return curRepoId !== null && amendPrev.has(curRepoId);
  },
  get toggledGroups() {
    return toggledGroups;
  },
  get selectedFile() {
    return selectedFile;
  },
  get diff() {
    return diff;
  },
  get diffError() {
    return diffError;
  },
  get loadingDiff() {
    return loadingDiff;
  },
  get selectedCommit() {
    return selectedCommit;
  },
  get commitInfo() {
    return commitInfo;
  },
  get detailsError() {
    return detailsError;
  },
  get selectedCommitFile() {
    return selectedCommitFile;
  },
  get commitDiff() {
    return commitDiff;
  },
  get commitDiffError() {
    return commitDiffError;
  },
  get loadingCommitDiff() {
    return loadingCommitDiff;
  },
  get generation() {
    return curRepoId === null ? null : (generations.get(curRepoId) ?? null);
  },
  get genError() {
    return curRepoId === null ? null : (genErrors.get(curRepoId) ?? null);
  },
  get commitError() {
    return curRepoId === null ? null : (commitErrors.get(curRepoId) ?? null);
  },
  get actionError() {
    return actionError;
  },
  get committing() {
    return curRepoId !== null && committing.has(curRepoId);
  },
  get generators() {
    return generators;
  },
};

const msg = (e: unknown) => (e instanceof Error ? e.message : typeof e === "string" ? e : JSON.stringify(e));
const data = () => (cur ? (snapshots.get(cur.repoId)?.data ?? null) : null);
const checkedOut = () => {
  const d = data();
  return !!d && !!cur && isCheckedOut(d, cur.name);
};

async function loadFiles() {
  if (!cur || !checkedOut()) return;
  const key = branchKey;
  const { repoId } = cur;
  loadingFiles = true;
  try {
    const r = await getWorktreeFiles(repoId);
    if (key !== branchKey) return;
    if (!accept(heldFiles, { key, version: r.version })) return;
    heldFiles = { key, version: r.version };
    files = r.files;
    filesError = null;
    reselect();
  } catch (e) {
    if (key !== branchKey) return;
    filesError = msg(e);
  } finally {
    if (key === branchKey) loadingFiles = false;
  }
}

async function loadHistory() {
  if (!cur) return;
  const key = branchKey;
  const { repoId, name } = cur;
  const d = data();
  const hKey = d ? historyKey(d, name) : "";
  const gen = ++historyGen;
  pageLoading = false;
  loadedHistoryKey = hKey;
  loadingHistory = true;
  try {
    const r = await getBranchHistory(repoId, name, null);
    if (key !== branchKey || gen !== historyGen) return;
    if (!accept(heldHistory, { key: `${key}#${hKey}`, version: r.version })) return;
    heldHistory = { key: `${key}#${hKey}`, version: r.version };
    history = { groups: r.groups, nextCursor: r.nextCursor };
    historyError = null;
  } catch (e) {
    if (key !== branchKey || gen !== historyGen) return;
    historyError = msg(e);
  } finally {
    if (key === branchKey && gen === historyGen) loadingHistory = false;
  }
}

function onSnapshot() {
  dropUnavailableAmend();
  if (!cur) return;
  const snap = snapshots.get(cur.repoId);
  if (!snap || snap.version === seenVersion) return;
  seenVersion = snap.version;
  const d = snap.data;
  if (!d) return;
  if (pendingDefault) {
    pendingDefault = false;
    tab = defaultTab(d, cur.name);
    if (tab === "changes") void loadFiles();
    else void loadHistory();
    return;
  }
  if (isCheckedOut(d, cur.name)) {
    if (tab === "changes") void loadFiles();
  } else if (tab === "changes") {
    tab = "history";
  }
  if (tab === "history" && historyKey(d, cur.name) !== loadedHistoryKey) void loadHistory();
}

const groupsOf = () => JSON.stringify(settings.value?.fileGroups ?? null);

function onSettings() {
  const g = groupsOf();
  if (g === seenGroups) return;
  seenGroups = g;
  if (tab === "changes") void loadFiles();
}

export function openBranch(repoId: RepoId, name: string): void {
  if (!unsubscribe) {
    const offSnapshots = onSnapshotsChanged(onSnapshot);
    const offSettings = onSettingsChanged(onSettings);
    unsubscribe = () => {
      offSnapshots();
      offSettings();
    };
  }
  seenGroups = groupsOf();
  dropUnavailableAmend();
  cur = { repoId, name };
  curRepoId = repoId;
  branchKey = `${repoId}:${name}`;
  toggledGroups = new Map();
  selectedFile = null;
  diff = null;
  diffError = null;
  loadingDiff = false;
  diffFull = false;
  diffGen++;
  actionError = null;
  resetCommit();
  const d = data();
  pendingDefault = !d;
  tab = d ? defaultTab(d, name) : "history";
  files = null;
  history = null;
  filesError = null;
  historyError = null;
  loadingFiles = false;
  loadingHistory = false;
  heldFiles = null;
  heldHistory = null;
  loadedHistoryKey = null;
  seenVersion = snapshots.get(repoId)?.version ?? -1;
  pageLoading = false;
  historyGen++;
  if (pendingDefault) return;
  if (tab === "changes") void loadFiles();
  else void loadHistory();
}

/** The view is gone: stop listening and drop every in-flight result. */
export function closeBranch(): void {
  unsubscribe?.();
  unsubscribe = null;
  cur = null;
  branchKey = "";
  pendingDefault = false;
  historyGen++;
  diffGen++;
  commitGen++;
  commitDiffGen++;
}

export function setTab(next: Tab): void {
  if (!cur) return;
  pendingDefault = false;
  if (next === tab) return;
  tab = next;
  if (next === "changes") {
    if (checkedOut()) void loadFiles();
  } else {
    const d = data();
    if (!history || (d && historyKey(d, cur.name) !== loadedHistoryKey)) void loadHistory();
  }
}

export async function loadMoreHistory(): Promise<void> {
  if (!cur || pageLoading || loadingHistory || !history || history.nextCursor === null) return;
  const key = branchKey;
  const gen = historyGen;
  const { repoId, name } = cur;
  const cursor = history.nextCursor;
  pageLoading = true;
  try {
    const r = await getBranchHistory(repoId, name, cursor);
    if (key !== branchKey || gen !== historyGen || !history || history.nextCursor !== cursor) return;
    history = mergePage(history, r);
  } catch (e) {
    if (key === branchKey && gen === historyGen) historyError = msg(e);
  } finally {
    if (key === branchKey && gen === historyGen) pageLoading = false;
  }
}

function resetCommit() {
  commitGen++;
  commitDiffGen++;
  selectedCommit = null;
  commitInfo = null;
  detailsError = null;
  selectedCommitFile = null;
  commitToggledGroups = new Map();
  commitGroupNames = [];
  commitDiff = null;
  commitDiffError = null;
  loadingCommitDiff = false;
  commitDiffFull = false;
}

/** The open commit's files by settings group, collapsed like the Changes tab. */
export function commitGroups(): FileGroupView<CommitFile>[] {
  const vs = viewSettings(settings.value);
  return groupFiles(commitInfo?.files ?? [], commitGroupNames, vs.threshold, commitToggledGroups, "commit");
}

export function toggleCommitGroup(key: string, collapsedNow: boolean): void {
  const next = new Map(commitToggledGroups);
  next.set(key, !collapsedNow);
  commitToggledGroups = next;
}

export function closeCommit(): void {
  resetCommit();
}

export async function selectCommit(sha: string): Promise<void> {
  if (!cur || selectedCommit === sha) return;
  resetCommit();
  selectedCommit = sha;
  const names = viewSettings(settings.value).groupNames;
  const gen = commitGen;
  const key = branchKey;
  try {
    const info = await getCommit(cur.repoId, sha);
    if (gen !== commitGen || key !== branchKey) return;
    commitGroupNames = names;
    commitInfo = info;
    // First file of the first expanded group, else the first file shown.
    const groups = commitGroups();
    const first = (groups.find((g) => !g.collapsed) ?? groups[0])?.files[0];
    if (first) selectCommitFile(first.path);
  } catch (e) {
    if (gen === commitGen && key === branchKey) detailsError = msg(e);
  }
}

async function loadCommitDiff() {
  const gen = ++commitDiffGen;
  const sha = selectedCommit;
  const f = commitInfo?.files.find((x) => x.path === selectedCommitFile);
  if (!cur || !sha || !f) {
    commitDiff = null;
    commitDiffError = null;
    loadingCommitDiff = false;
    return;
  }
  const key = branchKey;
  loadingCommitDiff = true;
  try {
    const d = await getCommitFileDiff(cur.repoId, sha, f.path, f.origPath, commitDiffFull);
    if (gen !== commitDiffGen || key !== branchKey) return;
    commitDiff = d;
    commitDiffError = null;
  } catch (e) {
    if (gen !== commitDiffGen || key !== branchKey) return;
    commitDiff = null;
    commitDiffError = msg(e);
  } finally {
    if (gen === commitDiffGen) loadingCommitDiff = false;
  }
}

export function selectCommitFile(path: string): void {
  if (selectedCommitFile === path) return;
  selectedCommitFile = path;
  commitDiff = null;
  commitDiffFull = false;
  void loadCommitDiff();
}

export function retryCommitDiff(): void {
  commitDiffError = null;
  void loadCommitDiff();
}

export function showFullCommitDiff(): void {
  commitDiffFull = true;
  void loadCommitDiff();
}

export function retry(): void {
  if (filesError) void loadFiles();
  if (historyError) void loadHistory();
}

// --- Changes tab ---

function currentLists() {
  const vs = viewSettings(settings.value);
  return displayLists(files ?? [], vs.stagedPosition, vs.groupNames, vs.threshold, toggledGroups);
}

function reselect() {
  const next = nextSelected(selectedFile, currentLists());
  const changed = next?.path !== selectedFile?.path || next?.side !== selectedFile?.side;
  if (changed) {
    selectedFile = next;
    diff = null;
    diffFull = false;
  }
  void loadDiff();
}

async function loadDiff() {
  const gen = ++diffGen;
  const sel = selectedFile;
  const f = sel ? files?.find((x) => x.path === sel.path) : undefined;
  if (!cur || !sel || !f) {
    diff = null;
    diffError = null;
    loadingDiff = false;
    return;
  }
  const key = branchKey;
  const side: DiffSide = sel.side === "staged" ? "staged" : isUntracked(f) ? "untracked" : "unstaged";
  loadingDiff = true;
  try {
    const r = await getFileDiff(cur.repoId, f.path, f.origPath, side, diffFull);
    if (gen !== diffGen || key !== branchKey) return;
    diff = r.diff;
    diffError = null;
  } catch (e) {
    if (gen !== diffGen || key !== branchKey) return;
    diff = null;
    diffError = msg(e);
  } finally {
    if (gen === diffGen) loadingDiff = false;
  }
}

export function selectFile(path: string, side: Side): void {
  if (selectedFile?.path === path && selectedFile.side === side) return;
  selectedFile = { path, side };
  diff = null;
  diffFull = false;
  void loadDiff();
}

export function retryDiff(): void {
  diffError = null;
  void loadDiff();
}

export function showFullDiff(): void {
  diffFull = true;
  void loadDiff();
}

export function toggleGroup(key: string, collapsedNow: boolean): void {
  const next = new Map(toggledGroups);
  next.set(key, !collapsedNow);
  toggledGroups = next;
}

export function setDraft(text: string): void {
  if (curRepoId !== null) drafts.set(curRepoId, text);
}

/** Runs a write; its result shows up through the next snapshot, errors inline. */
async function write(run: () => Promise<GitOutput>): Promise<void> {
  const key = branchKey;
  actionError = null;
  try {
    const r = await run();
    if (key === branchKey && r.exitCode !== 0) {
      actionError = r.stderr.trim() || r.stdout.trim() || `git exited with ${r.exitCode ?? "a signal"}`;
    }
  } catch (e) {
    if (key === branchKey) actionError = msg(e);
  }
}

export function toggleFile(f: WorktreeFile, side: Side): Promise<void> {
  if (!cur) return Promise.resolve();
  const { repoId } = cur;
  const paths = stagePaths(f, side);
  return write(() => (side === "changes" ? stage(repoId, paths) : unstage(repoId, paths)));
}

export function stageAll(): Promise<void> {
  if (!cur || !files) return Promise.resolve();
  const { repoId } = cur;
  const paths = splitLists(files).changes.flatMap((f) => stagePaths(f, "changes"));
  if (paths.length === 0) return Promise.resolve();
  return write(() => stage(repoId, paths));
}

export function unstageAll(): Promise<void> {
  if (!cur || !files) return Promise.resolve();
  const { repoId } = cur;
  const paths = splitLists(files).staged.flatMap((f) => stagePaths(f, "staged"));
  if (paths.length === 0) return Promise.resolve();
  return write(() => unstage(repoId, paths));
}

/** Stages (Changes) or unstages (Staged) every file of one group in a single call. */
export function stageGroup(groupFiles: WorktreeFile[], side: Side): Promise<void> {
  if (!cur) return Promise.resolve();
  const { repoId } = cur;
  const paths = groupStagePaths(groupFiles, side);
  if (paths.length === 0) return Promise.resolve();
  return write(() => (side === "changes" ? stage(repoId, paths) : unstage(repoId, paths)));
}

export function discardFile(f: WorktreeFile, side: Side): Promise<void> {
  if (!cur || f.conflicted) return Promise.resolve();
  const { repoId } = cur;
  return write(() => discard(repoId, f.path, f.origPath, side));
}

/** Amend as the commit will run it: on, and still allowed by the snapshot. */
function amendFor(repoId: RepoId): boolean {
  const d = snapshots.get(repoId)?.data;
  return amendPrev.has(repoId) && !!d && amendAllowed(d);
}

export async function doCommit(): Promise<void> {
  if (!cur || committing.has(cur.repoId)) return;
  const repoId = cur.repoId;
  const message = drafts.get(repoId) ?? "";
  const amend = amendFor(repoId);
  committing.add(repoId);
  commitErrors.delete(repoId);
  try {
    const r = await commit(repoId, message, amend);
    if (r.exitCode === 0 && !r.cancelled && !r.timedOut) {
      // text typed while the commit ran is kept
      if ((drafts.get(repoId) ?? "") === message) drafts.set(repoId, "");
      amendPrev.delete(repoId);
      commitErrors.delete(repoId);
    } else {
      commitErrors.set(
        repoId,
        r.stderr.trim() ||
          r.stdout.trim() ||
          (r.timedOut ? "git commit timed out" : `git commit exited with ${r.exitCode ?? "a signal"}`),
      );
    }
  } catch (e) {
    commitErrors.set(repoId, msg(e));
  } finally {
    committing.delete(repoId);
  }
}

/** Amend turned unavailable (HEAD pushed, unborn, an operation started): same restore as unchecking it. */
function dropUnavailableAmend() {
  for (const repoId of [...amendPrev.keys()]) {
    const d = snapshots.get(repoId)?.data;
    if (!d || (amendAllowed(d) && d.operation.kind === "none")) continue;
    const prev = amendPrev.get(repoId) ?? "";
    amendPrev.delete(repoId);
    // a running generation owns the field: it restores `prevText` on failure
    const g = generations.get(repoId);
    if (g) g.prevText = prev;
    else drafts.set(repoId, prev);
  }
}

/** On with an empty field: fill it with HEAD's full message. Off: restore the text from before. */
export async function setAmend(on: boolean): Promise<void> {
  if (curRepoId === null) return;
  const repoId = curRepoId;
  // the field is locked while a generation runs, and the job was started for the current scope
  if (generations.has(repoId)) return;
  if (!on) {
    if (!amendPrev.has(repoId)) return;
    drafts.set(repoId, amendPrev.get(repoId) ?? "");
    amendPrev.delete(repoId);
    return;
  }
  if (amendPrev.has(repoId)) return;
  const prev = drafts.get(repoId) ?? "";
  amendPrev.set(repoId, prev);
  if (prev.trim() !== "") return;
  try {
    // the core takes hex ids only: HEAD's sha comes from the snapshot
    const d = snapshots.get(repoId)?.data;
    const sha = d ? headSha(d) : null;
    if (sha === null) return;
    const c = await getCommit(repoId, sha);
    if (!amendPrev.has(repoId) || (drafts.get(repoId) ?? "").trim() !== "") return;
    drafts.set(repoId, c.body ? `${c.subject}\n\n${c.body}` : c.subject);
  } catch (e) {
    if (amendPrev.has(repoId)) commitErrors.set(repoId, msg(e));
  }
}

/** Re-detects the generator CLIs (cheap; picks up a CLI installed while the app runs). */
export async function refreshGenerators(): Promise<void> {
  try {
    generators = await detectGenerators();
  } catch (e) {
    // keep the last known availability, but say detection failed
    actionError = `Couldn't detect generator CLIs: ${msg(e)}`;
  }
}

function applyGenPhase(repoId: RepoId, g: Generation, phase: GenPhase) {
  if (phase.kind === "started") return;
  generations.delete(repoId);
  if (phase.kind === "finished") {
    drafts.set(repoId, phase.message);
    return;
  }
  // the field was locked meanwhile: it returns to what it had
  drafts.set(repoId, g.prevText);
  const text = genErrorText(phase.failKind, g.cli);
  if (text !== null) genErrors.set(repoId, { cli: g.cli, text, stderr: phase.stderr });
}

function onGeneratorEvent(e: GeneratorJobEvent) {
  const g = generations.get(e.repoId);
  if (!g) return;
  if (g.jobId === null) {
    earlyEvents.push(e);
    return;
  }
  if (g.jobId === e.jobId) applyGenPhase(e.repoId, g, e.phase);
}

export async function generate(): Promise<void> {
  if (curRepoId === null) return;
  const repoId = curRepoId;
  const cli = viewSettings(settings.value).generator;
  if (cli === "none" || generations.has(repoId)) return;
  // same rule as the Generate button: no merge in progress, something staged unless amending
  const d = snapshots.get(repoId)?.data;
  if (!d || d.operation.kind !== "none") return;
  if (cur?.repoId !== repoId || !files) return;
  if (splitLists(files).staged.length === 0 && !amendFor(repoId)) return;
  genErrors.delete(repoId);
  const g: Generation = { jobId: null, startedAt: Date.now(), prevText: drafts.get(repoId) ?? "", cli, cancel: false };
  generations.set(repoId, g);
  try {
    genListening ??= on("generator-job", onGeneratorEvent).catch((e) => {
      genListening = null;
      throw e;
    });
    await genListening;
    const jobId = await generateCommitMessage(repoId, amendFor(repoId));
    g.jobId = jobId;
    const mine = earlyEvents.filter((e) => e.repoId === repoId);
    earlyEvents = earlyEvents.filter((e) => e.repoId !== repoId);
    for (const e of mine) {
      if (e.jobId === jobId && generations.get(repoId) === g) applyGenPhase(repoId, g, e.phase);
    }
    if (g.cancel && generations.get(repoId) === g) await cancelGeneration(jobId).catch((e) => reportCancelError(repoId, e));
  } catch (e) {
    earlyEvents = earlyEvents.filter((x) => x.repoId !== repoId);
    if (generations.get(repoId) === g) {
      generations.delete(repoId);
      genErrors.set(repoId, { cli, text: msg(e), stderr: "" });
    }
  }
}

export function cancelGenerate(): void {
  if (curRepoId === null) return;
  const repoId = curRepoId;
  const g = generations.get(repoId);
  if (!g) return;
  if (g.jobId === null) g.cancel = true;
  else void cancelGeneration(g.jobId).catch((e) => reportCancelError(repoId, e));
}

function reportCancelError(repoId: RepoId | null, e: unknown) {
  if (repoId !== null && repoId === curRepoId) actionError = `Couldn't cancel generation: ${msg(e)}`;
}
