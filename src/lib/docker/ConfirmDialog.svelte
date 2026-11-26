<script lang="ts">
  /** Modal confirm with a red confirm button; Cancel is focused and Escape cancels. The parent mounts it while open. */
  let {
    title,
    body,
    confirmLabel,
    onCancel,
    onConfirm,
  }: { title: string; body: string; confirmLabel: string; onCancel: () => void; onConfirm: () => void } = $props();

  let cancelBtn = $state<HTMLButtonElement>();
  $effect(() => cancelBtn?.focus());
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="scrim" data-no-drag onkeydown={(e) => e.key === "Escape" && onCancel()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={title}>
    <h3>{title}</h3>
    <p>{body}</p>
    <div class="actions">
      <button class="btn" bind:this={cancelBtn} onclick={onCancel}>Cancel</button>
      <button class="btn danger-fill" onclick={onConfirm}>{confirmLabel}</button>
    </div>
  </div>
</div>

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
