import { SvelteSet } from "svelte/reactivity";
import type { RemotePr } from "../generated/RemotePr";
import type { RepoId } from "../generated/RepoId";
import { getBranchDetails, getBranchPrs } from "../ipc";
import { snapshots } from "../stores/snapshots.svelte";

const CHUNK = 100;

export interface AllBranchesData {
  /** Author name by tip SHA; a missing SHA is still loading. */
  readonly authors: Record<string, string>;
  /** PR by `<remote>/<name>` for remote-only rows; `{}` when GitHub is unavailable. */
  readonly remotePrs: Record<string, RemotePr | null>;
  /** SHAs whose chunk failed; a later `loadAuthors` or `retryFailed` asks again. */
  readonly failed: ReadonlySet<string>;
  /**
   * Resolves once every chunk it started or found in flight for `shas` has settled; never
   * rejects (a failed chunk lands in `failed`).
   */
  loadAuthors(shas: string[]): Promise<void>;
  /** Reloads the failed SHAs, clearing `failed` first. */
  retryFailed(): Promise<void>;
  dispose(): void;
}

/** Per-open data of the All branches modal (one instance per open modal). */
export function createAllBranchesData(repoId: RepoId): AllBranchesData {
  const authors = $state<Record<string, string>>({});
  let remotePrs = $state<Record<string, RemotePr | null>>({});
  const failed = new SvelteSet<string>();
  /** In-flight chunk request by SHA: a second caller awaits it instead of asking again. */
  const inFlight = new Map<string, Promise<void>>();
  let disposed = false;

  function fetchChunk(chunk: string[]): Promise<void> {
    const p = getBranchDetails(repoId, chunk)
      .then((res) => {
        // Commits are immutable: results only add entries, whatever their version.
        if (disposed) return;
        for (const [sha, c] of Object.entries(res.commits)) authors[sha] = c.authorName;
        for (const s of chunk) failed.delete(s);
      })
      .catch(() => {
        // skeleton stays; Retry or a later range change asks again
        if (!disposed) for (const s of chunk) failed.add(s);
      })
      .finally(() => {
        for (const s of chunk) if (inFlight.get(s) === p) inFlight.delete(s);
      });
    for (const s of chunk) inFlight.set(s, p);
    return p;
  }

  function loadAuthors(shas: string[]): Promise<void> {
    const waits = new Set<Promise<void>>();
    const todo: string[] = [];
    for (const s of new Set(shas)) {
      if (s in authors) continue;
      const p = inFlight.get(s);
      if (p) waits.add(p);
      else todo.push(s);
    }
    for (let i = 0; i < todo.length; i += CHUNK) waits.add(fetchChunk(todo.slice(i, i + CHUNK)));
    return Promise.all(waits).then(() => {});
  }

  function retryFailed(): Promise<void> {
    const shas = [...failed];
    failed.clear();
    return loadAuthors(shas);
  }

  let prSeq = 0;
  async function loadPrs(refs: { remote: string; name: string }[]): Promise<void> {
    const mine = ++prSeq;
    let next: Record<string, RemotePr | null> = {};
    try {
      next = await getBranchPrs(repoId, refs);
    } catch {
      next = {}; // GitHubError: every pill shows —
    }
    if (!disposed && mine === prSeq) remotePrs = next;
  }

  let lastKey: string | null = null;
  const stop = $effect.root(() => {
    $effect(() => {
      const remotes = snapshots.get(repoId)?.data?.remoteBranches ?? [];
      const refs = remotes
        .filter((b) => !b.hasLocal && b.name !== "HEAD")
        .map((b) => ({ remote: b.remote, name: b.name }))
        .sort((a, b) => `${a.remote}/${a.name}`.localeCompare(`${b.remote}/${b.name}`));
      const key = refs.map((r) => `${r.remote}/${r.name}`).join("\n");
      if (key === lastKey) return;
      lastKey = key;
      if (refs.length === 0) {
        prSeq++;
        remotePrs = {};
        return;
      }
      void loadPrs(refs);
    });
  });

  return {
    authors,
    get remotePrs() {
      return remotePrs;
    },
    failed,
    loadAuthors,
    retryFailed,
    dispose() {
      disposed = true;
      stop();
    },
  };
}
