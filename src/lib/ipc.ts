import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { AddResult } from "./generated/AddResult";
import type { BranchHistory } from "./generated/BranchHistory";
import type { CommitInfo } from "./generated/CommitInfo";
import type { ConflictFile } from "./generated/ConflictFile";
import type { DeleteImpact } from "./generated/DeleteImpact";
import type { DeleteResult } from "./generated/DeleteResult";
import type { DiffSide } from "./generated/DiffSide";
import type { DiscardSide } from "./generated/DiscardSide";
import type { FileDiff } from "./generated/FileDiff";
import type { FileDiffResult } from "./generated/FileDiffResult";
import type { GeneratorAvailability } from "./generated/GeneratorAvailability";
import type { GeneratorJobEvent } from "./generated/GeneratorJobEvent";
import type { GitOutput } from "./generated/GitOutput";
import type { GitJobEvent } from "./generated/GitJobEvent";
import type { JobId } from "./generated/JobId";
import type { KnownEditor } from "./generated/KnownEditor";
import type { NameCheck } from "./generated/NameCheck";
import type { OpError } from "./generated/OpError";
import type { OperationInfo } from "./generated/OperationInfo";
import type { StashList } from "./generated/StashList";
import type { RepoActivityEntry } from "./generated/RepoActivityEntry";
import type { RepoPrState } from "./generated/RepoPrState";
import type { SwitchMode } from "./generated/SwitchMode";
import type { TerminalList } from "./generated/TerminalList";
import type { WorktreeFiles } from "./generated/WorktreeFiles";
import type { GitHubRepoStatus } from "./stores/github.svelte";
import type { RepoId } from "./generated/RepoId";
import type { RepoInfo } from "./generated/RepoInfo";
import type { RepoSnapshot } from "./generated/RepoSnapshot";
import type { RepoState } from "./generated/RepoState";
import type { Settings } from "./generated/Settings";
import type { Selection } from "./stores/selection-logic";
import { selectionRepoId } from "./stores/selection-logic";

export interface EventMap {
  "repo-snapshot": RepoSnapshot;
  "git-job": GitJobEvent;
  "generator-job": GeneratorJobEvent;
  "settings-changed": Settings;
  "repo-state-changed": { repoId: RepoId; state: RepoState };
  "repos-added": AddResult;
  "repos-changed": RepoInfo[];
  "repo-activity": RepoActivityEntry;
  "terminals-changed": TerminalList;
  "github-status": GitHubRepoStatus;
  "fatal-error": { message: string };
  "settings-focus-section": { section: string };
}

export function on<E extends keyof EventMap>(
  event: E,
  handler: (payload: EventMap[E]) => void,
): Promise<UnlistenFn> {
  return listen<EventMap[E]>(event, (e) => handler(e.payload));
}

export const listRepos = () => invoke<RepoInfo[]>("list_repos");
export const addRepos = (paths: string[]) => invoke<AddResult>("add_repos", { paths });
export const removeRepo = (repoId: RepoId) => invoke<void>("remove_repo", { repoId });
export const locateRepo = (repoId: RepoId, path: string) =>
  invoke<RepoInfo>("locate_repo", { repoId, path });
export const getSnapshots = () => invoke<RepoSnapshot[]>("get_snapshots");
export const getSettings = () => invoke<Settings>("get_settings");
export const updateSettings = (patch: unknown) => invoke<Settings>("update_settings", { patch });
export const getRepoState = (repoId: RepoId) =>
  invoke<RepoState | null>("get_repo_state", { repoId });
export const updateRepoState = (repoId: RepoId, patch: unknown) =>
  invoke<RepoState>("update_repo_state", { repoId, patch });
export const setSelection = (selection: Selection) =>
  invoke<void>("set_selection", { selection, repoId: selectionRepoId(selection) });
export const cancelGitJob = (repoId: RepoId, jobId: JobId) =>
  invoke<void>("cancel_git_job", { repoId, jobId });
export const getActivity = () => invoke<RepoActivityEntry[]>("get_activity");
export const activateRepo = (repoId: RepoId) => invoke<RepoState>("activate_repo", { repoId });
export const deactivateRepo = (repoId: RepoId) => invoke<RepoState>("deactivate_repo", { repoId });
export const rescanRepo = (repoId: RepoId) => invoke<void>("rescan_repo", { repoId });
export const getWorktreeFiles = (repoId: RepoId) =>
  invoke<{ version: number } & WorktreeFiles>("get_worktree_files", { repoId });
export const checkBranchName = (repoId: RepoId, name: string) =>
  invoke<NameCheck>("check_branch_name", { repoId, name });
/** Rejects with a `SwitchError` object (tagged by `kind`). */
export const switchBranch = (repoId: RepoId, name: string, mode: SwitchMode) =>
  invoke<void>("switch_branch", { repoId, name, mode });
