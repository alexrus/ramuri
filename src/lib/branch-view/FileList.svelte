<script lang="ts">
  import type { Snippet } from "svelte";
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import { groupFiles, type Selected, type Side } from "./changes";
  import FileGroup from "./FileGroup.svelte";

  let {
    side,
    files,
    groupNames,
    threshold,
    toggled,
    selected,
    onToggleGroup,
    onCheckGroup,
    onSelect,
    onCheck,
    onMenu,
    onAll,
    conflictRowActions,
  }: {
    side: Side;
    files: WorktreeFile[];
    groupNames: string[];
    threshold: number;
    toggled: Map<string, boolean>;
    selected: Selected | null;
    onToggleGroup: (key: string, collapsedNow: boolean) => void;
    onCheckGroup: (files: WorktreeFile[]) => void;
    onSelect: (f: WorktreeFile) => void;
    onCheck: (f: WorktreeFile) => void;
    onMenu: (e: MouseEvent, f: WorktreeFile) => void;
    onAll: () => void;
    conflictRowActions?: Snippet<[WorktreeFile]>;
  } = $props();

  const groups = $derived(groupFiles(files, groupNames, threshold, toggled, side));
  const title = $derived(side === "changes" ? "Changes" : "Staged");
</script>

<div class="list" data-testid="list-{side}">
  <div class="lh">
    <span>{title} · {files.length}</span>
    {#if files.length > 0}
      <button class="all" onclick={onAll}>{side === "changes" ? "Stage all" : "Unstage all"}</button>
    {/if}
  </div>
  <div role="listbox" aria-label={title}>
    {#each groups as g (g.key)}
      <FileGroup
        group={g}
        {side}
        {selected}
        onToggle={() => onToggleGroup(g.key, g.collapsed)}
        {onCheckGroup}
        {onSelect}
        {onCheck}
        {onMenu}
        {conflictRowActions}
      />
    {/each}
  </div>
</div>

<style>
  .lh {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px 2px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.03em;
    color: var(--muted, #888);
  }
  .all {
    border: 0;
    background: transparent;
    color: var(--blue, #2b6cb0);
    font: inherit;
    text-transform: none;
    letter-spacing: 0;
    cursor: pointer;
    padding: 0;
  }
</style>
