<script lang="ts">
  import type { Snippet } from "svelte";
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import type { FileGroupView, Selected, Side } from "./changes";
  import FileRow from "./FileRow.svelte";

  let {
    group,
    side,
    selected,
    onToggle,
    onSelect,
    onCheck,
    onMenu,
    conflictRowActions,
  }: {
    group: FileGroupView;
    side: Side;
    selected: Selected | null;
    onToggle: () => void;
    onSelect: (f: WorktreeFile) => void;
    onCheck: (f: WorktreeFile) => void;
    onMenu: (e: MouseEvent, f: WorktreeFile) => void;
    conflictRowActions?: Snippet<[WorktreeFile]>;
  } = $props();
</script>

<div class="group">
  <button class="gh" aria-expanded={!group.collapsed} onclick={onToggle}>
    <span class="chev" class:shut={group.collapsed}>▾</span>
    {group.name} · {group.files.length}
  </button>
  {#if !group.collapsed}
    {#each group.files as f (f.path)}
      <FileRow
        file={f}
        {side}
        selected={selected?.side === side && selected.path === f.path}
        onSelect={() => onSelect(f)}
        onCheck={() => onCheck(f)}
        onMenu={(e) => onMenu(e, f)}
        {conflictRowActions}
      />
    {/each}
  {/if}
</div>

<style>
  .gh {
    display: flex;
    align-items: center;
    gap: 4px;
    width: 100%;
    border: 0;
    background: transparent;
    color: var(--muted, #888);
    font: inherit;
    font-size: 11px;
    font-weight: 600;
    padding: 3px 10px;
    text-align: left;
    cursor: pointer;
  }
  .chev { display: inline-block; transition: transform 0.1s; }
  .chev.shut { transform: rotate(-90deg); }
</style>
