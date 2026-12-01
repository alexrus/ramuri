import { SvelteMap } from "svelte/reactivity";
import { fetchRepo, getWorktreeFiles, mergeIntoActive, pullBranch, pushBranch } from "../ipc";
import type { OpError } from "../generated/OpError";
import type { RepoId } from "../generated/RepoId";
import type { WorktreeFile } from "../generated/WorktreeFile";
import { selection } from "../stores/selection.svelte";
import { errorAction } from "./errorText";

/** Where an error shows: the branch panel, a sidebar card, or the All branches modal. */
export type Scope = "panel" | `card:${RepoId}` | `allBranches:${RepoId}`;
export type OpKind = "fetch" | "pull" | "push" | "merge" | "worktree";
export type OpEntry = { error: OpError; op: OpKind; branch: string };
export type StashDialogState = {
  repoId: RepoId;
  branch: string;
  op: "pull" | "merge";
  scope: Scope;
  files: WorktreeFile[];
};

const errors = new SvelteMap<string, OpEntry>();
const dismissedAt = new SvelteMap<RepoId, string>();
let stashDialog = $state<StashDialogState | null>(null);

const key = (scope: Scope, repoId: RepoId) => `${scope}|${repoId}`;

function asOpError(e: unknown): OpError {
  if (e && typeof e === "object" && "kind" in e) return e as OpError;
  const text = String(e);
  return { kind: "other", message: text, stderr: text, remote: null };
}

async function run(op: Exclude<OpKind, "worktree">, repoId: RepoId, branch: string, scope: Scope, stashFirst = false) {
  errors.delete(key(scope, repoId));
  try {
    if (op === "fetch") await fetchRepo(repoId);
    else if (op === "pull") await pullBranch(repoId, branch, stashFirst);
    else if (op === "push") await pushBranch(repoId, branch);
    else await mergeIntoActive(repoId, branch, stashFirst);
  } catch (raw) {
    const error = asOpError(raw);
    if (error.kind === "conflicts") return; // the conflict state shows instead
    if (error.kind === "localChanges" && !stashFirst && (op === "pull" || op === "merge")) {
      let files: WorktreeFile[] = [];
      try {
        files = (await getWorktreeFiles(repoId)).files;
      } catch {
        // dialog still works without the list
      }
      stashDialog = { repoId, branch, op, scope, files };
      return;
    }
    errors.set(key(settledScope(scope, repoId), repoId), { error, op, branch });
  }
}

/** An All branches op that settles after the modal closed shows its error on the repo's card. */
function settledScope(scope: Scope, repoId: RepoId): Scope {
  if (scope !== `allBranches:${repoId}`) return scope;
  const sel = selection.value;
  return sel.kind === "allBranches" && sel.repoId === repoId ? scope : `card:${repoId}`;
}

export const remoteOps = {
  get stashDialog(): StashDialogState | null {
    return stashDialog;
  },
  error(scope: Scope, repoId: RepoId): OpEntry | null {
    return errors.get(key(scope, repoId)) ?? null;
  },
  fetch: (repoId: RepoId, scope: Scope) => run("fetch", repoId, "", scope),
  pull: (repoId: RepoId, branch: string, scope: Scope) => run("pull", repoId, branch, scope),
  push: (repoId: RepoId, branch: string, scope: Scope) => run("push", repoId, branch, scope),
  merge: (repoId: RepoId, branch: string, scope: Scope) => run("merge", repoId, branch, scope),
  /** The single action of the current error: Retry repeats the op, Pull pulls the branch. */
  async runAction(scope: Scope, repoId: RepoId): Promise<void> {
    const e = errors.get(key(scope, repoId));
    if (!e || e.op === "worktree") return;
    const action = errorAction(e.error);
    if (action === "retry") await run(e.op, repoId, e.branch, scope);
    else if (action === "pull") await run("pull", repoId, e.branch, scope);
  },
  /** Confirm of the stash dialog: same op again, stashing first. */
  async retryWithStash(): Promise<void> {
    const d = stashDialog;
    if (!d) return;
    stashDialog = null;
    await run(d.op, d.repoId, d.branch, d.scope, true);
  },
  cancelStash(): void {
    stashDialog = null;
  },
  /** Shows a failed worktree create (git's text) in the toast of `scope`; its action is Details. */
  reportWorktree(scope: Scope, repoId: RepoId, branch: string, text: string): void {
    const message = text.split("\n").find((l) => l.trim() !== "")?.trim() ?? text;
    errors.set(key(scope, repoId), { error: { kind: "other", message, stderr: text, remote: null }, op: "worktree", branch });
  },
  dismiss(scope: Scope, repoId: RepoId): void {
    errors.delete(key(scope, repoId));
  },
  /** Hides the banner for this failure only; a later failure has a new `at`. */
  dismissBanner(repoId: RepoId, at: string): void {
    dismissedAt.set(repoId, at);
  },
  bannerDismissed(repoId: RepoId, at: string): boolean {
    return dismissedAt.get(repoId) === at;
  },
};
