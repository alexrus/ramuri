import type { CommitGenerator } from "../generated/CommitGenerator";
import type { GenFailKind } from "../generated/GenFailKind";
import type { Operation } from "../generated/Operation";
import type { RepoData } from "../generated/RepoData";
import type { Settings } from "../generated/Settings";
import type { StagedPosition } from "../generated/StagedPosition";
import type { WorktreeFile } from "../generated/WorktreeFile";

export type Side = "changes" | "staged";

export interface Selected {
  path: string;
  side: Side;
}

export interface FileGroupView<F = WorktreeFile> {
  name: string;
  key: string;
  files: F[];
  collapsed: boolean;
}

export const AMEND_PUSHED_TIP = "Last commit is pushed";
export const MERGE_GUARD = "Merge in progress: finish or abort it in a terminal";
const CATCH_ALL = "Source";

export const isUntracked = (f: WorktreeFile) => f.worktreeStatus === "?" || f.indexStatus === "?";
const untracked = isUntracked;

export interface ViewSettings {
  stagedPosition: StagedPosition;
  groupNames: string[];
  threshold: number;
  generator: CommitGenerator;
}

/** Settings the Changes tab reads, with defaults while settings are not loaded. */
export function viewSettings(s: Settings | null): ViewSettings {
  return {
    stagedPosition: s?.stagedPosition ?? "below",
    groupNames: s?.fileGroups?.map((g) => g.name) ?? [],
    threshold: s?.fileGroupsCollapseThreshold ?? 10,
    generator: s?.generator ?? "none",
  };
}

/** A partially staged file is in both lists; conflicted paths go in Changes only. */
export function splitLists(files: WorktreeFile[]): { changes: WorktreeFile[]; staged: WorktreeFile[] } {
  const changes = files.filter((f) => f.worktreeStatus !== "." || untracked(f) || f.conflicted);
  const staged = files.filter((f) => f.indexStatus !== "." && f.indexStatus !== "?" && !f.conflicted);
  return { changes, staged };
}

export function rowLetter(f: WorktreeFile, side: Side): string {
  if (f.conflicted) return "C";
  const c = side === "changes" ? f.worktreeStatus : f.indexStatus;
  return c === "?" ? "A" : c;
}

/**
 * Paths a stage / unstage of this row acts on. Unstaging a rename also needs
 * its old path; staging must not send it (after `git mv` + edit the old path
 * is in neither the index nor the work tree, and `git add` fails on it).
 */
export function stagePaths(f: WorktreeFile, side: Side): string[] {
  return side === "staged" && f.origPath ? [f.path, f.origPath] : [f.path];
}

/** Paths a group stage / unstage acts on; conflicted files are skipped (`git add` would mark them resolved). */
export function groupStagePaths(files: WorktreeFile[], side: Side): string[] {
  return files.filter((f) => !f.conflicted).flatMap((f) => stagePaths(f, side));
}

/** Files by settings group, in settings order; keys are `${prefix}:${name}`. */
export function groupFiles<F extends { path: string; group: number }>(
  files: F[],
  groupNames: string[],
  threshold: number,
  toggled: Map<string, boolean>,
  prefix: string,
): FileGroupView<F>[] {
  const byName = new Map<string, { order: number; files: F[] }>();
  for (const f of files) {
    const name = groupNames[f.group] ?? CATCH_ALL;
    const order = groupNames[f.group] !== undefined ? f.group : Number.MAX_SAFE_INTEGER;
    const g = byName.get(name) ?? { order, files: [] };
    g.order = Math.min(g.order, order);
    g.files.push(f);
    byName.set(name, g);
  }
  return [...byName.entries()]
    .sort((a, b) => a[1].order - b[1].order)
    .map(([name, g]) => {
      const key = `${prefix}:${name}`;
      return { name, key, files: g.files, collapsed: toggled.get(key) ?? g.files.length > threshold };
    });
}

/** Keeps the selection on its side, else follows the file to the other side, else the first file shown. */
export function nextSelected(
  prev: Selected | null,
  lists: { side: Side; files: WorktreeFile[]; visible?: WorktreeFile[] }[],
): Selected | null {
  if (prev) {
    const same = lists.find((l) => l.side === prev.side);
    if (same?.files.some((f) => f.path === prev.path)) return prev;
    for (const l of lists) {
      if (l.side !== prev.side && l.files.some((f) => f.path === prev.path)) {
        return { path: prev.path, side: l.side };
      }
    }
  }
  // Prefer a file in an expanded group; only if every group is collapsed take the first file.
  const shown = lists.find((l) => (l.visible ?? l.files).length > 0);
  if (shown) return { path: (shown.visible ?? shown.files)[0].path, side: shown.side };
  const first = lists.find((l) => l.files.length > 0);
  return first ? { path: first.files[0].path, side: first.side } : null;
}

