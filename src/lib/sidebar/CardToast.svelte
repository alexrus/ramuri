<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { remoteOps } from "../remote/remoteOps.svelte";

  let { repoId }: { repoId: RepoId } = $props();

  const entry = $derived(remoteOps.error(`card:${repoId}`, repoId));

  // Auto-hides after 6 s; a new failure restarts the timer.
  $effect(() => {
    if (!entry) return;
    const t = setTimeout(() => remoteOps.dismiss(`card:${repoId}`, repoId), 6000);
    return () => clearTimeout(t);
  });
</script>

{#if entry}
  <div class="toast" role="alert">
    <span class="msg">{entry.error.message}</span>
    <button class="x" aria-label="Dismiss" title="Dismiss" onclick={() => remoteOps.dismiss(`card:${repoId}`, repoId)}>&times;</button>
  </div>
{/if}

<style>
  .toast {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin: 6px 2px 0;
    padding: 6px 8px;
    border-radius: 6px;
    border: 1px solid color-mix(in srgb, var(--red) 45%, var(--border));
    background: color-mix(in srgb, var(--red) 10%, var(--card));
    color: var(--text);
    font-size: 12px;
    cursor: default;
  }
  .msg {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .x {
    all: unset;
    cursor: pointer;
    color: var(--muted);
    line-height: 1;
    padding: 0 2px;
  }
  .x:hover {
    color: var(--text);
  }
</style>
