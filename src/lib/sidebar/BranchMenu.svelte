<script lang="ts" generics="T extends string">
  interface Item {
    id: T;
    label: string;
    disabled?: boolean;
    tooltip?: string;
    separatorBefore?: boolean;
    danger?: boolean;
  }

  let {
    title,
    items,
    x,
    y,
    onPick,
    onClose,
  }: {
    title: string;
    items: Item[];
    x: number;
    y: number;
    onPick: (id: T) => void;
    onClose: () => void;
  } = $props();

  const MARGIN = 4;
  let el = $state<HTMLElement | null>(null);
  let size = $state({ w: 236, h: 0 });

  // Measure after render (and when the items change) to keep the menu inside the window.
  $effect(() => {
    items;
    if (!el) return;
    const r = el.getBoundingClientRect();
    size = { w: r.width, h: r.height };
  });

  const left = $derived(Math.max(MARGIN, Math.min(x, window.innerWidth - size.w - MARGIN)));
  const top = $derived(Math.max(MARGIN, Math.min(y, window.innerHeight - size.h - MARGIN)));

  function onKey(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    e.preventDefault();
    onClose();
  }
</script>

<!-- preventDefault: inside a Dialog, Escape closes the menu, not the dialog. -->
<svelte:window onkeydown={onKey} onpointerdown={onClose} />

<div
  class="ctx"
  bind:this={el}
  role="menu"
  tabindex="-1"
  data-no-drag
  style="left:{left}px;top:{top}px"
  onpointerdown={(e) => e.stopPropagation()}
>
  <div class="title">{title}</div>
  {#each items as it (it.id)}
    {#if it.separatorBefore}<div class="sep" role="separator"></div>{/if}
    <button
      class="it"
      class:danger={it.danger}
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
  .sep {
    height: 1px;
    margin: 4px 2px;
    background: var(--border);
  }
  .it.danger {
    color: var(--red);
  }
  .it.danger:hover:not(:disabled) {
    color: var(--card);
    background: var(--red);
  }
  .it:disabled {
    color: var(--faint);
    cursor: not-allowed;
  }
</style>