/** Both lists in display order, each flattened in group order (drives the default selection). */
export function displayLists(
  files: WorktreeFile[],
  stagedPosition: StagedPosition,
  groupNames: string[],
  threshold = Infinity,
  toggled: Map<string, boolean> = new Map(),
): { side: Side; files: WorktreeFile[]; visible: WorktreeFile[] }[] {
  const { changes, staged } = splitLists(files);
  const flat = (side: Side, fs: WorktreeFile[]) => {
    const groups = groupFiles(fs, groupNames, threshold, toggled, side);
    return {
      side,
      files: groups.flatMap((g) => g.files),
      visible: groups.filter((g) => !g.collapsed).flatMap((g) => g.files),
    };
  };
  const lists = [flat("changes", changes), flat("staged", staged)];
  return stagedPosition === "above" ? lists.reverse() : lists;
}

/** HEAD's branch has an upstream that already contains HEAD (plan's call: `ahead === 0`). */
export function amendPushed(data: RepoData): boolean {
  if (data.head.kind !== "branch") return false;
  const name = data.head.name;
  const up = data.localBranches.find((b) => b.name === name)?.upstream;
  return !!up && up.ahead === 0;
}

/** HEAD's commit id: the detached sha, else the tip of the checked-out branch; `null` when unborn. */
export function headSha(data: RepoData): string | null {
  const h = data.head;
  if (h.kind === "detached") return h.sha;
  if (h.kind === "unborn") return null;
  const tip = data.localBranches.find((b) => b.isHead) ?? data.localBranches.find((b) => b.name === h.name);
  return tip?.tipSha ?? null;
}

/** Amend can run: a born HEAD that is not yet in its upstream. */
export function amendAllowed(data: RepoData): boolean {
  return data.head.kind !== "unborn" && !amendPushed(data);
}

export interface CommitInputs {
  stagedCount: number;
  message: string;
  amend: boolean;
  unborn: boolean;
  pushed: boolean;
  operation: Operation;
  generator: CommitGenerator;
  generatorFound: boolean;
  generating: boolean;
}

export interface CommitView {
  commitDisabled: boolean;
  commitLabel: string;
  amendDisabled: boolean;
  amendTooltip: string | null;
  generateVisible: boolean;
  generateDisabled: boolean;
  guard: string | null;
}

export function commitState(i: CommitInputs): CommitView {
  const guard = i.operation.kind !== "none" ? MERGE_GUARD : null;
  const nothing = i.stagedCount === 0 && !i.amend;
  const n = i.stagedCount;
  return {
    commitDisabled: !!guard || nothing || i.generating || i.message.trim() === "",
    commitLabel: nothing
      ? "Nothing staged"
      : n === 0
        ? "Amend last commit"
        : `Commit ${n} ${n === 1 ? "file" : "files"}`,
    amendDisabled: !!guard || i.unborn || i.pushed || i.generating,
    amendTooltip: i.pushed ? AMEND_PUSHED_TIP : null,
    generateVisible: i.generator !== "none" && i.generatorFound,
    generateDisabled: !!guard || nothing || i.generating,
    guard,
  };
}

export function genErrorText(kind: GenFailKind, cli: "claude" | "codex"): string | null {
  switch (kind) {
    case "exit":
      return `Run \`${cli}\` once in a terminal to log in`;
    case "notFound":
      return `\`${cli}\` was not found on your PATH`;
    case "timeout":
      return "The generator took longer than 60 s";
    case "empty":
      return "The generator returned an empty message";
    case "alreadyRunning":
      return "A message is already being generated for this repo";
    case "cancelled":
      return null;
  }
}

export const cliLabel = (cli: "claude" | "codex") => (cli === "claude" ? "Claude CLI" : "Codex CLI");

/** Top-left corner for a fixed-position menu of `w` x `h` so it stays inside the viewport. */
export function clampMenu(
  x: number,
  y: number,
  w: number,
  h: number,
  vw: number,
  vh: number,
  margin = 8,
): { x: number; y: number } {
  return {
    x: Math.max(margin, Math.min(x, vw - w - margin)),
    y: Math.max(margin, Math.min(y, vh - h - margin)),
  };
}
