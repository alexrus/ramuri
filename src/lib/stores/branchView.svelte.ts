import { getBranchHistory, getWorktreeFiles } from "../ipc";
import type { BranchHistory } from "../generated/BranchHistory";
import type { RepoId } from "../generated/RepoId";
import type { WorktreeFile } from "../generated/WorktreeFile";
import { accept, defaultTab, historyKey, isCheckedOut, type Held, type Tab } from "../branch-view/logic";
import { onSnapshotsChanged, snapshots } from "./snapshots.svelte";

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
let subscribed = false;
// True until a snapshot with data picked the default tab (or the user picked one).
let pendingDefault = false;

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

export function openBranch(repoId: RepoId, name: string): void {
  if (!subscribed) {
    subscribed = true;
    onSnapshotsChanged(onSnapshot);
  }
  cur = { repoId, name };
  branchKey = `${repoId}:${name}`;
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
    const groups = history.groups.map((g) => ({ ...g, commits: [...g.commits] }));
    for (const g of r.groups) {
      const into = groups.find((x) => x.kind === g.kind);
      if (into) {
        into.commits.push(...g.commits);
        into.total = g.total;
      } else groups.push(g);
    }
    history = { groups, nextCursor: r.nextCursor };
  } catch (e) {
    if (key === branchKey && gen === historyGen) historyError = msg(e);
  } finally {
    if (key === branchKey && gen === historyGen) pageLoading = false;
  }
}

export function retry(): void {
  if (filesError) void loadFiles();
  if (historyError) void loadHistory();
}
