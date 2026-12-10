import { checkoutRemoteBranch, createBranch, getWorktreeFiles, switchBranch } from "../ipc";
import type { RepoData } from "../generated/RepoData";
import type { RepoActivity } from "../generated/RepoActivity";
import type { RepoId } from "../generated/RepoId";
import type { SwitchError } from "../generated/SwitchError";
import type { SwitchMode } from "../generated/SwitchMode";
import type { WorktreeFile } from "../generated/WorktreeFile";
import type { Selection } from "../stores/selection-logic";

export interface SwitchRequest {
  repoId: RepoId;
  /**
   * Switch to `target`, create `target` (from `from`, `null` = the active branch), or check out
   * the remote branch `remote` as the new local branch `target`.
   */
  kind: "switch" | "create" | "checkout";
  target: string;
  from: string | null;
  /** The remote branch of a `checkout`; `null` for the other kinds. */
  remote: { remote: string; name: string } | null;
  /** Name shown as the current branch (stash message, dialog text). */
  current: string;
  files: WorktreeFile[];
  error: { text: string; stashed: string | null } | null;
}

type SwitchBase = Omit<SwitchRequest, "files" | "error">;

/** The component side of the flow: where the dialog state lives. */
export interface SwitchUi {
  open(req: SwitchRequest): void;
  close(): void;
}

export const OPERATION_TIP = "A merge or rebase is in progress";

export const isClean = (data: RepoData | null | undefined): boolean => !!data && data.worktree.changedPaths === 0;

const currentName = (data: RepoData | null | undefined): string =>
  data?.head.kind === "branch" || data?.head.kind === "unborn" ? data.head.name : "HEAD";

async function openDialog(req: SwitchBase, ui: SwitchUi, error: SwitchRequest["error"] = null) {
  let files: WorktreeFile[] = [];
  try {
    files = (await getWorktreeFiles(req.repoId)).files;
  } catch {
    // the dialog still works without the list
  }
  ui.open({ ...req, files, error });
}

function errorText(e: SwitchError): { text: string; stashed: string | null } {
  if (e.kind === "git") return { text: e.stderr, stashed: e.stashed };
  if (e.kind === "operationInProgress") return { text: OPERATION_TIP, stashed: null };
  return { text: "", stashed: null };
}

const asSwitchError = (e: unknown): SwitchError =>
  typeof e === "object" && e !== null && "kind" in e
    ? (e as SwitchError)
    : { kind: "git", stderr: String(e), stashed: null };

function run(req: SwitchBase, mode: SwitchMode): Promise<void> {
  if (req.kind === "checkout" && req.remote)
    return checkoutRemoteBranch(req.repoId, req.remote.remote, req.remote.name, req.target, mode);
  return req.kind === "switch"
    ? switchBranch(req.repoId, req.target, mode)
    : createBranch(req.repoId, req.target, req.from, mode);
}

const inFlight = new Set<RepoId>();

async function attempt(req: SwitchBase, mode: SwitchMode, ui: SwitchUi): Promise<boolean> {
  if (inFlight.has(req.repoId)) return false;
  inFlight.add(req.repoId);
  try {
    await run(req, mode);
    ui.close();
    return true;
  } catch (raw) {
    const e = asSwitchError(raw);
    const base: SwitchBase = {
      repoId: req.repoId,
      kind: req.kind,
      target: req.target,
      from: req.from,
      remote: req.remote,
      current: req.current,
    };
    // `dirty` (tree changed after the UI judged it clean): ask the user. Other errors: show them.
    await openDialog(base, ui, e.kind === "dirty" ? null : errorText(e));
    return false;
  } finally {
    inFlight.delete(req.repoId);
  }
}

/** Double click on a non-active branch. Resolves true when the switch ran. */
export function startSwitch(repoId: RepoId, name: string, snapshot: RepoData | null, ui: SwitchUi): Promise<boolean> {
  const base = { repoId, kind: "switch" as const, target: name, from: null, remote: null, current: currentName(snapshot) };
  if (isClean(snapshot)) return attempt(base, "plain", ui);
  return openDialog(base, ui).then(() => false);
}

/**
 * Check out the remote branch `<remote>/<name>` as the local branch `localName`. Clean tree: runs
 * plain; dirty: the switch dialog. Resolves true when the checkout ran.
 */
export function startCheckout(
  repoId: RepoId,
  remote: string,
  name: string,
  localName: string,
  snapshot: RepoData | null,
  ui: SwitchUi,
): Promise<boolean> {
  const base = {
    repoId,
    kind: "checkout" as const,
    target: localName,
    from: null,
    remote: { remote, name },
    current: currentName(snapshot),
  };
  if (isClean(snapshot)) return attempt(base, "plain", ui);
  return openDialog(base, ui).then(() => false);
}

/**
 * New branch `name`. `from === null` is the active branch: `git switch -c` carries the changes
 * along, so there is no dialog unless core answers `dirty`.
 */
export function startCreate(
  repoId: RepoId,
  name: string,
  from: string | null,
  snapshot: RepoData | null,
  ui: SwitchUi,
): Promise<boolean> {
  const base = { repoId, kind: "create" as const, target: name, from, remote: null, current: currentName(snapshot) };
  if (from === null || isClean(snapshot)) return attempt(base, "plain", ui);
  return openDialog(base, ui).then(() => false);
}

/** Dialog confirm: Stash (default) or Bring changes along. */
export function confirmSwitch(req: SwitchRequest, mode: "stash" | "bringAlong", ui: SwitchUi): Promise<boolean> {
  return attempt(req, mode, ui);
}

/** ⌘⇧N: the selected repo's active branch; null when nothing is selected. */
export function newBranchShortcutTarget(
  sel: Selection,
  data?: RepoData | null,
  repoActivity?: RepoActivity,
): { repoId: RepoId; from: null } | null {
  // An inactive repo has no card to open the field in.
  if (sel.kind === "none" || sel.kind === "settings" || data?.head.kind === "detached" || repoActivity?.kind === "inactive") return null;
  return { repoId: sel.repoId, from: null };
}

/** True when typing in an input/textarea/contenteditable, anywhere. */
export function isTyping(el: Element | null): boolean {
  if (!el) return false;
  return (
    el.tagName === "INPUT" ||
    el.tagName === "TEXTAREA" ||
    (el as HTMLElement).isContentEditable === true ||
    el.getAttribute("contenteditable") === "true"
  );
}

/** True when typing in an input/textarea/contenteditable outside the new-branch field. */
export function isTypingElsewhere(el: Element | null): boolean {
  return isTyping(el) && !el!.closest(".newb");
}

export function isNewBranchShortcut(e: Pick<KeyboardEvent, "key" | "metaKey" | "shiftKey" | "ctrlKey" | "altKey">): boolean {
  return e.metaKey && e.shiftKey && !e.ctrlKey && !e.altKey && e.key.toLowerCase() === "n";
}

/** Option+Z; matched by `code` because macOS turns Option+Z into `Ω` in `key`. */
export function isWrapShortcut(e: Pick<KeyboardEvent, "code" | "metaKey" | "shiftKey" | "ctrlKey" | "altKey">): boolean {
  return e.altKey && !e.metaKey && !e.shiftKey && !e.ctrlKey && e.code === "KeyZ";
}
