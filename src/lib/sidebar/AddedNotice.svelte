<script lang="ts">
  import type { Skipped } from "../generated/Skipped";
  import { skipReasonText } from "./edgeStates";

  let { added, skipped, onDismiss }: { added: number; skipped: Skipped[]; onDismiss: () => void } = $props();
</script>

<div class="inline-err" role="status">
  <span class="body">
    <b>Added {added} of {added + skipped.length} folders.</b>
    {#each skipped as s (s.path)}
      <span class="skip"><span class="mono">{s.path}</span> {skipReasonText(s.reason)}</span>
    {/each}
  </span>
  <button class="x" aria-label="Dismiss" onclick={onDismiss}>✕</button>
</div>

<style>
  .inline-err {
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid color-mix(in srgb, var(--red) 40%, transparent);
    background: color-mix(in srgb, var(--red) 8%, var(--card));
    color: var(--text);
    font-size: 12px;
    display: flex;
    gap: 8px;
    align-items: flex-start;
  }
  .body {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .skip {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .mono {
    font-family: ui-monospace, monospace;
    color: var(--text);
  }
  .x {
    border: none;
    background: none;
    color: var(--muted);
    cursor: pointer;
    padding: 0 2px;
    font: inherit;
  }
  .x:hover {
    color: var(--text);
  }
</style>
