import { invoke, type Channel } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { AgentDetail } from "./generated/AgentDetail";
import type { AgentList } from "./generated/AgentList";
import type { HooksDirStatus } from "./generated/HooksDirStatus";
import type { HooksPreview } from "./generated/HooksPreview";
import type { AddResult } from "./generated/AddResult";
import type { BranchDetails } from "./generated/BranchDetails";
import type { BranchHistory } from "./generated/BranchHistory";
import type { ContainerAction } from "./generated/ContainerAction";
import type { ContainerDetails } from "./generated/ContainerDetails";
import type { ContainerKey } from "./generated/ContainerKey";
import type { ContainerList } from "./generated/ContainerList";
import type { ContainerStats } from "./generated/ContainerStats";
import type { GraphScope } from "./generated/GraphScope";
import type { RepoGraphPage } from "./generated/RepoGraphPage";
import type { GroupAction } from "./generated/GroupAction";
import type { LogRange } from "./generated/LogRange";
import type { LogStreamId } from "./generated/LogStreamId";
import type { LogTarget } from "./generated/LogTarget";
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
import type { CommandEvent } from "./generated/CommandEvent";
import type { GitJobEvent } from "./generated/GitJobEvent";
import type { JobId } from "./generated/JobId";
import type { KnownEditor } from "./generated/KnownEditor";
import type { NameCheck } from "./generated/NameCheck";
import type { NewWorktree } from "./generated/NewWorktree";
import type { OpError } from "./generated/OpError";
import type { OperationInfo } from "./generated/OperationInfo";
import type { RepoStats } from "./generated/RepoStats";
import type { StashList } from "./generated/StashList";
import type { RepoActivityEntry } from "./generated/RepoActivityEntry";
import type { SwitchMode } from "./generated/SwitchMode";
import type { RunningProcess } from "./generated/RunningProcess";
import type { TerminalId } from "./generated/TerminalId";
import type { TerminalList } from "./generated/TerminalList";
import type { WorktreeFiles } from "./generated/WorktreeFiles";
import type { FileListing } from "./generated/FileListing";
import type { FileView } from "./generated/FileView";
import type { LastCommit } from "./generated/LastCommit";
import type { WriteOutcome } from "./generated/WriteOutcome";
import type { CreatePrBlocked } from "./generated/CreatePrBlocked";
import type { ChecksState } from "./generated/ChecksState";
import type { GitHubAuth } from "./generated/GitHubAuth";
import type { GitHubError } from "./generated/GitHubError";
import type { GitHubHealth } from "./generated/GitHubHealth";
import type { GitHubInterest } from "./generated/GitHubInterest";
import type { GitHubRepoStatus } from "./generated/GitHubRepoStatus";
import type { OpenPrList } from "./generated/OpenPrList";
import type { RemotePr } from "./generated/RemotePr";
import type { RemoteRef } from "./generated/RemoteRef";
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
  command: CommandEvent;
  "generator-job": GeneratorJobEvent;
  "settings-changed": Settings;
  "repo-state-changed": { repoId: RepoId; state: RepoState };
  "repos-added": AddResult;
  "repos-changed": RepoInfo[];
  "repo-activity": RepoActivityEntry;
  "terminals-changed": TerminalList;
  "containers-changed": ContainerList;
  "agents-changed": AgentList;
  "quit-requested": { processes: RunningProcess[]; unsaved: boolean };
  "menu-new-terminal": null;
  "menu-open-settings": null;
  "menu-close": null;
  "github-auth": GitHubAuth;
  "github-status": GitHubRepoStatus;
  "commit-checks": { repoId: RepoId; changes: Record<string, ChecksState> };
  "open-prs": { repoId: RepoId; list: OpenPrList };
  "github-health": GitHubHealth;
  "fatal-error": { message: string };
}

export function on<E extends keyof EventMap>(
  event: E,
  handler: (payload: EventMap[E]) => void,
): Promise<UnlistenFn> {
  return listen<EventMap[E]>(event, (e) => handler(e.payload));
}

export const listRepos = () => invoke<RepoInfo[]>("list_repos");
export const addRepos = (paths: string[]) =>
  invoke<AddResult>("add_repos", { paths });
export const removeRepo = (repoId: RepoId) =>
  invoke<void>("remove_repo", { repoId });
export const addWorktree = (repoId: RepoId, spec: NewWorktree) =>
  invoke<string>("add_worktree", { repoId, spec });
export const removeWorktree = (repoId: RepoId) =>
  invoke<void>("remove_worktree", { repoId });
export const pruneWorktrees = (repoId: RepoId) =>
  invoke<void>("prune_worktrees", { repoId });
export const locateRepo = (repoId: RepoId, path: string) =>
  invoke<RepoInfo>("locate_repo", { repoId, path });
