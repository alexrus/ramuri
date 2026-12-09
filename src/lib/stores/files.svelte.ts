import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { getFileListing, getFileView, getLastCommitForPath, getWorktreeFiles, setUnsavedEdits, writeFile } from "../ipc";
import type { FileView } from "../generated/FileView";
import type { LastCommit } from "../generated/LastCommit";
import type { RepoId } from "../generated/RepoId";
import { accept, type Held } from "../branch-view/logic";
import { fileLetters, reconcileTabs } from "../files/logic";
import { onSnapshotsChanged, snapshots } from "./snapshots.svelte";

export type Filter = "all" | "changed";

interface Doc {
  view: FileView;
  /** Unsaved text; null when clean. */
  buffer: string | null;
  conflict: boolean;
  /** Stamp seen on disk when the conflict was found; `keepMine` adopts it. */
  disk: string | null;
}

/** Everything kept per (repo, source) for the app run. */
class Space {
  paths = $state<string[]>([]);
  letters = $state(new Map<string, string>());
  /** Paths with unstaged changes: their diff is on the Changes side, the rest on Staged. */
  unstaged = $state(new Set<string>());
  filter = $state<Filter>("all");
  tabs = $state<string[]>([]);
  preview = $state<string | null>(null);
  active = $state<string | null>(null);
  expanded = new SvelteSet<string>();
  docs = new SvelteMap<string, Doc>();
  held: Held | null = null;
  /** Bumped per path by every view request and save: only the latest one may set the view. */
  seq = new Map<string, number>();
  /** Last save per path: a new save waits for it, so both never send the same stamp. */
  saving = new Map<string, Promise<"saved" | "conflict" | "error">>();
  /** Last commit of the active path, and the path + stamp it was last asked for. */
  commit = $state<{ path: string; value: LastCommit | null } | null>(null);
  commitFor: string | null = null;
  commitSeq = 0;
  constructor(
    readonly key: string,
    readonly source: RepoId,
  ) {}
  visible(): string[] {
    return this.preview === null ? this.tabs : [...this.tabs, this.preview];
  }
}

const spaces = new SvelteMap<string, Space>();
let cur = $state<Space | null>(null);
let listLoading = $state(false);
let error = $state<string | null>(null);
let seenVersion = -1;
let unsubscribe: (() => void) | null = null;
let syncing = false;

const sendUnsaved = (has: boolean) =>
  void setUnsavedEdits(has).catch((e) => console.error("set_unsaved_edits failed", e));

/**
 * Call at startup: tells the backend whenever `hasUnsaved()` flips, so a quit asks first. Lives for
 * the app run. Starts by sending `false`: a webview reload drops the buffers but not the backend flag.
 */
export function initUnsavedSync(): void {
  if (syncing) return;
  syncing = true;
  let last = false;
  sendUnsaved(false);
  $effect.root(() => {
    $effect(() => {
      const has = hasUnsaved();
      if (has === last) return;
      last = has;
      sendUnsaved(has);
    });
  });
}

const loadedText = (d: Doc) => (d.view.content.kind === "text" ? d.view.content.text : null);
const dirtyOf = (sp: Space) => new Set([...sp.docs].filter(([, d]) => d.buffer !== null).map(([p]) => p));
const msg = (e: unknown) => (e instanceof Error ? e.message : typeof e === "string" ? e : JSON.stringify(e));

export const filesView = {
  get paths() {
    return cur?.paths ?? [];
  },
  get letters() {
    return cur?.letters ?? new Map<string, string>();
  },
  get unstaged() {
    return cur?.unstaged ?? new Set<string>();
  },
  get changedCount() {
    return cur?.letters.size ?? 0;
  },
  get filter(): Filter {
    return cur?.filter ?? "all";
  },
  get expanded(): Set<string> {
    return cur?.expanded ?? new Set<string>();
  },
  get tabs() {
    return cur?.tabs ?? [];
  },
  get preview() {
    return cur?.preview ?? null;
  },
  get active() {
    return cur?.active ?? null;
  },
  get view(): FileView | null {
    return cur?.active ? (cur.docs.get(cur.active)?.view ?? null) : null;
  },
  get loading() {
    if (!cur || error) return false;
    return listLoading || (cur.active !== null && !cur.docs.has(cur.active));
  },
  get error() {
    return error;
  },
  get dirtyPaths(): Set<string> {
    return cur ? dirtyOf(cur) : new Set<string>();
  },
  get conflict() {
    return !!(cur?.active && cur.docs.get(cur.active)?.conflict);
  },
  get conflictPaths(): Set<string> {
    return new Set(cur ? [...cur.docs].filter(([, d]) => d.conflict).map(([p]) => p) : []);
  },
  get lastCommit(): LastCommit | null {
    const c = cur?.commit;
    return c && c.path === cur?.active ? c.value : null;
  },
};

function put(sp: Space, path: string, patch: Partial<Doc>) {
  const d = sp.docs.get(path);
  if (d) sp.docs.set(path, { ...d, ...patch });
}

