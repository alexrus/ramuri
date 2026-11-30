<script lang="ts">
  import type { Snippet } from "svelte";
  import VirtualList from "../diff/VirtualList.svelte";
  import ResizableSplit from "../layout/ResizableSplit.svelte";
  import { MIN_DETAILS_WIDTH, treeDetailsWidth, treeListWidth } from "../layout/listWidth.svelte";
  import type { RepoId } from "../generated/RepoId";
  import CommitDetails from "../branch-view/CommitDetails.svelte";
  import CommitDiff from "../branch-view/CommitDiff.svelte";
  import { loadMoreTree, refreshTree, retryTree, tree, treeCommits } from "../stores/tree.svelte";
  import { laneCount } from "./lanes";
  import TreeRow, { LANE_WIDTH, ROW_HEIGHT } from "./TreeRow.svelte";
  import TreeToolbar from "./TreeToolbar.svelte";

  let {
    repoId,
    name,
    commitCheck,
    prFor,
    onRange,
  }: {
    repoId: RepoId;
    name: string;
    commitCheck?: Snippet<[string]>;
    prFor?: (branch: string) => number | null;
    onRange?: (start: number, end: number) => void;
  } = $props();

  const nowSec = () => Math.floor(Date.now() / 1000);
  // One minute timer for every row: relative times keep up while the tab stays open.
  let tick = $state(nowSec());
  $effect(() => {
    const t = setInterval(() => (tick = nowSec()), 60_000);
    return () => clearInterval(t);
  });
  const now = $derived.by(() => {
    void tree.rows;
    return Math.max(tick, nowSec());
  });

  const rows = $derived(tree.rows);
  const graphWidth = $derived(laneCount(rows) * LANE_WIDTH + LANE_WIDTH);
  const open = $derived(treeCommits.selectedCommit !== null);
  // Graph column keeps room for its header label.
  const columns = $derived(
    open
      ? `${Math.max(graphWidth, 56)}px minmax(0, 1fr) 84px 84px`
      : `${Math.max(graphWidth, 56)}px minmax(0, 1fr) 140px 84px 84px`,
  );
  const busy = $derived(tree.loading || tree.pageLoading);
  // the "Loading…" row sits after the last commit
  const count = $derived(rows.length + (busy && tree.error === null ? 1 : 0));
  const empty = $derived(rows.length === 0 && !busy && tree.error === null);
</script>

<div class="tree" data-testid="tree-tab" data-repo={repoId} data-branch={name}>
  <TreeToolbar />
  {#if tree.error !== null}
    <div class="error" role="alert">
      <span>{tree.error}</span>
      <button onclick={retryTree}>Retry</button>
    </div>
  {/if}
  <div class="body">
    <ResizableSplit
      width={treeListWidth}
      label="Resize commit graph"
      {open}
      detailMin={treeDetailsWidth.min + MIN_DETAILS_WIDTH}
      testid="tree-body"
    >
      {#snippet list()}
        <div class="commits" class:open>
          <div class="head" data-testid="tree-header" style:grid-template-columns={columns}>
            <span class="g">Graph</span>
            <span>Description</span>
            {#if !open}<span>Author</span>{/if}
            <span>Date</span>
            <span>Commit</span>
          </div>
          {#if tree.stale}
            <div class="stale" data-testid="tree-stale">
              <span>Graph changed</span>
              <span class="sep">·</span>
              <button onclick={refreshTree}>Refresh</button>
            </div>
          {/if}
          {#if empty}
            <div class="empty">No commits yet</div>
          {:else}
            <div class="list">
              <VirtualList
                {count}
                rowHeight={ROW_HEIGHT}
                scrollToIndex={tree.scrollTarget}
                {onRange}
                onEnd={() => void loadMoreTree()}
              >
                {#snippet row(i)}
                  {@const r = rows[i]}
                  {#if r}
                    <TreeRow
                      row={r}
                      commit={tree.commits.get(r.sha)}
                      pills={tree.pills.get(r.sha)}
                      unpushed={tree.unpushed.has(r.sha)}
                      selected={treeCommits.selectedCommit === r.sha}
                      dimmed={tree.focusSet !== null && !tree.focusSet.has(r.sha)}
                      compact={open}
                      {graphWidth}
                      {columns}
                      {now}
                      check={commitCheck}
                      {prFor}
                      onSelect={() => void treeCommits.select(r.sha)}
                    />
                  {:else}
                    <div class="loading">Loading…</div>
                  {/if}
                {/snippet}
              </VirtualList>
            </div>
          {/if}
        </div>
      {/snippet}
      {#snippet detail()}
        <ResizableSplit width={treeDetailsWidth} label="Resize commit details" testid="tree-detail-body">
          {#snippet list()}
            <CommitDetails inspector={treeCommits} />
          {/snippet}
          {#snippet detail()}
            <CommitDiff inspector={treeCommits} />
          {/snippet}
        </ResizableSplit>
      {/snippet}
    </ResizableSplit>
  </div>
</div>

<style>
  .tree { display: flex; flex-direction: column; height: 100%; min-height: 0; min-width: 0; }
  .body { flex: 1; min-height: 0; }
  .commits { display: flex; flex-direction: column; min-height: 0; min-width: 0; border-right: 0; }
  .commits.open { border-right: 1px solid var(--border, #ddd); }
  .head { display: grid; column-gap: 8px; flex: none; padding: 4px 12px 4px 0; font-size: 10.5px; text-transform: uppercase; letter-spacing: 0.07em; color: var(--faint); font-weight: 600; border-bottom: 1px solid var(--border); white-space: nowrap; overflow: hidden; }
  .head .g { padding-left: 8px; }
  .list { flex: 1; min-height: 0; }
  .stale { display: flex; gap: 6px; align-items: center; flex: none; padding: 3px 12px; font-size: 11.5px; color: var(--muted, #777); border-bottom: 1px solid var(--border); }
  .stale button { padding: 0; border: 0; background: none; color: var(--blue); font: inherit; cursor: pointer; }
  .stale button:hover { text-decoration: underline; }
  .loading, .empty { padding: 0 12px; color: var(--muted, #777); font-size: 12px; }
  .loading { display: flex; align-items: center; height: 100%; }
  .empty { padding: 16px; }
  .error { display: flex; gap: 8px; align-items: center; padding: 6px 12px; font-size: 12px; color: var(--danger, #c0392b); flex: none; }
</style>
