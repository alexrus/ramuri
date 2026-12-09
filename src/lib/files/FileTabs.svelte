<script lang="ts">
  import FileIcon from "./FileIcon.svelte";
  let {
    tabs,
    preview,
    active,
    letters,
    dirty,
    conflicts,
    onActivate,
    onPin,
    onClose,
  }: {
    tabs: string[];
    preview: string | null;
    active: string | null;
    letters: Map<string, string>;
    dirty: Set<string>;
    /** Changed on disk while edited here. */
    conflicts: Set<string>;
    onActivate(path: string): void;
    onPin(path: string): void;
    onClose(path: string): void;
  } = $props();

  const all = $derived(preview === null ? tabs : [...tabs, preview]);
  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);
</script>

<div class="tabs" role="tablist">
  {#each all as p (p)}
    {@const letter = letters.get(p)}
    <div
      class="tab"
      class:on={p === active}
      class:preview={p === preview}
      class:conflict={conflicts.has(p)}
      role="tab"
      tabindex="0"
      aria-selected={p === active}
      title={p}
      onclick={() => onActivate(p)}
      ondblclick={() => onPin(p)}
      onkeydown={(e) => e.key === "Enter" && onActivate(p)}
    >
      <FileIcon name={base(p)} />
      <span class="nm">{base(p)}</span>
      {#if letter}<span class="st {letter}">{letter}</span>{/if}
      <button
        class="x"
        class:dirty={dirty.has(p)}
        aria-label="Close {base(p)}"
        onclick={(e) => {
          e.stopPropagation();
          onClose(p);
        }}
        ondblclick={(e) => e.stopPropagation()}
      >
        <span class="dot"></span><span class="cross">×</span>
      </button>
    </div>
  {/each}
</div>

<style>
  .tabs { display: flex; border-bottom: 1px solid var(--border); background: var(--sidebar); flex: none; height: 32px; overflow-x: auto; }
  .tabs:empty { display: none; }
  .tab { display: flex; align-items: center; gap: 6px; padding: 0 6px 0 12px; border-right: 1px solid var(--border); cursor: default; color: var(--muted); font-size: 12px; white-space: nowrap; }
  .tab.on { background: var(--window); color: var(--text); }
  .tab.preview .nm { font-style: italic; }
  .tab.conflict .nm { color: var(--orange); }
  .x { width: 16px; height: 16px; border: 0; background: none; padding: 0; border-radius: 4px; color: var(--faint); display: grid; place-items: center; cursor: pointer; font-size: 13px; line-height: 1; }
  .x:hover { background: var(--card-hover); color: var(--text); }
  .dot { display: none; width: 7px; height: 7px; border-radius: 50%; background: var(--text); }
  .x.dirty .dot { display: block; }
  .x.dirty .cross { display: none; }
  .x.dirty:hover .dot { display: none; }
  .x.dirty:hover .cross { display: block; }
</style>
