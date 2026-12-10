import { listRepos, on, setSelection } from "../ipc";
import type { RepoId } from "../generated/RepoId";
import type { RepoInfo } from "../generated/RepoInfo";
import { snapshots, onSnapshotsChanged } from "./snapshots.svelte";
import { containerByKey, groupBy, onContainersChanged } from "./containers.svelte";
import { agentById, agentsLoaded, onAgentsChanged } from "./agents.svelte";
import { onTerminalsChanged, terminalById, terminalGone } from "./terminals.svelte";
import { guardLeave } from "../files/guard";
import { hasUnsaved } from "./files.svelte";
import {
  NONE,
  narrowSelection,
  parseSelection,
  resolveSelection,
  type AgentLookup,
  type ContainerLookup,
  sameSelection,
  type Selection,
} from "./selection-logic";

let current = $state<Selection>(NONE);
let repoList = $state<RepoInfo[]>([]);
let reposLoaded = $state(false);
const reposSubscribers = new Set<() => void>();

/** Called after every `repos-changed` (once `selection.repos` holds the new list); returns the unsubscribe. */
export function onReposChanged(fn: () => void): () => void {
  reposSubscribers.add(fn);
  return () => reposSubscribers.delete(fn);
}

/** Selection before the All branches modal opened (memory only); null when none remembered. */
let previous = $state<Selection | null>(null);

export const selection = {
  get value(): Selection {
    return current;
  },
  /**
   * The app's repo list (from `list_repos` + `repos-changed`); the sidebar
   * should render from this.
   */
  get repos(): RepoInfo[] {
    return repoList;
  },
  /** True once the first repo list arrived (an empty `repos` before that is not "no repos"). */
  get loaded(): boolean {
    return reposLoaded;
  },
};

const hasTerminal = (id: string) => terminalById(id) !== undefined;

const containerLookup: ContainerLookup = {
  hasContainer: (repoId, key) => containerByKey(repoId, key) !== null,
  hasGroup: (repoId, project) => groupBy(repoId, project) !== null,
};

/** Before the first agents list (startup scan still running) every agent is trusted. */
const agentLookup: AgentLookup = { hasAgent: (id) => !agentsLoaded() || agentById(id) !== null };

/** A recreated container is briefly absent from the list; its selection waits this long before falling back. */
const RECREATE_GRACE_MS = 2000;
let graceTimer: ReturnType<typeof setTimeout> | null = null;

function clearGrace() {
  if (graceTimer !== null) clearTimeout(graceTimer);
  graceTimer = null;
}

function reresolve(graceExpired = false) {
  let lookup = containerLookup;
  if (current.kind === "container") {
    const { repoId, key } = current;
    if (containerLookup.hasContainer(repoId, key)) {
      clearGrace();
    } else if (!graceExpired) {
      // Keep the selection while the key is absent; re-resolve only if it stays absent.
      lookup = { ...containerLookup, hasContainer: () => true };
      graceTimer ??= setTimeout(() => {
        graceTimer = null;
        reresolve(true);
      }, RECREATE_GRACE_MS);
    }
  } else {
    clearGrace();
  }
  const next = resolveSelection(current, repoList, snapshots.map, hasTerminal, lookup, agentLookup);
  if (!sameSelection(next, current)) {
    current = next;
    void setSelection(next).catch((e) => console.error("set_selection failed", e));
  }
}

/**
 * Leaving the Files view with unsaved edits asks first, also from the All branches modal opened
 * over it; a cancel keeps the current selection.
 */
export async function select(sel: Selection): Promise<boolean> {
  // checked before awaiting, so a select with nothing unsaved still sets `current` synchronously
  if (hasUnsaved() && backdropSelection().kind === "files" && !(await guardLeave(sel))) return false;
  // repoList may be stale (repos-added precedes repos-changed): keep an unknown
  // repo; removal is handled by `reresolve` on repos-changed.
  // A terminal is trusted for the same reason: `terminals-changed` may trail the
  // `open_terminal` reply. Only one the list says is gone (id issued, not listed) is narrowed.
  const resolved = sel.kind === "terminal" && !terminalGone(sel.terminalId) ? sel : narrowSelection(sel, snapshots.map, hasTerminal, containerLookup, repoList, agentLookup);
  // Only the modal remembers where it came from; any other target forgets it, so a later
  // direct select (e.g. after a Checkout) leaves no stale restore target.
  if (resolved.kind === "allBranches") {
    if (current.kind !== "allBranches") previous = current;
  } else {
    previous = null;
  }
  clearGrace();
  current = resolved;
  await setSelection(resolved);
  return true;
}

/** Shows Settings in the detail column, scrolled to `section` (a section id or title). */
export async function openSettings(section?: string): Promise<boolean> {
  return select({ kind: "settings", section });
}

export async function openAllBranches(repoId: RepoId): Promise<void> {
  await select({ kind: "allBranches", repoId });
}

/** Restores the selection from before the modal; at startup (none remembered) goes to the repo. */
export async function closeAllBranches(): Promise<void> {
  if (current.kind !== "allBranches") return;
  await select(previous ?? { kind: "repo", repoId: current.repoId });
}

/** What the panel behind the modal shows: the selection before it opened, else the repo. */
export function backdropSelection(): Selection {
  if (current.kind !== "allBranches") return current;
  // Same trust rule as `select`: a terminal is kept; a branch deleted meanwhile falls back to the repo.
  if (!previous) return { kind: "repo", repoId: current.repoId };
  return previous.kind === "terminal" && !terminalGone(previous.terminalId) ? previous : narrowSelection(previous, snapshots.map, hasTerminal, containerLookup, repoList, agentLookup);
}

/**
 * Call after `initSnapshots` and `initTerminals` (a restored terminal selection
 * needs the terminal list, or it falls back to the repo). `lastSelection` is `settings.ui.lastSelection`;
 * it is resolved once repos and snapshots are loaded.
 */
export async function initSelection(lastSelection: unknown): Promise<void> {
  let eventSeen = false;
  await on("repos-changed", (repos) => {
    eventSeen = true;
    repoList = repos;
    reposLoaded = true;
    reresolve();
    reposSubscribers.forEach((fn) => fn());
  });
  onSnapshotsChanged(() => reresolve());
  onTerminalsChanged(() => reresolve());
  onContainersChanged(() => reresolve());
  onAgentsChanged(() => reresolve());
  const listed = await listRepos();
  // a repos-changed event that landed meanwhile is newer
  if (!eventSeen) repoList = listed;
  reposLoaded = true;
  const restored = resolveSelection(parseSelection(lastSelection), repoList, snapshots.map, hasTerminal, containerLookup, agentLookup);
  current = restored;
  // Core was started with the raw last repo; tell it the resolved selection.
  if (!sameSelection(restored, parseSelection(lastSelection))) {
    void setSelection(restored).catch((e) => console.error("set_selection failed", e));
  }
}