const nextSeq = (sp: Space, path: string) => {
  const n = (sp.seq.get(path) ?? 0) + 1;
  sp.seq.set(path, n);
  return n;
};

/** Fetch a view; a changed stamp replaces a clean doc and flags a dirty one. */
async function loadView(sp: Space, path: string) {
  const n = nextSeq(sp, path);
  try {
    const { version: _, ...view } = await getFileView(sp.source, path);
    if (sp.seq.get(path) !== n || !sp.visible().includes(path)) return;
    const d = sp.docs.get(path);
    if (d && d.buffer !== null) {
      if (view.stamp !== d.view.stamp) put(sp, path, { conflict: true, disk: view.stamp });
    } else {
      sp.docs.set(path, { view, buffer: null, conflict: false, disk: null });
      if (cur === sp) error = null;
    }
    loadCommit(sp, path);
  } catch (e) {
    if (cur === sp && sp.seq.get(path) === n) error = msg(e);
  }
}

/** Last commit of the active path; asked again only when its path or view stamp changes. */
function loadCommit(sp: Space, path: string) {
  const d = sp.docs.get(path);
  if (sp.active !== path || !d) return;
  const key = `${path}\0${d.view.stamp}`;
  if (sp.commitFor === key) return;
  sp.commitFor = key;
  const n = ++sp.commitSeq;
  getLastCommitForPath(sp.source, path).then(
    (value) => {
      if (sp.commitSeq === n) sp.commit = { path, value };
    },
    (e) => console.error("get_last_commit_for_path failed", e),
  );
}

/** Forget docs of paths no longer open (dirty ones are never dropped: they stay in `tabs`). */
function prune(sp: Space) {
  const open = new Set(sp.visible());
  for (const p of [...sp.docs.keys()]) if (!open.has(p)) sp.docs.delete(p);
  if (sp.active !== null && !open.has(sp.active)) {
    const next = sp.visible().at(-1) ?? null;
    if (next === null) sp.active = null;
    else show(sp, next);
  }
}

async function loadListing(sp: Space) {
  listLoading = true;
  try {
    const [l, f] = await Promise.all([getFileListing(sp.source), getWorktreeFiles(sp.source)]);
    const incoming = { key: sp.key, version: Math.min(l.version, f.version) };
    if (cur !== sp || !accept(sp.held, incoming)) return;
    sp.held = incoming;
    sp.paths = l.paths;
    sp.letters = fileLetters(f.files);
    sp.unstaged = new Set(f.files.filter((w) => w.worktreeStatus !== ".").map((w) => w.path));
    const r = reconcileTabs(sp.tabs, sp.preview, new Set(l.paths), sp.letters, dirtyOf(sp));
    sp.tabs = r.tabs;
    sp.preview = r.preview;
    prune(sp);
    error = null;
  } catch (e) {
    if (cur === sp) error = msg(e);
  } finally {
    if (cur === sp) listLoading = false;
  }
}

function refresh(sp: Space) {
  void loadListing(sp);
  if (sp.active !== null) void loadView(sp, sp.active);
}

function onSnapshot() {
  if (!cur) return;
  const v = snapshots.get(cur.source)?.version;
  if (v === undefined || v === seenVersion) return;
  seenVersion = v;
  refresh(cur);
}

export function openFiles(repoId: RepoId, source: RepoId): void {
  unsubscribe ??= onSnapshotsChanged(onSnapshot);
  initUnsavedSync();
  const key = `${repoId}:${source}`;
  let sp = spaces.get(key);
  if (!sp) spaces.set(key, (sp = new Space(key, source)));
  cur = sp;
  error = null;
  listLoading = false;
  seenVersion = snapshots.get(source)?.version ?? -1;
  refresh(sp);
}

/** The view is gone: stop listening; per-key state stays for the next open. */
export function closeFiles(): void {
  unsubscribe?.();
  unsubscribe = null;
  cur = null;
}

export function setFilter(f: Filter): void {
  if (cur) cur.filter = f;
}

export function toggleFolder(path: string): void {
  if (!cur) return;
  if (cur.expanded.has(path)) cur.expanded.delete(path);
  else cur.expanded.add(path);
}

function show(sp: Space, path: string) {
  sp.active = path;
  void loadView(sp, path);
}

export function openPreview(path: string): void {
  const sp = cur;
  if (!sp) return;
  if (!sp.tabs.includes(path) && sp.preview !== path) {
    if (sp.preview !== null && sp.docs.get(sp.preview)?.buffer != null) sp.tabs = [...sp.tabs, sp.preview];
    sp.preview = path;
    prune(sp);
  }
  show(sp, path);
}

export function pin(path: string): void {
  const sp = cur;
  if (!sp) return;
  if (sp.preview === path) sp.preview = null;
  if (!sp.tabs.includes(path)) sp.tabs = [...sp.tabs, path];
  show(sp, path);
}

