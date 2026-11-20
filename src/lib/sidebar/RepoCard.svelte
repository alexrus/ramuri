<script lang="ts">
  import type { RepoInfo } from "../generated/RepoInfo";
  import { features } from "../features";
  import { branchGitHub } from "../stores/github.svelte";
  import { patchRepoState, repoStates } from "../stores/repoStates.svelte";
  import { select, selection } from "../stores/selection.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import { terminalsFor } from "../stores/terminals.svelte";
  import { allBranchesCount, inProgressRows } from "./inProgress";
  import { cardRows } from "./cardRows";
  import CardHeader from "./CardHeader.svelte";
  import BranchRow from "./BranchRow.svelte";
  import TerminalRow from "./TerminalRow.svelte";
  import InProgress from "./InProgress.svelte";

  let { repo, onDeactivate }: { repo: RepoInfo; onDeactivate: () => void } = $props();

  // "Show N more" is per card and in-memory only.
  let expanded = $state(false);

  const rs = $derived(repoStates.get(repo.id) ?? { cardCollapsed: false, grouping: false, collapsedFolders: [] as string[] });
  const data = $derived(snapshots.get(repo.id)?.data ?? null);
  const rows = $derived(data ? cardRows(data) : null);
  const terminals = $derived(terminalsFor(repo.id));
  const progress = $derived(
    data
      ? inProgressRows(
          data,
          {
            grouping: rs.grouping,
            collapsedFolders: rs.collapsedFolders,
            branch: (name) => branchGitHub(repo.id, name),
            expanded,
          },
          8,
        )
      : null,
  );
  const sel = $derived(selection.value);
  const selectedBranch = $derived(sel.kind === "branch" && sel.repoId === repo.id ? sel.name : null);
  const selectedTerminal = $derived(sel.kind === "terminal" && sel.repoId === repo.id ? sel.terminalId : null);
  const counts = (name: string) => {
    const u = data?.localBranches.find((b) => b.name === name)?.upstream;
    return { ahead: u?.ahead ?? 0, behind: u?.behind ?? 0 };
  };

  const selectBranch = (name: string) => void select({ kind: "branch", repoId: repo.id, name });
  const toggleFolder = (prefix: string) => {
    const cur = rs.collapsedFolders;
    const next = cur.includes(prefix) ? cur.filter((p) => p !== prefix) : [...cur, prefix];
    void patchRepoState(repo.id, { collapsedFolders: next });
  };
</script>

<div class="card" class:collapsed={rs.cardCollapsed} data-repo-id={repo.id}>
  <CardHeader
    name={repo.name}
    collapsed={rs.cardCollapsed}
    selected={sel.kind === "repo" && sel.repoId === repo.id}
    onToggleCollapsed={() => void patchRepoState(repo.id, { cardCollapsed: !rs.cardCollapsed })}
    onSelect={() => void select({ kind: "repo", repoId: repo.id })}
    {onDeactivate}
  />
  {#if rows}
    {#if rows.base && !rs.cardCollapsed}
      <BranchRow
        variant="base"
        label={rows.base.name}
        title={rows.base.name}
        iconTone="passed"
        badges={["base"]}
        ahead={rows.base.ahead}
        behind={rows.base.behind}
        selected={selectedBranch === rows.base.name}
        onSelect={() => selectBranch(rows.base!.name)}
      />
    {/if}
    <BranchRow
      variant="active"
      label={rows.active.label}
      title={rows.active.title}
      badges={rows.active.badges}
      added={rows.active.added}
      removed={rows.active.removed}
      ahead={rows.active.ahead}
      behind={rows.active.behind}
      checks={branchGitHub(repo.id, rows.active.selectName)?.checks ?? "none"}
      selected={selectedBranch === rows.active.selectName}
      onSelect={() => selectBranch(rows.active.selectName)}
    />
    {#if !rs.cardCollapsed}
      {#each terminals as t (t.id)}
        <TerminalRow
          terminal={t}
          selected={selectedTerminal === t.id}
          onSelect={() => void select({ kind: "terminal", repoId: repo.id, terminalId: t.id })}
        />
      {/each}
      {#if progress && progress.total > 0}
        <InProgress
          repoId={repo.id}
          total={progress.total}
          rows={progress.rows}
          hiddenCount={progress.hiddenCount}
          grouping={rs.grouping}
          ahead={counts}
          onToggleGrouping={() => void patchRepoState(repo.id, { grouping: !rs.grouping })}
          onToggleFolder={toggleFolder}
          onSelectBranch={selectBranch}
          onMore={() => (expanded = true)}
        />
      {/if}
      {#if data}
        {@const clickable = features.allBranchesModal}
        <div
          class="row allb"
          class:clickable
          class:selected={sel.kind === "allBranches" && sel.repoId === repo.id}
          role="button"
          tabindex={clickable ? 0 : -1}
          onclick={() => clickable && void select({ kind: "allBranches", repoId: repo.id })}
          onkeydown={(e) => clickable && e.key === "Enter" && void select({ kind: "allBranches", repoId: repo.id })}
        >
          <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
            ><circle cx="6" cy="6" r="2.5" /><circle cx="6" cy="18" r="2.5" /><circle cx="18" cy="8" r="2.5" /><path d="M6 8.5v7" /><path d="M18 10.5c0 4-12 2-12 5" /></svg
          >
          <span class="lbl">All branches</span>
          <span class="meta">{allBranchesCount(data)}</span>
        </div>
      {/if}
    {/if}
  {/if}
</div>

<style>
  .card {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 9px;
    padding: 6px 6px 8px;
    cursor: grab;
    user-select: none;
    color: var(--text);
    font-size: 13px;
  }
  .allb {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 8px;
    min-height: 28px;
    box-sizing: border-box;
    color: var(--muted);
    border-top: 1px solid var(--border);
    margin-top: 6px;
    border-radius: 0 0 6px 6px;
  }
  .allb.clickable {
    cursor: pointer;
  }
  .allb.clickable:hover {
    background: var(--card-hover);
  }
  .allb.selected {
    background: var(--selected);
  }
  .lbl {
    flex: 1;
  }
  .meta {
    font-size: 12px;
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
</style>
