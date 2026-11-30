<script lang="ts">
  import type { Snippet } from "svelte";
  import { onDestroy, untrack } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import { selection } from "../stores/selection.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import { branchView, closeBranch, openBranch, resetTab, retry, setTab } from "../stores/branchView.svelte";
  import { features } from "../features";
  import { isCheckedOut, headerTitle } from "./logic";
  import ChangesTab from "./ChangesTab.svelte";
  import HistoryTab from "./HistoryTab.svelte";
  import TreeTab from "../tree/TreeTab.svelte";
  import WorktreeHeader from "./WorktreeHeader.svelte";

  let {
    repoId,
    name,
    headerActions,
    notPulledAction,
    commitCheck,
    prFor,
    onRange,
    prSeparator,
    changesBanner,
    commitAreaOverride,
    conflictRowActions,
    conflictDiff,
  }: {
    repoId: RepoId;
    name: string;
    headerActions?: Snippet;
    notPulledAction?: Snippet;
    changesBanner?: Snippet;
    commitAreaOverride?: Snippet;
    conflictRowActions?: Snippet<[WorktreeFile]>;
    conflictDiff?: Snippet<[WorktreeFile]>;
    commitCheck?: Snippet<[string]>;
    prFor?: (branch: string) => number | null;
    onRange?: (start: number, end: number) => void;
    prSeparator?: Snippet;
  } = $props();

  $effect(() => {
    const id = repoId;
    const n = name;
    untrack(() => openBranch(id, n));
    return () => closeBranch();
  });

  onDestroy(() => resetTab());

  const data = $derived(snapshots.get(repoId)?.data ?? null);
  const repo = $derived(selection.repos.find((r) => r.id === repoId) ?? null);
  // A linked worktree is titled under its parent repo.
  const parentName = $derived(
    repo?.parent == null ? null : (selection.repos.find((r) => r.id === repo.parent)?.name ?? null),
  );
  const isWorktree = $derived(repo !== null && repo.parent !== null);
  const repoName = $derived(parentName ?? repo?.name ?? "");
  const checkedOut = $derived(data ? isCheckedOut(data, name) : false);
  const tab = $derived(branchView.tab === "tree" || checkedOut ? branchView.tab : "history");
  const title = $derived(headerTitle(repoName, data, name));
</script>

<section class="branch-view">
  <header>
    {#if repo && isWorktree}
      <div class="titles">
        <h2 title={title}>{title}</h2>
        <WorktreeHeader {repo} changes={data?.worktree.changedPaths ?? 0} part="path" />
      </div>
    {:else}
      <h2 title={title}>{title}</h2>
    {/if}
    {#if checkedOut || features.tree}
      <div class="tabs" role="tablist">
        {#if checkedOut}
          <button role="tab" aria-selected={tab === "changes"} class:on={tab === "changes"} onclick={() => setTab("changes")}>
            Changes · {data?.worktree.changedPaths ?? 0}
          </button>
        {/if}
        <button role="tab" aria-selected={tab === "history"} class:on={tab === "history"} onclick={() => setTab("history")}>
          History
        </button>
        {#if features.tree}
          <button role="tab" aria-selected={tab === "tree"} class:on={tab === "tree"} onclick={() => setTab("tree")}>
            Tree
          </button>
        {/if}
      </div>
    {/if}
    <div class="actions">
      {@render headerActions?.()}
      {#if repo && isWorktree}<WorktreeHeader {repo} changes={data?.worktree.changedPaths ?? 0} part="menu" />{/if}
    </div>
  </header>
  {#if tab !== "tree" && (tab === "changes" ? branchView.filesError : branchView.historyError)}
    <div class="error" role="alert">
      <span>{tab === "changes" ? branchView.filesError : branchView.historyError}</span>
      <button onclick={retry}>Retry</button>
    </div>
  {/if}
  <div class="body">
    {#if tab === "changes"}
      <ChangesTab {repoId} {changesBanner} {commitAreaOverride} {conflictRowActions} {conflictDiff} />
    {:else if tab === "tree"}
      <TreeTab {repoId} {name} {commitCheck} {prFor} {onRange} />
    {:else}
      <HistoryTab {repoId} {name} {notPulledAction} {commitCheck} {prSeparator} />
    {/if}
  </div>
</section>

<style>
  .branch-view { display: flex; flex-direction: column; height: 100%; min-width: 0; container-type: inline-size; }
  /* Three columns: title pinned left, tabs centered, actions pinned right (even when tabs are absent). */
  header { display: grid; grid-template-columns: minmax(0, 1fr) auto minmax(max-content, 1fr); align-items: center; gap: 12px; padding: 8px 12px; border-bottom: 1px solid var(--border, #ddd); }
  h2 { margin: 0; font-size: 13px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  header > h2, .titles { grid-column: 1; min-width: 0; }
  .titles { display: flex; flex-direction: column; gap: 2px; }
  .tabs { grid-column: 2; display: inline-flex; flex: none; border: 1px solid var(--border, #ddd); border-radius: 6px; overflow: hidden; }
  .tabs button { flex: none; white-space: nowrap; border: 0; background: transparent; padding: 3px 10px; font-size: 12px; cursor: pointer; color: inherit; }
  .tabs button.on { background: var(--selected, rgba(128, 128, 128, 0.2)); font-weight: 600; }
  .actions { grid-column: 3; justify-self: end; display: flex; align-items: center; gap: 6px; }
  /* Narrow pane: three rows — title (left), tabs (centered), actions (centered, may wrap further). */
  @container (max-width: 560px) {
    header { grid-template-columns: minmax(0, 1fr); row-gap: 6px; }
    header > h2, .titles { grid-column: 1; }
    .tabs { grid-column: 1; justify-self: center; }
    .actions { grid-column: 1; justify-self: center; flex-wrap: wrap; justify-content: center; }
  }
  .error { display: flex; gap: 8px; align-items: center; padding: 6px 12px; font-size: 12px; color: var(--danger, #c0392b); }
  .body { flex: 1; min-height: 0; overflow: auto; }
</style>
