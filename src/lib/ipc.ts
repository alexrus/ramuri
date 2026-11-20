import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { AddResult } from "./generated/AddResult";
import type { GitJobEvent } from "./generated/GitJobEvent";
import type { JobId } from "./generated/JobId";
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
  "settings-changed": Settings;
  "repo-state-changed": { repoId: RepoId; state: RepoState };
  "repos-added": AddResult;
  "repos-changed": RepoInfo[];
  "fatal-error": { message: string };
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
export const getFatal = () => invoke<string | null>("get_fatal");
export const openSettings = () => invoke<void>("open_settings");

/** Folder picker, then `add_repos`. Null when the dialog was cancelled. */
export async function pickAndAddRepos(): Promise<AddResult | null> {
  const picked = await open({ directory: true, multiple: true });
  if (!picked) return null;
  return addRepos(Array.isArray(picked) ? picked : [picked]);
}
