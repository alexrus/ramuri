// Shared by the web demo's fake Tauri layer (web-demo/) and the fixture recorder (branch
// demo-mode): how a command call is keyed, and which commands read, write or only keep UI state.
// The desktop app never imports this module.

/** A JSON value, or bytes as base64 (`ArrayBuffer` results and channel frames). */
export type Encoded = unknown;

export interface Fixtures {
  /** ISO time of the recording; the demo's clock starts here. */
  recordedAt: string;
  /** cmd → fixtureKey → encoded result. */
  invokes: Record<string, Record<string, Encoded>>;
  /** event → payloads replayed to every new listener. */
  events: Record<string, unknown[]>;
  /** fixtureKey of the call that opened the channel → frames sent on it. */
  channels: Record<string, Encoded[]>;
}

/** Commands that only remember UI state; the fake keeps them in memory. */
export const UI_STATE_COMMANDS: ReadonlySet<string> = new Set([
  "set_selection",
  "update_repo_state",
  "set_shown_terminal",
  "mark_terminal_seen",
  "set_github_interest",
  "clear_github_interest",
  "ack_terminal_output",
  "detach_container_logs",
  "resize_terminal",
]);

const EXTRA_READS = [
  "agent_detail",
  "agent_hooks_status",
  "agent_hooks_preview",
  "check_branch_name",
  "container_details",
  "container_stats",
  "running_containers",
  "running_processes",
  "detect_editors",
  "detect_generators",
  "attach_terminal_output",
  "attach_container_logs",
  "create_pr_url",
];

/** Every command name the app invokes (kept in sync with ipc.ts by fixtures.test.ts). */
const ALL_COMMANDS = [
  "abort_operation", "ack_terminal_output", "activate_repo", "add_repos", "add_worktree", "agent_detail",
  "agent_hooks_preview", "agent_hooks_status", "apply_stash", "attach_container_logs", "attach_terminal_output",
  "cancel_generation", "cancel_git_job", "check_branch_name", "checkout_remote_branch", "clear_github_interest",
  "clear_terminal", "close_terminal", "close_terminals", "commit", "confirm_quit", "container_action",
  "container_details", "container_stats", "continue_rebase", "create_branch", "create_pr_url", "deactivate_repo",
  "delete_branch", "detach_container_logs", "detect_editors", "detect_generators", "discard", "drop_stash",
  "fetch_repo", "focus_agent", "generate_commit_message", "get_activity", "get_branch_details",
  "get_branch_history", "get_branch_prs", "get_commit", "get_commit_checks", "get_commit_file_diff",
  "get_conflict_file", "get_delete_impact", "get_fatal", "get_file_diff", "get_github_auth", "get_github_health",
  "get_github_statuses", "get_open_prs", "get_operation_info", "get_remote_names", "get_repo_graph",
  "get_repo_state", "get_repo_stats", "get_settings", "get_snapshots", "get_terminal_buffer",
  "get_worktree_files", "github_check_again", "group_action", "hide_agent", "hide_main_window",
  "install_agent_hooks", "interrupt_terminal", "list_agents", "list_containers", "list_repos", "list_stashes",
  "list_terminals", "locate_repo", "merge_into_active", "open_container_shell", "open_github_url",
  "open_in_editor", "open_settings", "open_terminal", "open_terminal_link", "prune_worktrees", "pull_branch",
  "push_branch", "remove_agent_hooks", "remove_repo", "remove_worktree", "rename_branch", "rescan_repo",
  "resize_terminal", "resume_agent", "reveal_repo", "running_containers", "running_processes", "set_github_interest",
  "set_selection", "set_shown_terminal", "stage", "switch_branch", "unstage", "update_repo_state",
  "update_settings", "write_terminal", "write_terminal_binary",
];

/** Commands answered from the recording. */
export const READ_COMMANDS: ReadonlySet<string> = new Set(
  ALL_COMMANDS.filter((c) => /^(get|list)_/.test(c) || EXTRA_READS.includes(c)),
);

/** Commands that would change something; the demo answers them with a no-op. */
export const WRITE_COMMANDS: ReadonlySet<string> = new Set(
  ALL_COMMANDS.filter((c) => !READ_COMMANDS.has(c) && !UI_STATE_COMMANDS.has(c)),
);

const NO_OUTPUT = { exitCode: 0, stdout: "", stderr: "", cancelled: false, timedOut: false };
/** A commit that "fails" keeps the typed message in the box (a success would clear it). */
const COMMIT_DISABLED = { ...NO_OUTPUT, exitCode: 1, stderr: "Disabled in the live demo." };

/**
 * No-op result of each write that returns a value. `{ $read: cmd }` means "the recorded
 * result of that read with the same arguments" (the state the write would have returned);
 * `{ $reject: true }` rejects with the notice text, for callers that would otherwise wait on
 * a job that never runs.
 */
export const WRITE_RESULTS: Record<string, unknown> = {
  add_repos: { added: [], skipped: [], persistError: null },
  add_worktree: "",
  locate_repo: { $read: "list_repos" },
  update_settings: { $read: "get_settings" },
  activate_repo: { $read: "get_repo_state" },
  deactivate_repo: { $read: "get_repo_state" },
  open_terminal: "demo",
  open_container_shell: "demo",
  resume_agent: "demo",
  stage: NO_OUTPUT,
  unstage: NO_OUTPUT,
  discard: NO_OUTPUT,
  commit: COMMIT_DISABLED,
  generate_commit_message: { $reject: true },
  delete_branch: { remoteError: null },
};

/** Runtime terminal id → stable id (`t<n>`, in `list_terminals` order). The recorder fills it. */
export const stableIds = new Map<string, string>();

const DROPPED = new Set(["channel", "jobId", "id"]);

function sortKeys(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(sortKeys);
  if (v && typeof v === "object") {
    const o = v as Record<string, unknown>;
    return Object.fromEntries(Object.keys(o).sort().map((k) => [k, sortKeys(o[k])]));
  }
  return v;
}

/** Stable key of one call: sorted JSON of its arguments, without volatile ones. */
export function fixtureKey(cmd: string, args: Record<string, unknown> | undefined): string {
  const kept: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(args ?? {})) {
    if (DROPPED.has(k)) continue;
    kept[k] = k === "terminalId" && typeof v === "string" ? (stableIds.get(v) ?? v) : v;
  }
  return `${cmd} ${JSON.stringify(sortKeys(kept))}`;
}

function toBase64(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s);
}

/** JSON-safe form of a result: bytes become `{ $bytes: base64 }`. */
export function encode(v: unknown): Encoded {
  if (v instanceof ArrayBuffer) return { $bytes: toBase64(new Uint8Array(v)) };
  if (ArrayBuffer.isView(v)) return { $bytes: toBase64(new Uint8Array(v.buffer, v.byteOffset, v.byteLength)) };
  return v;
}

export function decode(e: Encoded): unknown {
  if (e && typeof e === "object" && "$bytes" in e && typeof (e as { $bytes: unknown }).$bytes === "string") {
    const s = atob((e as { $bytes: string }).$bytes);
    const out = new Uint8Array(s.length);
    for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
    return out.buffer;
  }
  return e;
}
