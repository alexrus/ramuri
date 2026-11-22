<script lang="ts">
  import DiffViewer from "../diff/DiffViewer.svelte";
  import { branchView, retryCommitDiff, showFullCommitDiff } from "../stores/branchView.svelte";
</script>

<div class="diff" data-testid="commit-diff">
  {#if branchView.commitInfo && !branchView.detailsError}
    {#if branchView.commitDiffError}
      <div class="err" role="alert">
        {branchView.commitDiffError}
        <button class="retry" onclick={retryCommitDiff}>Retry</button>
      </div>
    {:else}
      <DiffViewer diff={branchView.commitDiff} loading={branchView.loadingCommitDiff} onShowFull={showFullCommitDiff} />
    {/if}
  {/if}
</div>

<style>
  .diff { height: 100%; min-height: 0; min-width: 0; }
  .err { padding: 12px 16px; color: var(--danger, #c0392b); font-size: 12px; }
  .retry { margin-left: 6px; font: inherit; font-size: 11.5px; padding: 1px 8px; border-radius: 5px; border: 1px solid var(--border-strong, #ccc); background: var(--card, transparent); color: var(--text, inherit); cursor: pointer; }
</style>