export const getSnapshots = () => invoke<RepoSnapshot[]>("get_snapshots");
export const getSettings = () => invoke<Settings>("get_settings");
export const updateSettings = (patch: unknown) =>
  invoke<Settings>("update_settings", { patch });
export const getRepoState = (repoId: RepoId) =>
  invoke<RepoState | null>("get_repo_state", { repoId });
export const updateRepoState = (repoId: RepoId, patch: unknown) =>
  invoke<RepoState>("update_repo_state", { repoId, patch });
export const setSelection = (selection: Selection) =>
  invoke<void>("set_selection", {
    selection,
    repoId: selectionRepoId(selection),
  });
export const cancelGitJob = (repoId: RepoId, jobId: JobId) =>
  invoke<void>("cancel_git_job", { repoId, jobId });
export const getActivity = () => invoke<RepoActivityEntry[]>("get_activity");
export const activateRepo = (repoId: RepoId) =>
  invoke<RepoState>("activate_repo", { repoId });
export const deactivateRepo = (repoId: RepoId) =>
  invoke<RepoState>("deactivate_repo", { repoId });
export const rescanRepo = (repoId: RepoId) =>
  invoke<void>("rescan_repo", { repoId });
export const getWorktreeFiles = (repoId: RepoId) =>
  invoke<{ version: number } & WorktreeFiles>("get_worktree_files", { repoId });
export const getFileListing = (repoId: RepoId) =>
  invoke<{ version: number } & FileListing>("get_file_listing", { repoId });
export const getFileView = (repoId: RepoId, path: string) =>
  invoke<{ version: number } & FileView>("get_file_view", { repoId, path });
export const getLastCommitForPath = (repoId: RepoId, path: string) =>
  invoke<LastCommit | null>("get_last_commit_for_path", { repoId, path });
export const writeFile = (
  repoId: RepoId,
  path: string,
  text: string,
  expectedStamp: string,
) =>
  invoke<WriteOutcome>("write_file", { repoId, path, text, expectedStamp });
export const checkBranchName = (repoId: RepoId, name: string) =>
  invoke<NameCheck>("check_branch_name", { repoId, name });
/** Rejects with a `SwitchError` object (tagged by `kind`). */
export const switchBranch = (repoId: RepoId, name: string, mode: SwitchMode) =>
  invoke<void>("switch_branch", { repoId, name, mode });
/** Rejects with a `SwitchError` object (tagged by `kind`). */
export const checkoutRemoteBranch = (
  repoId: RepoId,
  remote: string,
  name: string,
  localName: string,
  mode: SwitchMode,
) => invoke<void>("checkout_remote_branch", { repoId, remote, name, localName, mode });
/** Rejects with a `SwitchError` object (tagged by `kind`). */
export const createBranch = (
  repoId: RepoId,
  name: string,
  from: string | null,
  mode: SwitchMode,
) => invoke<void>("create_branch", { repoId, name, from, mode });
export const listTerminals = () => invoke<TerminalList>("list_terminals");
export const closeTerminals = (repoId: RepoId) =>
  invoke<void>("close_terminals", { repoId });
export const openTerminal = (repoId: RepoId) =>
  invoke<TerminalId>("open_terminal", { repoId });
export const writeTerminal = (terminalId: TerminalId, data: string) =>
  invoke<void>("write_terminal", { terminalId, data });
export const writeTerminalBinary = (terminalId: TerminalId, data: number[]) =>
  invoke<void>("write_terminal_binary", { terminalId, data });
export const resizeTerminal = (terminalId: TerminalId, cols: number, rows: number) =>
  invoke<void>("resize_terminal", { terminalId, cols, rows });
export const interruptTerminal = (terminalId: TerminalId) =>
  invoke<void>("interrupt_terminal", { terminalId });
export const clearTerminal = (terminalId: TerminalId) =>
  invoke<void>("clear_terminal", { terminalId });
export const closeTerminal = (terminalId: TerminalId) =>
  invoke<void>("close_terminal", { terminalId });
/** Raw bytes: an 8-byte little-endian offset of the first byte, then the buffer. */
export const getTerminalBuffer = (terminalId: TerminalId) =>
  invoke<ArrayBuffer>("get_terminal_buffer", { terminalId });
export const markTerminalSeen = (terminalId: TerminalId) =>
  invoke<void>("mark_terminal_seen", { terminalId });
export const setShownTerminal = (terminalId: TerminalId | null) =>
  invoke<void>("set_shown_terminal", { terminalId });
/** Frames arrive on `channel` from the returned offset on. */
export const attachTerminalOutput = (terminalId: TerminalId, channel: Channel<ArrayBuffer>) =>
  invoke<number>("attach_terminal_output", { terminalId, channel });
