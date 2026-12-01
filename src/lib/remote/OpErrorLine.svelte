<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import Icon from "../ui/Icon.svelte";
  import OpErrorAction from "./OpErrorAction.svelte";
  import { remoteOps, type Scope } from "./remoteOps.svelte";

  let { scope, repoId, branch }: { scope: Scope; repoId: RepoId; branch?: string } = $props();

  // Panel: an error belongs to its branch (or the repo); a failed fetch shows in the banner.
  const entry = $derived.by(() => {
    const e = remoteOps.error(scope, repoId);
    if (!e || scope !== "panel") return e;
    if (e.op === "fetch") return null;
    if (e.branch !== "" && branch !== undefined && e.branch !== branch) return null;
    return e;
  });
  let details = $state(false);
  $effect(() => {
    void entry;
    details = false;
  });
</script>

{#if entry}
  <div class="err" role="alert">
    <div class="row">
      <span class="msg">{entry.error.message}</span>
      <OpErrorAction {scope} {repoId} error={entry.error} onDetails={() => (details = !details)} />
      <button class="x" aria-label="Dismiss" onclick={() => remoteOps.dismiss(scope, repoId)}><Icon name="x" /></button>
    </div>
    {#if details}<pre class="selectable">{entry.error.stderr}</pre>{/if}
  </div>
{/if}

<style>
  .err { border-bottom: 1px solid var(--border); background: var(--diff-del); color: var(--red); padding: 6px 16px; font-size: 12.5px; }
  .row { display: flex; align-items: center; gap: 10px; }
  .msg { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  pre { margin: 6px 0 0; white-space: pre-wrap; font-family: ui-monospace, monospace; font-size: 11.5px; }
  .x { font: inherit; font-size: 15px; line-height: 1; border: none; background: none; color: var(--muted); cursor: pointer; padding: 0 4px; display: inline-flex; align-items: center; }
</style>
