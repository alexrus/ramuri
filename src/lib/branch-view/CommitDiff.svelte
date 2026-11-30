<script lang="ts">
  import DiffViewer from "../diff/DiffViewer.svelte";
  import type { CommitInspector } from "../stores/commitInspector.svelte";

  let { inspector }: { inspector: CommitInspector } = $props();
</script>

<div class="diff" data-testid="commit-diff">
  {#if inspector.info && !inspector.detailsError}
    {#if inspector.diffError}
      <div class="err" role="alert">
        {inspector.diffError}
        <button class="retry" onclick={() => inspector.retryDiff()}>Retry</button>
      </div>
    {:else}
      <DiffViewer diff={inspector.diff} loading={inspector.loadingDiff} onShowFull={() => inspector.showFullDiff()} />
    {/if}
  {/if}
</div>

<style>
  .diff { height: 100%; min-height: 0; min-width: 0; }
  .err { padding: 12px 16px; color: var(--danger, #c0392b); font-size: 12px; }
  .retry { margin-left: 6px; font: inherit; font-size: 11.5px; padding: 1px 8px; border-radius: 5px; border: 1px solid var(--border-strong, #ccc); background: var(--card, transparent); color: var(--text, inherit); cursor: pointer; }
</style>
