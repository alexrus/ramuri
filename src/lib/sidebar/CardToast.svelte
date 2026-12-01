<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import OpErrorAction from "../remote/OpErrorAction.svelte";
  import { remoteOps } from "../remote/remoteOps.svelte";

  let { repoId }: { repoId: RepoId } = $props();

  const scope = $derived(`card:${repoId}` as const);
  const entry = $derived(remoteOps.error(scope, repoId));
  let details = $state(false);
  // Hovered or focused: the reader is on it, hold the auto-hide.
  let hovered = $state(false);
  let focused = $state(false);
  // Details was opened: the toast stays until dismissed.
  let pinned = $state(false);
  $effect(() => {
    void entry;
    details = false;
    pinned = false;
    // The toast element can vanish without a mouseleave/focusout; do not carry the flags over.
    // Reset them only when it goes away: an error replaced in place stays under the pointer,
    // and no new mouseenter would fire.
    if (!entry) {
      hovered = false;
      focused = false;
    }
  });

  // Auto-hides after 6 s; a new failure (or leaving it) restarts the timer.
  $effect(() => {
    if (!entry || pinned || hovered || focused) return;
    const t = setTimeout(() => remoteOps.dismiss(scope, repoId), 6000);
    return () => clearTimeout(t);
  });

  const toggleDetails = () => {
    details = !details;
    pinned = true;
  };
</script>

{#if entry}
  <div
    class="toast"
    role="alert"
    onmouseenter={() => (hovered = true)}
    onmouseleave={() => (hovered = false)}
    onfocusin={() => (focused = true)}
    onfocusout={() => (focused = false)}
  >
    <div class="toast-row">
      <span class="msg">{entry.error.message}</span>
      <OpErrorAction {scope} {repoId} error={entry.error} onDetails={toggleDetails} />
      <button class="x" aria-label="Dismiss" title="Dismiss" onclick={() => remoteOps.dismiss(scope, repoId)}>&times;</button>
    </div>
    {#if details}<pre class="selectable">{entry.error.stderr}</pre>{/if}
  </div>
{/if}

<style>
  .toast {
    margin: 6px 2px 0;
    padding: 6px 8px;
    border-radius: 6px;
    border: 1px solid color-mix(in srgb, var(--red) 45%, var(--border));
    background: color-mix(in srgb, var(--red) 10%, var(--card));
    color: var(--text);
    font-size: 12px;
    cursor: default;
  }
  .toast-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }
  pre {
    margin: 6px 0 0;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-family: ui-monospace, monospace;
    font-size: 11px;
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
