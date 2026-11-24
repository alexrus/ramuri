<script lang="ts">
  import { closeTerminal } from "../ipc";
  import { closeRequest } from "./closeRequest.svelte";
  import { clip } from "./rowView";

  const t = $derived(closeRequest.value);
  const label = $derived(t ? t.foreground?.label || t.shellName : "");

  let cancelBtn = $state<HTMLButtonElement>();
  $effect(() => cancelBtn?.focus());

  function confirm() {
    const target = closeRequest.value;
    closeRequest.clear();
    if (target) void closeTerminal(target.id).catch((e) => console.error("close_terminal failed", e));
  }
</script>

{#if t}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scrim" data-no-drag onkeydown={(e) => e.key === "Escape" && closeRequest.clear()}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label="Stop {label}">
      <h3 title={label}>Stop {clip(label)}?</h3>
      <p>Closing the terminal ends it.</p>
      <div class="actions">
        <button class="btn" bind:this={cancelBtn} onclick={() => closeRequest.clear()}>Cancel</button>
        <button class="btn danger-fill" onclick={confirm}>Close</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .scrim {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.35);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 100;
  }
  .dialog {
    background: var(--window);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: var(--shadow);
    padding: 16px 18px;
    min-width: 320px;
    max-width: 460px;
  }
  h3 {
    margin: 0 0 8px;
    font-size: 14px;
    overflow-wrap: anywhere;
  }
  p {
    margin: 4px 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
  }
  .btn {
    font: inherit;
    font-size: 12px;
    padding: 4px 12px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--card);
    color: var(--text);
    cursor: pointer;
  }
  .btn:hover {
    background: var(--card-hover);
  }
  .danger-fill {
    background: var(--red);
    border-color: var(--red);
    color: var(--card);
  }
</style>
