<script lang="ts">
  import type { Snippet } from "svelte";
  import VirtualList from "../diff/VirtualList.svelte";
  import { historyDetailsWidth } from "../layout/listWidth.svelte";
  import type { RepoId } from "../generated/RepoId";
  import { branchView, historyCommits, loadMoreHistory, selectCommit } from "../stores/branchView.svelte";
  import CommitDrawer from "./CommitDrawer.svelte";
  import CommitRow from "./CommitRow.svelte";
  import { commitKeydown, stepSha } from "./commitKeys";
  import { settings } from "../stores/settings.svelte";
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
  const pos = $derived(settings.value?.detailsPosition ?? "right");
  // Commit shas in list order, for ArrowUp / ArrowDown.
  const shas = $derived(items.flatMap((it) => (it.type === "commit" ? [it.commit.sha] : [])));

  let root = $state<HTMLElement | null>(null);
  let scrollTarget = $state<number | null>(null);
  // Shown drawer size; in bottom mode the list keeps that much extra scroll room so rows can sit above it.
  let drawerPx = $state(0);
  const endInset = $derived(pos === "bottom" ? drawerPx : 0);

  // Rows are virtualized: focus left on one is lost when it scrolls out, and ↑ ↓ Esc stop working.
  const focusRoot = () => root?.focus({ preventScroll: true });
  function keySelect(sha: string) {
    // null first: the same index again still re-scrolls
    scrollTarget = null;
    scrollTarget = items.findIndex((it) => it.type === "commit" && it.commit.sha === sha);
    focusRoot();
    void selectCommit(sha);
  }
  function rowSelect(sha: string) {
    focusRoot();
    void selectCommit(sha);
  }
  // Header ↑ / ↓: same path as the arrow keys.
  const prevSha = $derived(stepSha(shas, branchView.selectedCommit, -1));
  const nextSha = $derived(stepSha(shas, branchView.selectedCommit, 1));
  const step = (dir: -1 | 1) => {
    const sha = dir < 0 ? prevSha : nextSha;
    if (sha !== undefined) keySelect(sha);
  };
  function keyClose() {
    historyCommits.close();
    root?.focus();
  }

  // The drawer's × removes the focused button with the drawer: give focus back to the tab so ↓ works again.
  let focusInDrawer = false;
  const trackFocus = (e: FocusEvent) => {
    focusInDrawer = e.target instanceof Element && e.target.closest('[data-testid="commit-drawer"]') !== null;
  };
  $effect(() => {
    if (branchView.selectedCommit !== null || !focusInDrawer) return;
    focusInDrawer = false;
    const active = document.activeElement;
    if (active === null || active === document.body || root?.contains(active)) root?.focus();
  });
</script>


<!-- Focus target for list keys (↑ ↓ Esc); rows inside stay the interactive elements. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="history"
  data-testid="history-tab"
  tabindex="-1"
  bind:this={root}
  onfocusin={trackFocus}
  onkeydown={(e) => commitKeydown(e, shas, branchView.selectedCommit, keySelect, keyClose)}
>
  <div class="body" data-testid="history-body">
    <div class="commits">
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
      <VirtualList
        count={items.length}
        rowHeight={ROW_HEIGHT}
        scrollToIndex={scrollTarget}
        {endInset}
        onEnd={() => void loadMoreHistory()}
      >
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
              {now}
              check={commitCheck}
              onSelect={() => rowSelect(it.commit.sha)}
            />
          {/if}
        {/snippet}
      </VirtualList>
    </div>
    <CommitDrawer
      inspector={historyCommits}
      position={pos}
      detailsWidth={historyDetailsWidth}
      onsize={(px) => (drawerPx = px)}
      onstep={step}
      hasPrev={prevSha !== undefined}
      hasNext={nextSha !== undefined}
      onclose={keyClose}
    />
  </div>
</div>

<style>
  .history { height: 100%; position: relative; outline: none; }
  /* Hosts the list and the drawer; the drawer measures this element. */
  .body { position: relative; height: 100%; min-height: 0; min-width: 0; overflow: hidden; }
  .commits { height: 100%; min-height: 0; min-width: 0; }
  .hg { display: flex; align-items: center; gap: 8px; height: 100%; box-sizing: border-box; padding: 0 8px; color: var(--muted, #777); font-size: 11px; text-transform: uppercase; letter-spacing: 0.08em; font-weight: 600; }
  .hg-t { flex: 1; }
  .hg b { color: var(--text, inherit); }
  .pr { height: 100%; display: flex; align-items: center; }
  .empty { padding: 16px; color: var(--muted, #777); font-size: 12px; }
</style>
