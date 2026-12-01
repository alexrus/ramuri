<script lang="ts">
  import { setTreeOption, tree, type TreeOptions } from "../stores/tree.svelte";

  const scopes: { value: TreeOptions["scope"]; label: string }[] = [
    { value: "all", label: "All branches" },
    { value: "local", label: "Local" },
    { value: "this", label: "This branch" },
  ];
  const o = $derived(tree.options);
</script>

<div class="toolbar" data-testid="tree-toolbar">
  <div class="seg" role="group" aria-label="Branches shown">
    {#each scopes as s (s.value)}
      <button class:on={o.scope === s.value} aria-pressed={o.scope === s.value} onclick={() => setTreeOption("scope", s.value)}>
        {s.label}
      </button>
    {/each}
  </div>
  <button class="toggle" class:on={o.remotes} aria-pressed={o.remotes} onclick={() => setTreeOption("remotes", !o.remotes)}>
    Remotes
  </button>
  <button class="toggle" class:on={o.tags} aria-pressed={o.tags} onclick={() => setTreeOption("tags", !o.tags)}>Tags</button>
  {#if tree.localBranches.length > 0}
    <div class="focus" role="group" aria-label="Focus">
      <span class="lbl">Focus:</span>
      {#each tree.localBranches as b (b)}
        <button
          class="chip"
          class:on={o.focus === b}
          aria-pressed={o.focus === b}
          title={b}
          onclick={() => setTreeOption("focus", o.focus === b ? null : b)}>{b}</button
        >
      {/each}
    </div>
  {/if}
</div>

<style>
  .toolbar { display: flex; align-items: center; gap: 8px; padding: 6px 12px; border-bottom: 1px solid var(--border, #ddd); flex: none; min-width: 0; font-size: 12px; color: var(--muted); }
  .seg { display: inline-flex; flex: none; border: 1px solid var(--border); border-radius: 7px; overflow: hidden; }
  .seg button { border: 0; background: transparent; color: var(--muted); padding: 3px 9px; font: inherit; white-space: nowrap; cursor: pointer; }
  .seg button.on { background: var(--blue); color: #fff; }
  .toggle, .chip { flex: none; display: inline-flex; align-items: center; height: 20px; padding: 0 8px; border-radius: 10px; border: 1px solid var(--border); background: var(--card); color: var(--muted); font: inherit; font-size: 11.5px; white-space: nowrap; cursor: pointer; }
  .toggle.on { color: var(--blue); border-color: var(--blue); background: var(--blue-bg); }
  .focus { display: flex; align-items: center; gap: 6px; min-width: 0; overflow-x: auto; scrollbar-width: none; }
  /* WebKit without `scrollbar-width` support would otherwise draw the global thin scrollbar here. */
  .focus::-webkit-scrollbar { display: none; }
  .lbl { flex: none; }
  .chip { max-width: 180px; overflow: hidden; text-overflow: ellipsis; color: var(--text); font-weight: 600; }
  .chip.on { outline: 2px solid var(--blue); outline-offset: -1px; }
</style>
