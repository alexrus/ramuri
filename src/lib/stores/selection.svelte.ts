import { listRepos, on, setSelection } from "../ipc";
import type { RepoInfo } from "../generated/RepoInfo";
import { snapshots, onSnapshotsChanged } from "./snapshots.svelte";
import { onTerminalsChanged, terminalById } from "./terminals.svelte";
import {
  NONE,
  narrowSelection,
  parseSelection,
  resolveSelection,
  sameSelection,
  type Selection,
} from "./selection-logic";

let current = $state<Selection>(NONE);
let repoList = $state<RepoInfo[]>([]);
let reposLoaded = $state(false);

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

function reresolve() {
  const next = resolveSelection(current, repoList, snapshots.map, hasTerminal);
  if (!sameSelection(next, current)) {
    current = next;
    void setSelection(next).catch((e) => console.error("set_selection failed", e));
  }
}

export async function select(sel: Selection): Promise<void> {
  // repoList may be stale (repos-added precedes repos-changed): keep an unknown
  // repo; removal is handled by `reresolve` on repos-changed.
  // A terminal is trusted for the same reason: `terminals-changed` may trail the
  // `open_terminal` reply; `reresolve` drops it once the list says it is gone.
  const resolved = sel.kind === "terminal" ? sel : narrowSelection(sel, snapshots.map, hasTerminal);
  current = resolved;
  await setSelection(resolved);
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
  });
  onSnapshotsChanged(reresolve);
  onTerminalsChanged(reresolve);
  const listed = await listRepos();
  // a repos-changed event that landed meanwhile is newer
  if (!eventSeen) repoList = listed;
  reposLoaded = true;
  const restored = resolveSelection(parseSelection(lastSelection), repoList, snapshots.map, hasTerminal);
  current = restored;
  // Core was started with the raw last repo; tell it the resolved selection.
  if (!sameSelection(restored, parseSelection(lastSelection))) {
    void setSelection(restored).catch((e) => console.error("set_selection failed", e));
  }
}
