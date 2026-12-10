<script lang="ts">
  import type { ChecksState } from "../generated/ChecksState";
  import type { RepoId } from "../generated/RepoId";
  import { selection } from "../stores/selection.svelte";
  import type { InProgressRow } from "./inProgress";
  import BranchRow from "./BranchRow.svelte";
  import FolderRow from "./FolderRow.svelte";
  import SectionHeader from "./SectionHeader.svelte";

  let {
    repoId,
    total,
    rows,
    hiddenCount,
    grouping,
    collapsed = false,
    worst = "none",
    ahead,
    onToggleGrouping,
    onToggleFolder,
    onSelectBranch,
    onOpenBranch,
    onBranchMenu,
    onMore,
    onToggleCollapsed = () => {},
  }: {
    repoId: RepoId;
    total: number;
    rows: InProgressRow[];
    hiddenCount: number;
    grouping: boolean;
    collapsed?: boolean;
    /** Worst checks over all in-progress branches; drives the collapsed dot. */
    worst?: ChecksState;
    ahead: (name: string) => { ahead: number; behind: number };
    onToggleGrouping: () => void;
    onToggleFolder: (prefix: string) => void;
    onSelectBranch: (name: string) => void;
    onOpenBranch?: (name: string) => void;
    onBranchMenu?: (name: string, e: MouseEvent) => void;
    onMore: () => void;
    onToggleCollapsed?: () => void;
  } = $props();

  const selectedName = $derived(
    selection.value.kind === "branch" && selection.value.repoId === repoId ? selection.value.name : null,
  );
</script>

<SectionHeader title="In progress" count={total} {collapsed} onToggle={onToggleCollapsed}>
  {#snippet indicator()}
    {#if worst === "failed" || worst === "running"}
      {@const label = worst === "failed" ? "A branch has failing checks" : "Checks running"}
      <span class="f-mark {worst}" role="img" aria-label={label} title={label}></span>
    {/if}
  {/snippet}
  {#snippet trailing()}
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
  {/snippet}
</SectionHeader>
{#if !collapsed}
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
      />
    {/if}
  {/each}
  {#if hiddenCount > 0}
    <button class="more" data-no-drag onclick={onMore}>Show {hiddenCount} more</button>
  {/if}
</div>
{/if}

<style>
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
    padding: 4px 8px 4px calc(22px + var(--card-inset, 0px));
    font-size: 12px;
    color: var(--muted);
    cursor: pointer;
  }
  .more:hover {
    color: var(--text);
  }
  .f-mark {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    display: inline-block;
  }
  .f-mark.failed {
    background: var(--red);
  }
  .f-mark.running {
    background: var(--yellow);
  }
</style>
