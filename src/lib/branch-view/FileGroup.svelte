<script lang="ts">
  import type { Snippet } from "svelte";
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import type { FileGroupView, Selected, Side } from "./changes";
  import FileRow from "./FileRow.svelte";
  import GroupHeader from "./GroupHeader.svelte";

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
  <GroupHeader name={group.name} count={group.files.length} collapsed={group.collapsed} {onToggle} />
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

