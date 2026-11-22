<script lang="ts">
  import type { OpError } from "../generated/OpError";
  import type { RepoId } from "../generated/RepoId";
  import { errorAction } from "./errorText";
  import { remoteOps, type Scope } from "./remoteOps.svelte";

  // The single per-kind action of an op error: Details (the caller shows
  // the stderr), Retry or Pull.
  let {
    scope,
    repoId,
    error,
    onDetails,
  }: { scope: Scope; repoId: RepoId; error: OpError; onDetails: () => void } = $props();

  const action = $derived(errorAction(error));
</script>

{#if action === "details"}
  <button class="btn" onclick={onDetails}>Details</button>
{:else if action === "retry"}
  <button class="btn" onclick={() => remoteOps.runAction(scope, repoId)}>Retry</button>
{:else if action === "pull"}
  <button class="btn" onclick={() => remoteOps.runAction(scope, repoId)}>Pull</button>
{/if}

<style>
  .btn { font: inherit; font-size: 11.5px; padding: 2px 9px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; flex: none; }
  .btn:hover { background: var(--card-hover); }
</style>