export function activate(path: string): void {
  if (cur?.visible().includes(path)) show(cur, path);
}

/** Closes without asking (callers prompt first); drops the buffer. Neighbour: right, else left, else none. */
export function closeTab(path: string): void {
  const sp = cur;
  if (!sp) return;
  const before = sp.visible();
  const i = before.indexOf(path);
  if (i < 0) return;
  if (sp.preview === path) sp.preview = null;
  else sp.tabs = sp.tabs.filter((p) => p !== path);
  sp.docs.delete(path);
  if (sp.active === path) {
    const next = before[i + 1] ?? before[i - 1] ?? null;
    if (next === null) sp.active = null;
    else show(sp, next);
  }
}

export function buffer(path: string): string | null {
  return cur?.docs.get(path)?.buffer ?? null;
}

export function edit(path: string, text: string): void {
  const d = cur?.docs.get(path);
  if (!cur || !d || loadedText(d) === null) return;
  put(cur, path, { buffer: text === loadedText(d) ? null : text });
}

function saveIn(sp: Space, path: string): Promise<"saved" | "conflict" | "error"> {
  const prev = sp.saving.get(path);
  // no save pending: start now, so the write takes the buffer as it is at the call
  const run = prev ? prev.then(() => write(sp, path)) : write(sp, path);
  sp.saving.set(path, run);
  void run.finally(() => {
    if (sp.saving.get(path) === run) sp.saving.delete(path);
  });
  return run;
}

async function write(sp: Space, path: string): Promise<"saved" | "conflict" | "error"> {
  const d = sp.docs.get(path);
  if (!d || d.buffer === null) return "saved";
  const text = d.buffer;
  // a refresh in flight was asked with the old stamp: it must not land after this save
  nextSeq(sp, path);
  try {
    // shortcut: a deleted file has no stamp, so "" always conflicts; recreating it is not supported
    const r = await writeFile(sp.source, path, text, d.view.stamp ?? "");
    const now = sp.docs.get(path);
    if (!now) return r.kind;
    nextSeq(sp, path);
    if (r.kind === "conflict") {
      put(sp, path, { conflict: true, disk: r.stamp });
      return "conflict";
    }
    sp.docs.set(path, {
      view: { ...now.view, content: { kind: "text", text }, stamp: r.stamp },
      // text typed while saving stays unsaved
      buffer: now.buffer === text ? null : now.buffer,
      conflict: false,
      disk: null,
    });
    loadCommit(sp, path);
    return "saved";
  } catch (e) {
    if (cur === sp) error = msg(e);
    return "error";
  }
}

export function save(path: string): Promise<"saved" | "conflict" | "error"> {
  return cur ? saveIn(cur, path) : Promise.resolve("error");
}

/** Drop my edits and load the disk. */
export function reload(path: string): void {
  if (!cur?.docs.has(path)) return;
  put(cur, path, { buffer: null, conflict: false, disk: null });
  void loadView(cur, path);
}

/** Hide the banner; the next save overwrites the disk version that caused it. */
export function keepMine(path: string): void {
  const d = cur?.docs.get(path);
  if (!cur || !d?.conflict) return;
  put(cur, path, { view: { ...d.view, stamp: d.disk }, conflict: false, disk: null });
}

export function hasUnsaved(): boolean {
  return [...spaces.values()].some((sp) => [...sp.docs.values()].some((d) => d.buffer !== null));
}

/** Dirty paths of every (repo, source), not only the open one. */
export function dirtyAll(): { source: RepoId; path: string }[] {
  return [...spaces.values()].flatMap((sp) => [...dirtyOf(sp)].map((path) => ({ source: sp.source, path })));
}

/** Saves every dirty buffer of every (repo, source); true when all of them were written. */
export async function saveAll(): Promise<boolean> {
  const jobs = [...spaces.values()].flatMap((sp) => [...dirtyOf(sp)].map((p) => saveIn(sp, p)));
  return (await Promise.all(jobs)).every((r) => r === "saved");
}

/**
 * After a failed `saveAll`: shows the first conflicted (else unsaved) path of the open
 * (repo, source), so its banner or error is in view; names the unsaved paths of the others.
 */
export function revealUnsaved(label: (d: { source: RepoId; path: string }) => string): void {
  const sp = cur;
  if (!sp) return;
  const here = [...dirtyOf(sp)];
  const p = here.find((q) => sp.docs.get(q)?.conflict) ?? here[0];
  if (p !== undefined) show(sp, p);
  const elsewhere = [...spaces.values()]
    .filter((o) => o !== sp)
    .flatMap((o) => [...dirtyOf(o)].map((path) => label({ source: o.source, path })));
  if (elsewhere.length > 0) error = `Not saved: ${[...new Set(elsewhere)].join(", ")}`;
}

export function discardAll(): void {
  for (const sp of spaces.values())
    for (const p of dirtyOf(sp)) put(sp, p, { buffer: null, conflict: false, disk: null });
}