/** Rejects with a `SwitchError` object (tagged by `kind`). */
export const createBranch = (
  repoId: RepoId,
  name: string,
  from: string | null,
  mode: SwitchMode,
) => invoke<void>("create_branch", { repoId, name, from, mode });
export const listTerminals = () => invoke<TerminalList>("list_terminals");
export const closeTerminals = (repoId: RepoId) => invoke<void>("close_terminals", { repoId });
export const getGithubStatuses = () => invoke<RepoPrState[]>("get_github_statuses");
export const getFatal = () => invoke<string | null>("get_fatal");
export const openSettings = (section?: string) =>
  invoke<void>("open_settings", { section: section ?? null });

/** Folder picker, then `add_repos`. Null when the dialog was cancelled. */
export async function pickAndAddRepos(): Promise<AddResult | null> {
  const picked = await open({ directory: true, multiple: true });
  if (!picked) return null;
  return addRepos(Array.isArray(picked) ? picked : [picked]);
}

export const getFileDiff = (
  repoId: RepoId,
  path: string,
  origPath: string | null,
  side: DiffSide,
  full: boolean,
) =>
  invoke<{ version: number } & FileDiffResult>("get_file_diff", {
    repoId,
    path,
    origPath,
    side,
    full,
  });
export const getBranchHistory = (repoId: RepoId, branch: string, cursor: string | null) =>
  invoke<{ version: number } & BranchHistory>("get_branch_history", { repoId, branch, cursor });
export const getCommit = (repoId: RepoId, sha: string) =>
  invoke<CommitInfo>("get_commit", { repoId, sha });
export const getCommitFileDiff = (
  repoId: RepoId,
  sha: string,
  path: string,
  origPath: string | null,
  full: boolean,
) => invoke<FileDiff>("get_commit_file_diff", { repoId, sha, path, origPath, full });
export const stage = (repoId: RepoId, paths: string[]) =>
  invoke<GitOutput>("stage", { repoId, paths });
export const unstage = (repoId: RepoId, paths: string[]) =>
  invoke<GitOutput>("unstage", { repoId, paths });
export const discard = (
  repoId: RepoId,
  path: string,
  origPath: string | null,
  side: DiscardSide,
) => invoke<GitOutput>("discard", { repoId, path, origPath, side });
export const commit = (repoId: RepoId, message: string, amend: boolean) =>
  invoke<GitOutput>("commit", { repoId, message, amend });
export const detectGenerators = () => invoke<GeneratorAvailability>("detect_generators");
export const generateCommitMessage = (repoId: RepoId, amend: boolean) =>
  invoke<JobId>("generate_commit_message", { repoId, amend });
export const cancelGeneration = (jobId: JobId) => invoke<void>("cancel_generation", { jobId });

/** Rejects with an `OpError` object (tagged by `kind`). */
export const fetchRepo = (repoId: RepoId) => invoke<void>("fetch_repo", { repoId });
/** Rejects with an `OpError` object. */
export const pullBranch = (repoId: RepoId, branch: string, stashFirst: boolean) =>
  invoke<void>("pull_branch", { repoId, branch, stashFirst });
/** Rejects with an `OpError` object. */
export const pushBranch = (repoId: RepoId, branch: string) =>
  invoke<void>("push_branch", { repoId, branch });
/** Rejects with an `OpError` object. */
export const mergeIntoActive = (repoId: RepoId, branch: string, stashFirst: boolean) =>
  invoke<void>("merge_into_active", { repoId, branch, stashFirst });
/** Rejects with an `OpError` object. */
export const continueRebase = (repoId: RepoId) => invoke<void>("continue_rebase", { repoId });
/** Rejects with an `OpError` object. */
export const abortOperation = (repoId: RepoId) => invoke<void>("abort_operation", { repoId });
/** Rejects with an `OpError` object. */
export const deleteBranch = (repoId: RepoId, branch: string, alsoRemote: boolean) =>
  invoke<DeleteResult>("delete_branch", { repoId, branch, alsoRemote });
/** Rejects with an `OpError` object. */
export const applyStash = (repoId: RepoId, index: number, sha: string) =>
  invoke<void>("apply_stash", { repoId, index, sha });
/** Rejects with an `OpError` object. */
export const dropStash = (repoId: RepoId, index: number, sha: string) =>
  invoke<void>("drop_stash", { repoId, index, sha });
export const getRemoteNames = (repoId: RepoId) => invoke<string[]>("get_remote_names", { repoId });
export const getOperationInfo = (repoId: RepoId) =>
  invoke<{ version: number } & OperationInfo>("get_operation_info", { repoId });
export const getConflictFile = (repoId: RepoId, path: string) =>
  invoke<{ version: number } & ConflictFile>("get_conflict_file", { repoId, path });
export const getDeleteImpact = (repoId: RepoId, branch: string, alsoRemote: boolean) =>
  invoke<{ version: number } & DeleteImpact>("get_delete_impact", { repoId, branch, alsoRemote });
export const listStashes = (repoId: RepoId) =>
  invoke<{ version: number } & StashList>("list_stashes", { repoId });
export const detectEditors = () => invoke<KnownEditor[]>("detect_editors");
export const openInEditor = (repoId: RepoId, path: string) =>
  invoke<void>("open_in_editor", { repoId, path });

export type { OpError };
