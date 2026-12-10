<script lang="ts">
  import type { Snippet } from "svelte";
  import VirtualList from "../diff/VirtualList.svelte";
  import { treeDetailsWidth } from "../layout/listWidth.svelte";
  import type { RepoId } from "../generated/RepoId";
  import CommitDrawer from "../branch-view/CommitDrawer.svelte";
  import { commitKeydown, stepSha } from "../branch-view/commitKeys";
  import { settings } from "../stores/settings.svelte";
  import { loadMoreTree, refreshTree, retryTree, scrollToRow, tree, treeCommits } from "../stores/tree.svelte";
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
  // Graph column keeps room for its header label.
  const columns = $derived(`${Math.max(graphWidth, 56)}px minmax(0, 1fr) 140px 84px 84px`);
  const busy = $derived(tree.loading || tree.pageLoading);
  // the "Loading…" row sits after the last commit
  const count = $derived(rows.length + (busy && tree.error === null ? 1 : 0));
  const empty = $derived(rows.length === 0 && !busy && tree.error === null);

  const pos = $derived(settings.value?.detailsPosition ?? "right");
  const shas = $derived(rows.map((r) => r.sha));

  let root = $state<HTMLElement | null>(null);
  // Shown drawer size; in bottom mode the list keeps that much extra scroll room so rows can sit above it.
  let drawerPx = $state(0);
  const endInset = $derived(pos === "bottom" ? drawerPx : 0);

  // Rows are virtualized: focus left on one is lost when it scrolls out, and ↑ ↓ Esc stop working.
  const focusRoot = () => root?.focus({ preventScroll: true });
  function keySelect(sha: string) {
    scrollToRow(shas.indexOf(sha));
    focusRoot();
    void treeCommits.select(sha);
  }
  function rowSelect(sha: string) {
    focusRoot();
    void treeCommits.select(sha);
  }
  // Header ↑ / ↓: same path as the arrow keys.
  const prevSha = $derived(stepSha(shas, treeCommits.selectedCommit, -1));
  const nextSha = $derived(stepSha(shas, treeCommits.selectedCommit, 1));
  const step = (dir: -1 | 1) => {
    const sha = dir < 0 ? prevSha : nextSha;
    if (sha !== undefined) keySelect(sha);
  };
  function keyClose() {
    treeCommits.close();
    root?.focus();
  }

  // The drawer's × removes the focused button with the drawer: give focus back to the tab so ↓ works again.
  let focusInDrawer = false;
  const trackFocus = (e: FocusEvent) => {
    focusInDrawer = e.target instanceof Element && e.target.closest('[data-testid="commit-drawer"]') !== null;
  };
  $effect(() => {
    if (treeCommits.selectedCommit !== null || !focusInDrawer) return;
    focusInDrawer = false;
    const active = document.activeElement;
    if (active === null || active === document.body || root?.contains(active)) root?.focus();
  });
</script>

<!-- Focus target for list keys (↑ ↓ Esc); rows inside stay the interactive elements. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="tree"
  data-testid="tree-tab"
  data-repo={repoId}
  data-branch={name}
  tabindex="-1"
  bind:this={root}
  onfocusin={trackFocus}
  onkeydown={(e) => commitKeydown(e, shas, treeCommits.selectedCommit, keySelect, keyClose)}
>
  <TreeToolbar />
  {#if tree.error !== null}
    <div class="error" role="alert">
      <span>{tree.error}</span>
      <button onclick={retryTree}>Retry</button>
    </div>
  {/if}
  <!-- Hosts the list and the drawer; the drawer measures this element. -->
  <div class="body" data-testid="tree-body">
    <div class="commits">
      <div class="head" data-testid="tree-header" style:grid-template-columns={columns}>
        <span class="g">Graph</span>
        <span>Description</span>
        <span>Author</span>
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
            {endInset}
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
                  {graphWidth}
                  {columns}
                  {now}
                  check={commitCheck}
                  {prFor}
                  onSelect={() => rowSelect(r.sha)}
                />
              {:else}
                <div class="loading">Loading…</div>
              {/if}
            {/snippet}
          </VirtualList>
        </div>
      {/if}
    </div>
    <CommitDrawer
      inspector={treeCommits}
      position={pos}
      detailsWidth={treeDetailsWidth}
      onsize={(px) => (drawerPx = px)}
      onstep={step}
      hasPrev={prevSha !== undefined}
      hasNext={nextSha !== undefined}
      onclose={keyClose}
    />
  </div>
</div>

<style>
  .tree { display: flex; flex-direction: column; height: 100%; min-height: 0; min-width: 0; outline: none; }
  .body { position: relative; flex: 1; min-height: 0; min-width: 0; overflow: hidden; }
  .commits { display: flex; flex-direction: column; height: 100%; min-height: 0; min-width: 0; }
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
