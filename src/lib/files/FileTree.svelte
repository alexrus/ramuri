<script lang="ts">
  import FileIcon from "./FileIcon.svelte";
  import type { TreeNode } from "./logic";

  let {
    nodes,
    expanded,
    expandAll,
    active,
    onToggle,
    onOpen,
    onPin,
  }: {
    nodes: TreeNode[];
    expanded: Set<string>;
    expandAll: boolean;
    active: string | null;
    onToggle(path: string): void;
    onOpen(path: string): void;
    onPin(path: string): void;
  } = $props();
</script>

{#snippet rows(list: TreeNode[], depth: number)}
  {#each list as n (n.path)}
    {@const open = n.dir && (expandAll || expanded.has(n.path))}
    <div
      class="trow"
      class:sel={!n.dir && n.path === active}
      style:padding-left="{6 + depth * 14}px"
      role="treeitem"
      tabindex="-1"
      aria-selected={!n.dir && n.path === active}
      aria-expanded={n.dir ? open : undefined}
      title={n.path}
      onclick={() => (n.dir ? onToggle(n.path) : onOpen(n.path))}
      ondblclick={() => !n.dir && onPin(n.path)}
      onkeydown={(e) => e.key === "Enter" && (n.dir ? onToggle(n.path) : onPin(n.path))}
    >
      <span class="chev">{n.dir ? (open ? "▾" : "▸") : ""}</span>
      <FileIcon name={n.name} dir={n.dir} {open} />
      <span class="name" class:gone={n.letter === "D"}>{n.name}</span>
      {#if n.letter}<span class="st {n.letter}">{n.letter}</span>
      {:else if n.dir && n.changed}<span class="dirdot"></span>{/if}
    </div>
    {#if open}{@render rows(n.children, depth + 1)}{/if}
  {/each}
{/snippet}

<div class="tree" role="tree">{@render rows(nodes, 0)}</div>

<style>
  .tree { flex: 1; overflow: auto; padding: 4px 0; }
  .trow { display: flex; align-items: center; gap: 5px; height: 23px; padding-right: 10px; cursor: default; white-space: nowrap; font-size: 12.5px; }
  .trow:hover { background: var(--card-hover); }
  .trow.sel { background: var(--selected); }
  .chev { width: 12px; color: var(--faint); font-size: 9px; text-align: center; flex: none; }
  .name { overflow: hidden; text-overflow: ellipsis; }
  .name.gone { text-decoration: line-through; color: var(--muted); }
  .st { margin-left: auto; }
  .dirdot { margin-left: auto; width: 6px; height: 6px; border-radius: 50%; background: var(--yellow); flex: none; }
</style>
