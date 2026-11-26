<script lang="ts">
  import type { Snippet } from "svelte";
  import { onMount } from "svelte";
  import DiffViewer from "../diff/DiffViewer.svelte";
  import ResizableSplit from "../layout/ResizableSplit.svelte";
  import { changesListWidth } from "../layout/listWidth.svelte";
  import type { RepoId } from "../generated/RepoId";
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import { settings } from "../stores/settings.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import {
    branchView,
    discardFile,
    refreshGenerators,
    retryDiff,
    selectFile,
    showFullDiff,
    stageAll,
    stageGroup,
    toggleFile,
    toggleGroup,
    unstageAll,
  } from "../stores/branchView.svelte";
  import { clampMenu, splitLists, viewSettings, type Side } from "./changes";
  import CommitArea from "./CommitArea.svelte";
  import DiscardDialog from "./DiscardDialog.svelte";
  import FileList from "./FileList.svelte";

  let {
    repoId,
    changesBanner,
    commitAreaOverride,
    conflictRowActions,
    conflictDiff,
  }: {
    repoId: RepoId;
    changesBanner?: Snippet;
    commitAreaOverride?: Snippet;
    conflictRowActions?: Snippet<[WorktreeFile]>;
    conflictDiff?: Snippet<[WorktreeFile]>;
  } = $props();

  onMount(() => void refreshGenerators());

  const data = $derived(snapshots.get(repoId)?.data ?? null);
  const vs = $derived(viewSettings(settings.value));
  const lists = $derived(splitLists(branchView.files ?? []));
  const order = $derived<Side[]>(vs.stagedPosition === "above" ? ["staged", "changes"] : ["changes", "staged"]);
  const selectedConflict = $derived(
    branchView.files?.find((f) => f.path === branchView.selectedFile?.path && f.conflicted) ?? null,
  );
  const inOperation = $derived((data?.operation?.kind ?? "none") !== "none");

  let menu = $state<{ x: number; y: number; file: WorktreeFile; side: Side } | null>(null);
  let menuEl = $state<HTMLElement | null>(null);
  let menuPos = $state<{ x: number; y: number } | null>(null);
  // Measure the open menu and pull it back inside the window.
  $effect(() => {
    if (!menu || !menuEl) {
      menuPos = null;
      return;
    }
    const r = menuEl.getBoundingClientRect();
    menuPos = clampMenu(menu.x, menu.y, r.width, r.height, window.innerWidth, window.innerHeight);
  });
  let discarding = $state<{ file: WorktreeFile; side: Side } | null>(null);
</script>

<svelte:window
  onpointerdown={() => (menu = null)}
  onkeydown={(e) => e.key === "Escape" && (menu = null)}
/>

<ResizableSplit width={changesListWidth} label="Resize file list" testid="changes-body">
  {#snippet list()}
    <div class="left">
      {@render changesBanner?.()}
      {#if branchView.actionError}
        <div class="action-error" data-testid="action-error">{branchView.actionError}</div>
      {/if}
      <div class="lists">
        {#each order as side (side)}
          <FileList
            {side}
            files={side === "changes" ? lists.changes : lists.staged}
            groupNames={vs.groupNames}
            threshold={vs.threshold}
            toggled={branchView.toggledGroups}
            selected={branchView.selectedFile}
            onToggleGroup={toggleGroup}
            onCheckGroup={(fs) => void stageGroup(fs, side)}
            onSelect={(f) => selectFile(f.path, side)}
            onCheck={(f) => void toggleFile(f, side)}
            onMenu={(e, f) => (menu = { x: e.clientX, y: e.clientY, file: f, side })}
            onAll={() => void (side === "changes" ? stageAll() : unstageAll())}
            {conflictRowActions}
          />
        {/each}
      </div>
      {#if inOperation && commitAreaOverride}
        {@render commitAreaOverride()}
      {:else}
        <CommitArea {data} stagedCount={lists.staged.length} />
      {/if}
    </div>
  {/snippet}
  {#snippet detail()}
    <div class="diff">
      {#if branchView.diffError}
        <div class="action-error" data-testid="diff-error">
          {branchView.diffError}
          <button class="retry" onclick={retryDiff}>Retry</button>
        </div>
      {/if}
      {#if conflictDiff && selectedConflict}
        {@render conflictDiff(selectedConflict)}
      {:else}
        <DiffViewer diff={branchView.diff} loading={branchView.loadingDiff} onShowFull={showFullDiff} />
      {/if}
    </div>
  {/snippet}
</ResizableSplit>

{#if menu}
  <div
    class="ctx"
    role="menu"
    tabindex="-1"
    bind:this={menuEl}
    style="left:{menuPos?.x ?? menu.x}px;top:{menuPos?.y ?? menu.y}px"
    onpointerdown={(e) => e.stopPropagation()}
  >
    <div class="title">{menu.file.path}</div>
    {#if !menu.file.conflicted}
      <button
        class="it"
        role="menuitem"
        onclick={() => {
          if (menu) discarding = { file: menu.file, side: menu.side };
          menu = null;
        }}>Discard changes…</button
      >
    {:else}
      <div class="it muted">Conflicted files can't be discarded</div>
    {/if}
  </div>
{/if}

{#if discarding}
  <DiscardDialog
    file={discarding.file}
    side={discarding.side}
    onCancel={() => (discarding = null)}
    onConfirm={() => {
      const d = discarding;
      discarding = null;
      if (d) void discardFile(d.file, d.side);
    }}
  />
{/if}

<style>
  .left { display: flex; flex-direction: column; min-height: 0; min-width: 0; border-right: 1px solid var(--border, #ddd); }
  .lists { flex: 1; min-height: 0; overflow: auto; }
  .diff { min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .action-error { padding: 4px 10px; font-size: 11.5px; color: var(--red, #c0392b); white-space: pre-wrap; }
  .retry { margin-left: 6px; font: inherit; font-size: 11.5px; padding: 1px 8px; border-radius: 5px; border: 1px solid var(--border-strong, #ccc); background: var(--card, transparent); color: var(--text, inherit); cursor: pointer; }
  .ctx {
    position: fixed;
    z-index: 90;
    min-width: 200px;
    background: var(--window, #fff);
    color: var(--text, inherit);
    border: 1px solid var(--border, #ddd);
    border-radius: 8px;
    box-shadow: var(--shadow, 0 4px 16px rgba(0, 0, 0, 0.2));
    padding: 4px;
    font-size: 12px;
  }
  .title { padding: 4px 8px; color: var(--muted, #888); font-size: 11px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 280px; }
  .it { display: block; width: 100%; text-align: left; border: 0; background: transparent; color: var(--red, #c0392b); font: inherit; padding: 4px 8px; border-radius: 5px; cursor: pointer; }
  .it:hover { background: var(--card-hover, rgba(128, 128, 128, 0.1)); }
  .it.muted { color: var(--muted, #888); cursor: default; }
</style>