export const ackTerminalOutput = (terminalId: TerminalId, offset: number) =>
  invoke<void>("ack_terminal_output", { terminalId, offset });
export const listContainers = () => invoke<ContainerList>("list_containers");
export const listAgents = () => invoke<AgentList>("list_agents");
export const agentDetail = (sessionId: string) =>
  invoke<AgentDetail | null>("agent_detail", { sessionId });
/** Brings the app hosting the running session to the front. */
export const focusAgent = (sessionId: string) => invoke<void>("focus_agent", { sessionId });
export const hideAgent = (sessionId: string) => invoke<void>("hide_agent", { sessionId });
/** Opens a terminal resuming the session; returns its id. */
export const resumeAgent = (sessionId: string) => invoke<string>("resume_agent", { sessionId });
/** One row per watched Claude Code folder, the default one first. */
export const agentHooksStatus = () => invoke<HooksDirStatus[]>("agent_hooks_status");
export const agentHooksPreview = (dir: string) => invoke<HooksPreview>("agent_hooks_preview", { dir });
export const installAgentHooks = (dir: string) => invoke<void>("install_agent_hooks", { dir });
export const removeAgentHooks = (dir: string) => invoke<void>("remove_agent_hooks", { dir });
/** Command output (if any) streams to `channel`; omit it when not shown. */
export const containerAction = (
  repoId: RepoId,
  key: ContainerKey,
  action: ContainerAction,
  channel?: Channel<ArrayBuffer>,
) => invoke<void>("container_action", { repoId, key, action, channel });
export const groupAction = (
  repoId: RepoId,
  project: string,
  action: GroupAction,
  channel?: Channel<ArrayBuffer>,
) => invoke<void>("group_action", { repoId, project, action, channel });
export const attachContainerLogs = (
  target: LogTarget,
  range: LogRange,
  timestamps: boolean,
  channel: Channel<ArrayBuffer>,
) => invoke<LogStreamId>("attach_container_logs", { target, range, timestamps, channel });
export const detachContainerLogs = (id: LogStreamId) =>
  invoke<void>("detach_container_logs", { id });
export const containerDetails = (repoId: RepoId, key: ContainerKey) =>
  invoke<ContainerDetails>("container_details", { repoId, key });
export const containerStats = (repoId: RepoId, key: ContainerKey) =>
  invoke<ContainerStats>("container_stats", { repoId, key });
export const runningContainers = (repoId: RepoId) =>
  invoke<string[]>("running_containers", { repoId });
export const openContainerShell = (repoId: RepoId, key: ContainerKey) =>
  invoke<TerminalId>("open_container_shell", { repoId, key });
export const runningProcesses = () => invoke<RunningProcess[]>("running_processes");
export const confirmQuit = () => invoke<void>("confirm_quit");
export const setUnsavedEdits = (has: boolean) => invoke<void>("set_unsaved_edits", { has });
export const hideMainWindow = () => invoke<void>("hide_main_window");
export const openTerminalLink = (url: string) => invoke<void>("open_terminal_link", { url });
export const getGithubAuth = () => invoke<GitHubAuth>("get_github_auth");
export const getGithubStatuses = () =>
  invoke<GitHubRepoStatus[]>("get_github_statuses");
export const getGithubHealth = () => invoke<GitHubHealth>("get_github_health");
export const githubCheckAgain = () => invoke<void>("github_check_again");
/** Rejects with a `GitHubError` object (tagged by `kind`). */
export const getCommitChecks = (repoId: RepoId, shas: string[]) =>
  invoke<Record<string, ChecksState>>("get_commit_checks", { repoId, shas });
/** Rejects with a `GitHubError` object. */
export const getOpenPrs = (repoId: RepoId) =>
  invoke<OpenPrList | null>("get_open_prs", { repoId });
/** Rejects with a `GitHubError` object; keys are `<remote>/<name>`. */
export const getBranchPrs = (repoId: RepoId, refs: RemoteRef[]) =>
  invoke<Record<string, RemotePr | null>>("get_branch_prs", { repoId, refs });
export const setGithubInterest = (repoId: RepoId, interest: GitHubInterest) =>
  invoke<void>("set_github_interest", { repoId, interest });
export const clearGithubInterest = (repoId: RepoId) =>
  invoke<void>("clear_github_interest", { repoId });
/** Rejects with a `CreatePrBlocked` object (tagged by `kind`). */
export const createPrUrl = (repoId: RepoId, branch: string) =>
  invoke<string>("create_pr_url", { repoId, branch });
/** Rejects with a string unless the URL is an openable `https://github.com/` one. */
export const openGithubUrl = (url: string) =>
  invoke<void>("open_github_url", { url });
