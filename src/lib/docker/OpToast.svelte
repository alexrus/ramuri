<script lang="ts">
  import { dockerOps, type OpScope } from "./dockerOps.svelte";

  /** Failure toast of a docker panel (like `CardToast`): the first stderr line; the full text is in Action output. */
  let { scope }: { scope: OpScope } = $props();

  const entry = $derived(dockerOps.error(scope));
  // Hovered or focused: the reader is on it, hold the auto-hide.
  let hovered = $state(false);
  let focused = $state(false);

  // Auto-hides after 6 s; a new failure (or leaving it) restarts the timer.
  $effect(() => {
    if (!entry || hovered || focused) return;
    const t = setTimeout(() => dockerOps.dismiss(scope), 6000);
    return () => clearTimeout(t);
  });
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
    <span class="msg">{entry.message}</span>
    <button class="x" aria-label="Dismiss" title="Dismiss" onclick={() => dockerOps.dismiss(scope)}>&times;</button>
  </div>
{/if}

<style>
  .toast {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin: 8px 16px 0;
    padding: 6px 8px;
    border-radius: 6px;
    border: 1px solid color-mix(in srgb, var(--red) 45%, var(--border));
    background: color-mix(in srgb, var(--red) 10%, var(--card));
    color: var(--text);
    font-size: 12px;
    flex: none;
  }
  .msg {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
    user-select: text;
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
