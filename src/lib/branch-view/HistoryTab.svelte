<script lang="ts">
  import type { Snippet } from "svelte";
  import VirtualList from "../diff/VirtualList.svelte";
  import ResizeHandle from "../layout/ResizeHandle.svelte";
  import type { RepoId } from "../generated/RepoId";
  import { branchView, loadMoreHistory, selectCommit } from "../stores/branchView.svelte";
  import CommitDetails from "./CommitDetails.svelte";
  import CommitRow from "./CommitRow.svelte";
  import { flattenHistory, groupTitle } from "./history";
  import { clampHistoryListWidth, DEFAULT_HISTORY_LIST_WIDTH, historyListWidth } from "./historyWidth.svelte";

  const ROW_HEIGHT = 30;

  let {
    notPulledAction,
    commitCheck,
    prSeparator,
  }: {
    repoId: RepoId;
    notPulledAction?: Snippet;
    commitCheck?: Snippet<[string]>;
    prSeparator?: Snippet;
  } = $props();

  const items = $derived(flattenHistory(branchView.history, !!prSeparator));
  const nowSec = () => Math.floor(Date.now() / 1000);
  // One minute timer for every row: relative times keep up while the tab stays open.
  let tick = $state(nowSec());
  $effect(() => {
    const t = setInterval(() => (tick = nowSec()), 60_000);
    return () => clearInterval(t);
  });
  const now = $derived.by(() => {
    void branchView.history;
    return Math.max(tick, nowSec());
  });
  const open = $derived(branchView.selectedCommit !== null);

  // Commit list width: in-memory, shared across repos/branches. `live` is set only while dragging.
  let el = $state<HTMLElement | null>(null);
  let containerWidth = $state(0);
  let live = $state<number | null>(null);
  let resizing = $state(false);
  // Observe the element itself: it also resizes on sidebar drags, not only on window resizes.
  $effect(() => {
    if (!el) return;
    const node = el;
    const measure = () => (containerWidth = node.clientWidth);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(node);
    return () => ro.disconnect();
  });
  // Display-time clamp only: a smaller window never overwrites the stored width.
  const listWidth = $derived(clampHistoryListWidth(live ?? historyListWidth.value, containerWidth));
  const clampLive = (px: number) => clampHistoryListWidth(px, el?.clientWidth ?? 0);
  function endResize(px: number, changed: boolean) {
    // A click without movement must not store the (possibly window-clamped) display width.
    if (changed) historyListWidth.value = px;
    live = null;
  }
</script>


<div
  class="history"
  class:open
  class:resizing
  bind:this={el}
  style:grid-template-columns={open ? `${listWidth}px 1fr` : null}
  data-testid="history-body"
>
  <div class="commits">
    {#if items.length === 0 && !branchView.loadingHistory}
      <div class="empty">No commits</div>
    {/if}
    <VirtualList count={items.length} rowHeight={ROW_HEIGHT} onEnd={() => void loadMoreHistory()}>
      {#snippet row(i)}
        {@const it = items[i]}
        {#if it?.type === "header"}
          <div class="hg">
            <span class="hg-t" data-testid="group-title">{groupTitle(it.kind)} · <b>{it.total}</b></span>
            {#if it.kind === "notPulled"}{@render notPulledAction?.()}{/if}
          </div>
        {:else if it?.type === "pr"}
          <div class="pr">{@render prSeparator?.()}</div>
        {:else if it?.type === "commit"}
          <CommitRow
            commit={it.commit}
            incoming={it.kind === "notPulled"}
            selected={branchView.selectedCommit === it.commit.sha}
            compact={open}
            {now}
            check={commitCheck}
            onSelect={() => selectCommit(it.commit.sha)}
          />
        {/if}
      {/snippet}
    </VirtualList>
    {#if open}
      <ResizeHandle
        label="Resize commit list"
        width={listWidth}
        clamp={clampLive}
        bind:resizing
        onmove={(px) => (live = px)}
        onend={endResize}
        onreset={() => (historyListWidth.value = DEFAULT_HISTORY_LIST_WIDTH)}
      />
    {/if}
  </div>
  {#if open}
    <CommitDetails />
  {/if}
</div>

<style>
  .history { display: grid; grid-template-columns: 1fr; height: 100%; min-height: 0; }
  .history.resizing { cursor: col-resize; user-select: none; }
  .commits { position: relative; min-height: 0; min-width: 0; border-right: 0; }
  .open .commits { border-right: 1px solid var(--border, #ddd); }
  .hg { display: flex; align-items: center; gap: 8px; height: 100%; box-sizing: border-box; padding: 0 8px; color: var(--muted, #777); font-size: 11px; text-transform: uppercase; letter-spacing: 0.08em; font-weight: 600; }
  .hg-t { flex: 1; }
  .hg b { color: var(--text, inherit); }
  .pr { height: 100%; display: flex; align-items: center; }
  .empty { padding: 16px; color: var(--muted, #777); font-size: 12px; }
</style>
