<script lang="ts">
  import { untrack } from "svelte";
  import type { ConflictFile } from "../generated/ConflictFile";
  import type { RepoId } from "../generated/RepoId";
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import { getConflictFile } from "../ipc";
  import { onSnapshotsChanged, snapshots } from "../stores/snapshots.svelte";
  import { errText } from "./conflict";
  import { lineWrap } from "../stores/lineWrap.svelte";

  let { repoId, file }: { repoId: RepoId; file: WorktreeFile } = $props();

  let content = $state<ConflictFile | null>(null);
  let error = $state<string | null>(null);
  let gen = 0;
  let tick = $state(0);
  // Only this repo's own snapshots count: another repo's refresh must not refetch.
  $effect(() => {
    // Untracked: only the subscription below reacts to snapshots, not this effect.
    let seen = untrack(() => snapshots.get(repoId)?.version);
    return onSnapshotsChanged(() => {
      const v = snapshots.get(repoId)?.version;
      if (v === seen) return;
      seen = v;
      tick++;
    });
  });
  // Reload when the file changes or a new snapshot lands (an editor saved it).
  $effect(() => {
    const path = file.path;
    void tick;
    const mine = ++gen;
    getConflictFile(repoId, path).then(
      (c) => {
        if (mine !== gen) return;
        content = c;
        error = null;
      },
      (e) => {
        if (mine !== gen) return;
        content = null;
        error = errText(e);
      },
    );
  });
</script>

<div class="cdiff selectable" data-testid="conflict-diff">
  <div class="head"><b>{file.path}</b></div>
  {#if error}
    <div class="note err">{error}</div>
  {:else if !content}
    <div class="note">Loading…</div>
  {:else if content.tooLarge}
    <div class="note">File too large to show here. Open it in your editor.</div>
  {:else}
    <div class="lines" class:wrap={lineWrap.value}>
      {#each content.lines as l, i (i)}
        <div class="cl {l.region}"><span class="ln">{i + 1}</span><span class="c">{l.text}{l.truncated ? "..." : ""}</span></div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .cdiff { display: flex; flex-direction: column; min-height: 0; flex: 1; }
  .head { padding: 6px 12px; border-bottom: 1px solid var(--border); font-size: 12px; }
  .note { padding: 12px; color: var(--muted); font-size: 12px; }
  .note.err { color: var(--red); }
  .lines { flex: 1; min-height: 0; overflow: auto; font-family: ui-monospace, monospace; font-size: 12px; }
  .cl { display: flex; white-space: pre; line-height: 20px; }
  /* Only the code wraps; line numbers stay on one line. */
  .wrap .c { min-width: 0; white-space: pre-wrap; overflow-wrap: anywhere; }
  .ln { width: 44px; flex: none; text-align: right; padding-right: 10px; color: var(--faint); -webkit-user-select: none; user-select: none; }
  .ours { background: var(--conflict-ours); }
  .theirs { background: var(--conflict-theirs); }
  .marker { background: var(--diff-hunk); color: var(--muted); }
  .base { background: var(--diff-hunk); }
</style>
