<script lang="ts">
  import type { MenuItem } from "./menu";

  let {
    title,
    items,
    x,
    y,
    onPick,
    onClose,
  }: {
    title: string;
    items: MenuItem[];
    x: number;
    y: number;
    onPick: (id: MenuItem["id"]) => void;
    onClose: () => void;
  } = $props();
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onClose()} onpointerdown={onClose} />

<div
  class="ctx"
  role="menu"
  tabindex="-1"
  data-no-drag
  style="left:{x}px;top:{y}px"
  onpointerdown={(e) => e.stopPropagation()}
>
  <div class="title">{title}</div>
  {#each items as it (it.id)}
    <button
      class="it"
      role="menuitem"
      disabled={it.disabled}
      title={it.tooltip}
      onclick={() => {
        onPick(it.id);
        onClose();
      }}>{it.label}</button
    >
  {/each}
</div>

<style>
  .ctx {
    position: fixed;
    z-index: 90;
    width: 236px;
    background: var(--window);
    color: var(--text);
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    box-shadow: var(--shadow);
    padding: 5px;
    font-size: 13px;
    cursor: default;
  }
  .title {
    padding: 4px 9px 6px;
    font-weight: 600;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .it {
    display: block;
    width: 100%;
    text-align: left;
    font: inherit;
    padding: 5px 9px;
    border: none;
    border-radius: 5px;
    background: none;
    color: inherit;
    cursor: pointer;
  }
  .it:hover:not(:disabled) {
    background: var(--blue);
    color: var(--card);
  }
  .it:disabled {
    color: var(--faint);
    cursor: not-allowed;
  }
</style>
