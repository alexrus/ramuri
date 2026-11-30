<script lang="ts">
  import type { Snippet } from "svelte";
  import VirtualList from "../diff/VirtualList.svelte";
  import ResizableSplit from "../layout/ResizableSplit.svelte";
  import { historyDetailsWidth, historyListWidth, MIN_DETAILS_WIDTH } from "../layout/listWidth.svelte";
  import type { RepoId } from "../generated/RepoId";
  import { branchView, historyCommits, loadMoreHistory, selectCommit } from "../stores/branchView.svelte";
  import CommitDetails from "./CommitDetails.svelte";
  import CommitDiff from "./CommitDiff.svelte";
  import CommitRow from "./CommitRow.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import { flattenHistory, groupTitle } from "./history";
  import { emptyHistoryNote } from "./logic";

  const ROW_HEIGHT = 30;

  let {
    repoId,
    name,
    notPulledAction,
    commitCheck,
    prSeparator,
  }: {
    repoId: RepoId;
    name?: string;
    notPulledAction?: Snippet;
    commitCheck?: Snippet<[string]>;
    prSeparator?: Snippet;
  } = $props();

  const items = $derived(flattenHistory(branchView.history, !!prSeparator));
  const note = $derived(
    name === undefined
      ? null
      : emptyHistoryNote(
          snapshots.get(repoId)?.data ?? null,
          name,
          branchView.history,
          branchView.loadingHistory,
          branchView.historyError,
        ),
  );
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
</script>


<ResizableSplit
  width={historyListWidth}
  label="Resize commit list"
  {open}
  detailMin={historyDetailsWidth.min + MIN_DETAILS_WIDTH}
  testid="history-body"
>
  {#snippet list()}
    <div class="commits" class:open>
      {#if items.length === 0 && !branchView.loadingHistory}
        {#if note}
          <div class="empty" data-testid="empty-history-note">
            {#if note.kind === "sameAsBase"}
              <code>{name}</code> is at the same commit as <code>{note.base}</code>. No commits of its own yet.
            {:else}
              All commits on <code>{name}</code> are already in <code>{note.base}</code>.
            {/if}
          </div>
        {:else}
          <div class="empty">No commits</div>
        {/if}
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
    </div>
  {/snippet}
  {#snippet detail()}
    <ResizableSplit width={historyDetailsWidth} label="Resize commit details" testid="history-detail-body">
      {#snippet list()}
        <CommitDetails inspector={historyCommits} />
      {/snippet}
      {#snippet detail()}
        <CommitDiff inspector={historyCommits} />
      {/snippet}
    </ResizableSplit>
  {/snippet}
</ResizableSplit>

<style>
  .commits { min-height: 0; min-width: 0; border-right: 0; }
  .commits.open { border-right: 1px solid var(--border, #ddd); }
  .hg { display: flex; align-items: center; gap: 8px; height: 100%; box-sizing: border-box; padding: 0 8px; color: var(--muted, #777); font-size: 11px; text-transform: uppercase; letter-spacing: 0.08em; font-weight: 600; }
  .hg-t { flex: 1; }
  .hg b { color: var(--text, inherit); }
  .pr { height: 100%; display: flex; align-items: center; }
  .empty { padding: 16px; color: var(--muted, #777); font-size: 12px; }
</style>
