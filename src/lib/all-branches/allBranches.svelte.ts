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
  loadAuthors(shas: string[]): void;
  dispose(): void;
}

/** Per-open data of the All branches modal (one instance per open modal). */
export function createAllBranchesData(repoId: RepoId): AllBranchesData {
  const authors = $state<Record<string, string>>({});
  let remotePrs = $state<Record<string, RemotePr | null>>({});
  const pending = new Set<string>();
  let disposed = false;

  function loadAuthors(shas: string[]): void {
    const todo = [...new Set(shas)].filter((s) => !(s in authors) && !pending.has(s));
    for (let i = 0; i < todo.length; i += CHUNK) {
      const chunk = todo.slice(i, i + CHUNK);
      for (const s of chunk) pending.add(s);
      getBranchDetails(repoId, chunk)
        .then((res) => {
          // Commits are immutable: results only add entries, whatever their version.
          if (disposed) return;
          for (const [sha, c] of Object.entries(res.commits)) authors[sha] = c.authorName;
        })
        .catch(() => {
          // skeleton stays; a later range change retries
        })
        .finally(() => {
          for (const s of chunk) pending.delete(s);
        });
    }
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
    loadAuthors,
    dispose() {
      disposed = true;
      stop();
    },
  };
}
