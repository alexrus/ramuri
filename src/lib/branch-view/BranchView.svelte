<script lang="ts">
  import type { Snippet } from "svelte";
  import { untrack } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import { selection } from "../stores/selection.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import { branchView, closeBranch, openBranch, retry, setTab } from "../stores/branchView.svelte";
  import { isCheckedOut, headerTitle } from "./logic";
  import ChangesTab from "./ChangesTab.svelte";
  import HistoryTab from "./HistoryTab.svelte";
  import WorktreeHeader from "./WorktreeHeader.svelte";

  let {
    repoId,
    name,
    headerActions,
    notPulledAction,
    commitCheck,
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
    prSeparator?: Snippet;
  } = $props();

  $effect(() => {
    const id = repoId;
    const n = name;
    untrack(() => openBranch(id, n));
    return () => closeBranch();
  });

  const data = $derived(snapshots.get(repoId)?.data ?? null);
  const repo = $derived(selection.repos.find((r) => r.id === repoId) ?? null);
  // A linked worktree is titled under its parent repo.
  const parentName = $derived(
    repo?.parent == null ? null : (selection.repos.find((r) => r.id === repo.parent)?.name ?? null),
  );
  const isWorktree = $derived(repo !== null && repo.parent !== null);
  const repoName = $derived(parentName ?? repo?.name ?? "");
  const checkedOut = $derived(data ? isCheckedOut(data, name) : false);
  const tab = $derived(checkedOut ? branchView.tab : "history");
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
    {#if checkedOut}
      <div class="tabs" role="tablist">
        <button role="tab" aria-selected={tab === "changes"} class:on={tab === "changes"} onclick={() => setTab("changes")}>
          Changes · {data?.worktree.changedPaths ?? 0}
        </button>
        <button role="tab" aria-selected={tab === "history"} class:on={tab === "history"} onclick={() => setTab("history")}>
          History
        </button>
      </div>
    {/if}
    <div class="actions">
      {@render headerActions?.()}
      {#if repo && isWorktree}<WorktreeHeader {repo} changes={data?.worktree.changedPaths ?? 0} part="menu" />{/if}
    </div>
  </header>
  {#if tab === "changes" ? branchView.filesError : branchView.historyError}
    <div class="error" role="alert">
      <span>{tab === "changes" ? branchView.filesError : branchView.historyError}</span>
      <button onclick={retry}>Retry</button>
    </div>
  {/if}
  <div class="body">
    {#if tab === "changes"}
      <ChangesTab {repoId} {changesBanner} {commitAreaOverride} {conflictRowActions} {conflictDiff} />
    {:else}
      <HistoryTab {repoId} {name} {notPulledAction} {commitCheck} {prSeparator} />
    {/if}
  </div>
</section>

<style>
  .branch-view { display: flex; flex-direction: column; height: 100%; min-width: 0; }
  header { display: flex; flex-wrap: wrap; align-items: center; gap: 12px; row-gap: 6px; padding: 8px 12px; border-bottom: 1px solid var(--border, #ddd); }
  h2 { margin: 0; font-size: 13px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  header > h2, .titles { flex: 1 1 180px; min-width: 180px; }
  .titles { display: flex; flex-direction: column; gap: 2px; }
  .tabs { display: inline-flex; flex: none; border: 1px solid var(--border, #ddd); border-radius: 6px; overflow: hidden; }
  .tabs button { flex: none; white-space: nowrap; border: 0; background: transparent; padding: 3px 10px; font-size: 12px; cursor: pointer; color: inherit; }
  .tabs button.on { background: var(--selected, rgba(128, 128, 128, 0.2)); font-weight: 600; }
  .actions { margin-left: auto; flex: none; display: flex; align-items: center; gap: 6px; }
  .error { display: flex; gap: 8px; align-items: center; padding: 6px 12px; font-size: 12px; color: var(--danger, #c0392b); }
  .body { flex: 1; min-height: 0; overflow: auto; }
</style>
