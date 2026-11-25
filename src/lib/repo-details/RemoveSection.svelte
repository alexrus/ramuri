<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import RemoveRepoDialog from "../sidebar/RemoveRepoDialog.svelte";
  import { selection } from "../stores/selection.svelte";

  let { repoId }: { repoId: RepoId } = $props();

  const repo = $derived(selection.repos.find((r) => r.id === repoId));
  let confirming = $state(false);
  let failure = $state<string | null>(null);
</script>

<div class="box">
  <div class="box-h">Remove</div>
  <div class="box-b">
    <p>Removes the repository from BranchKite only. Files on disk are untouched.</p>
    <button class="btn danger" disabled={!repo} onclick={() => ((failure = null), (confirming = true))}>Remove repository…</button>
    {#if failure}<p class="fail" role="alert">{failure}</p>{/if}
  </div>
</div>

{#if confirming && repo}
  <RemoveRepoDialog {repo} onClose={() => (confirming = false)} onError={(m) => (failure = m)} />
{/if}

<style>
  .box { background: var(--card); border: 1px solid var(--border); border-radius: 9px; }
  .box-h { padding: 10px 14px; border-bottom: 1px solid var(--border); font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); font-weight: 600; }
  .box-b { padding: 12px 14px; }
  p { margin: 0 0 10px; font-size: 12px; color: var(--muted); }
  .fail { color: var(--red); margin: 8px 0 0; overflow-wrap: anywhere; }
  .btn { font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn.danger { color: var(--red); }
</style>
