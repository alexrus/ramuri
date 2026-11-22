<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { selection } from "../stores/selection.svelte";
  import type { InProgressRow } from "./inProgress";
  import BranchRow from "./BranchRow.svelte";
  import FolderRow from "./FolderRow.svelte";

  let {
    repoId,
    total,
    rows,
    hiddenCount,
    grouping,
    ahead,
    onToggleGrouping,
    onToggleFolder,
    onSelectBranch,
    onOpenBranch,
    onBranchMenu,
    onPush,
    onPull,
    pullDisabled = null,
    onMore,
  }: {
    repoId: RepoId;
    total: number;
    rows: InProgressRow[];
    hiddenCount: number;
    grouping: boolean;
    ahead: (name: string) => { ahead: number; behind: number };
    onToggleGrouping: () => void;
    onToggleFolder: (prefix: string) => void;
    onSelectBranch: (name: string) => void;
    onOpenBranch?: (name: string) => void;
    onBranchMenu?: (name: string, e: MouseEvent) => void;
    onPush?: (name: string) => void;
    onPull?: (name: string) => void;
    pullDisabled?: string | null;
    onMore: () => void;
  } = $props();

  const selectedName = $derived(
    selection.value.kind === "branch" && selection.value.repoId === repoId ? selection.value.name : null,
  );
</script>

<div class="sub-h">
  <span>In progress &middot; {total}</span>
  <button
    class="icon-btn"
    class:on={grouping}
    data-no-drag
    aria-pressed={grouping}
    aria-label="Group by prefix"
    title="Group by prefix"
    onclick={onToggleGrouping}
  >
    <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
      ><path d="M21 12h-8" /><path d="M21 6H8" /><path d="M21 18h-8" /><path d="M3 6v4c0 1.1.9 2 2 2h3" /><path d="M3 10v6c0 1.1.9 2 2 2h3" /></svg
    >
  </button>
</div>
<div class="list">
  {#each rows as row (row.kind === "folder" ? `f:${row.prefix}` : `b:${row.branch.name}`)}
    {#if row.kind === "folder"}
      <FolderRow
        prefix={row.prefix}
        count={row.count}
        collapsed={row.collapsed}
        worst={row.worst}
        onToggle={() => onToggleFolder(row.prefix)}
      />
    {:else}
      {@const c = ahead(row.branch.name)}
      <BranchRow
        label={row.label}
        title={row.branch.name}
        indent={row.indent ? 2 : 1}
        selected={selectedName === row.branch.name}
        ahead={c.ahead}
        behind={c.behind}
        checks={row.checks}
        onSelect={() => onSelectBranch(row.branch.name)}
        onOpen={() => onOpenBranch?.(row.branch.name)}
        onContextMenu={(e) => onBranchMenu?.(row.branch.name, e)}
        onPush={onPush && (() => onPush(row.branch.name))}
        onPull={onPull && (() => onPull(row.branch.name))}
        {pullDisabled}
      />
    {/if}
  {/each}
  {#if hiddenCount > 0}
    <button class="more" data-no-drag onclick={onMore}>Show {hiddenCount} more</button>
  {/if}
</div>

<style>
  .sub-h {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 8px 2px;
    font-size: 10.5px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    font-weight: 600;
  }
  .icon-btn {
    all: unset;
    box-sizing: border-box;
    color: var(--muted);
    padding: 3px;
    border-radius: 5px;
    cursor: pointer;
    display: inline-flex;
  }
  .icon-btn:hover {
    background: var(--card-hover);
    color: var(--text);
  }
  .icon-btn.on {
    background: var(--blue-bg);
    color: var(--blue);
  }
  .i {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .more {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    padding: 4px 8px 4px 22px;
    font-size: 12px;
    color: var(--muted);
    cursor: pointer;
  }
  .more:hover {
    color: var(--text);
  }
</style>