export const getFatal = () => invoke<string | null>("get_fatal");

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
export const getBranchHistory = (
  repoId: RepoId,
  branch: string,
  cursor: string | null,
) =>
  invoke<{ version: number } & BranchHistory>("get_branch_history", {
    repoId,
    branch,
    cursor,
  });
export const getCommit = (repoId: RepoId, sha: string) =>
  invoke<CommitInfo>("get_commit", { repoId, sha });
export const getRepoGraph = (
  repoId: RepoId,
  scope: GraphScope,
  tips: string[] | null,
  offset: number,
) =>
  invoke<RepoGraphPage>("get_repo_graph", { repoId, scope, tips, offset });
export const getCommitFileDiff = (
  repoId: RepoId,
  sha: string,
  path: string,
  origPath: string | null,
  full: boolean,
) =>
  invoke<FileDiff>("get_commit_file_diff", {
    repoId,
    sha,
    path,
    origPath,
    full,
  });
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
export const detectGenerators = () =>
  invoke<GeneratorAvailability>("detect_generators");
/** Looks the CLIs up again (slower than `detectGenerators`, which reads the cache). */
export const refreshGenerators = () =>
  invoke<GeneratorAvailability>("refresh_generators");
export const generateCommitMessage = (repoId: RepoId, amend: boolean) =>
  invoke<JobId>("generate_commit_message", { repoId, amend });
export const cancelGeneration = (jobId: JobId) =>
  invoke<void>("cancel_generation", { jobId });

/** Rejects with an `OpError` object (tagged by `kind`). */
export const fetchRepo = (repoId: RepoId) =>
  invoke<void>("fetch_repo", { repoId });
/** Rejects with an `OpError` object. */
export const pullBranch = (
  repoId: RepoId,
  branch: string,
  stashFirst: boolean,
) => invoke<void>("pull_branch", { repoId, branch, stashFirst });
/** Rejects with an `OpError` object. */
export const pushBranch = (repoId: RepoId, branch: string) =>
  invoke<void>("push_branch", { repoId, branch });
/** Rejects with an `OpError` object. */
export const mergeIntoActive = (
  repoId: RepoId,
  branch: string,
  stashFirst: boolean,
) => invoke<void>("merge_into_active", { repoId, branch, stashFirst });
/** Rejects with an `OpError` object. */
export const continueRebase = (repoId: RepoId) =>
  invoke<void>("continue_rebase", { repoId });
/** Rejects with an `OpError` object. */
export const abortOperation = (repoId: RepoId) =>
  invoke<void>("abort_operation", { repoId });
/** Rejects with an `OpError` object. */
export const deleteBranch = (
  repoId: RepoId,
  branch: string,
  alsoRemote: boolean,
) => invoke<DeleteResult>("delete_branch", { repoId, branch, alsoRemote });
/** Local `git branch -m`. Rejects with an `OpError` object. */
export const renameBranch = (repoId: RepoId, branch: string, newName: string) =>
  invoke<void>("rename_branch", { repoId, branch, newName });
/** Rejects with an `OpError` object. */
export const applyStash = (repoId: RepoId, index: number, sha: string) =>
  invoke<void>("apply_stash", { repoId, index, sha });
/** Rejects with an `OpError` object. */
export const dropStash = (repoId: RepoId, index: number, sha: string) =>
  invoke<void>("drop_stash", { repoId, index, sha });
export const getRemoteNames = (repoId: RepoId) =>
  invoke<string[]>("get_remote_names", { repoId });
export const getOperationInfo = (repoId: RepoId) =>
  invoke<{ version: number } & OperationInfo>("get_operation_info", { repoId });
export const getConflictFile = (repoId: RepoId, path: string) =>
  invoke<{ version: number } & ConflictFile>("get_conflict_file", {
    repoId,
    path,
  });
export const getDeleteImpact = (
  repoId: RepoId,
  branch: string,
  alsoRemote: boolean,
) =>
  invoke<{ version: number } & DeleteImpact>("get_delete_impact", {
    repoId,
    branch,
    alsoRemote,
  });
export const listStashes = (repoId: RepoId) =>
  invoke<{ version: number } & StashList>("list_stashes", { repoId });
export const getRepoStats = (repoId: RepoId) =>
  invoke<{ version: number } & RepoStats>("get_repo_stats", { repoId });
export const getBranchDetails = (repoId: RepoId, shas: string[]) =>
  invoke<{ version: number } & BranchDetails>("get_branch_details", {
    repoId,
    shas,
  });
export const revealRepo = (repoId: RepoId) =>
  invoke<void>("reveal_repo", { repoId });
export const detectEditors = () => invoke<KnownEditor[]>("detect_editors");
export const openInEditor = (repoId: RepoId, path: string) =>
  invoke<void>("open_in_editor", { repoId, path });

export type { CreatePrBlocked, GitHubError, OpError };
