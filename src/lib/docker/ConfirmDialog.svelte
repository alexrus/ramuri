<script lang="ts">
  import Dialog from "../ui/Dialog.svelte";
  /** Modal confirm with a red confirm button; Cancel is focused and Escape cancels. The parent mounts it while open. */
  let {
    title,
    body,
    confirmLabel,
    onCancel,
    onConfirm,
  }: { title: string; body: string; confirmLabel: string; onCancel: () => void; onConfirm: () => void | Promise<void> } = $props();

  let cancelBtn = $state<HTMLButtonElement>();
  $effect(() => cancelBtn?.focus());
</script>

<Dialog label={title} {onCancel}>
  {#snippet children(d)}
  <div class="dialog">
    <h3>{title}</h3>
    <p>{body}</p>
    {#if d.error}<p class="err" role="alert">{d.error}</p>{/if}
    <div class="actions">
      <button class="btn" bind:this={cancelBtn} disabled={d.busy} onclick={onCancel}>Cancel</button>
      <button class="btn danger-fill" disabled={d.busy} onclick={() => void d.run(onConfirm)}>{confirmLabel}</button>
    </div>
  </div>
  {/snippet}
</Dialog>

<style>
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
  .err { margin: 0; font-size: 12px; color: var(--red); white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
