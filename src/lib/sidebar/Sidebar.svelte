<script lang="ts">
  import { onMount } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import type { AddResult } from "../generated/AddResult";
  import EmptyState from "./EmptyState.svelte";
  import DropOverlay from "./DropOverlay.svelte";
  import AddedNotice from "./AddedNotice.svelte";
  import { activity } from "../stores/activity.svelte";
  import { runningTerminals } from "../stores/terminals.svelte";
  import { runningContainerLabels } from "../stores/containers.svelte";
  import { patchSettings, settings } from "../stores/settings.svelte";
  import { openSettings, select, selection } from "../stores/selection.svelte";
  import { activateRepo, deactivateRepo, on, pickAndAddRepos } from "../ipc";
  import type { RepoId } from "../generated/RepoId";
  import type { RepoInfo } from "../generated/RepoInfo";
  import { childrenOf } from "../stores/worktrees";
  import { insertAt, normalizeOrder, orderedSections, reorder } from "./order";
  import { hideMarker, indexAt, showMarker } from "./dropMarker";
  import { dragReorder } from "./dragReorder";
  import RepoCard from "./RepoCard.svelte";
  import InactiveCard from "./InactiveCard.svelte";
  import DeactivateDialog from "./DeactivateDialog.svelte";

  const order = $derived(settings.value?.ui.repoOrder ?? []);
  const sections = $derived(orderedSections(selection.repos, order, (id) => activity.get(id)));
  const activeIds = $derived(sections.active.map((r) => r.id));
  const collapsed = $derived(settings.value?.ui.inactiveCollapsed ?? true);
  const style = $derived(settings.value?.sidebarStyle ?? "list");

  let pending = $state<{ repo: RepoInfo; processes: string[] } | null>(null);

  function deactivate(repo: RepoInfo) {
    const ids = [repo.id, ...childrenOf(selection.repos, repo.id).map((c) => c.id)];
    const processes = [
      ...ids.flatMap((id) => runningTerminals(id)).map((t) => t.foreground?.label ?? t.shellName),
      ...runningContainerLabels(repo.id),
    ];
    if (processes.length === 0) {
      void deactivateRepo(repo.id);
      return;
    }
    pending = { repo, processes };
  }

  async function confirmDeactivate() {
    const p = pending;
    if (!p) return;
    await deactivateRepo(p.repo.id);
    pending = null;
  }

  const inactiveIds = $derived(sections.inactive.map((r) => r.id));

  function dropIn(section: RepoId[]) {
    return (moved: RepoId, k: number) => {
      const full = normalizeOrder(order, selection.repos);
      void patchSettings({ ui: { repoOrder: reorder(full, section, moved, k) } });
    };
  }

  let dropCount = $state<number | null>(null);
  let notice = $state<AddResult | null>(null);
  let wrapEl = $state<HTMLElement | null>(null);
  let activeEl = $state<HTMLElement | null>(null);
  // Position in the active section chosen by the last file drop; consumed by the next `repos-added`.
  let pendingK: number | null = null;

  const activeRows = () => Array.from(activeEl?.querySelectorAll<HTMLElement>("[data-repo-id]") ?? []);

  // Tauri types drag positions as PhysicalPosition, but wry's WKWebView (macOS) reports them in
  // points, i.e. CSS px. Only Windows (WebView2) reports real physical pixels.
  const dragScale = () => (/Windows/.test(navigator.userAgent) ? window.devicePixelRatio : 1);

  /**
   * Insertion index in the active list for a Tauri drag position, or null when the cursor is outside
   * the sidebar or the active list is empty. Anywhere in the sidebar counts: above the list is 0,
   * below it is after the last active repo.
   */
  function kAt(pos: { x: number; y: number }): number | null {
    if (!wrapEl || !activeEl) return null;
    const rows = activeRows();
    if (rows.length === 0) return null;
    const x = pos.x / dragScale();
    const y = pos.y / dragScale();
    const r = wrapEl.getBoundingClientRect();
    if (x < r.left || x > r.right || y < r.top || y > r.bottom) return null;
    return indexAt(rows, y);
  }

  function track(pos: { x: number; y: number }) {
    if (!activeEl) return;
    const k = kAt(pos);
    if (k === null) hideMarker(activeEl);
    else showMarker(activeEl, activeRows(), k);
  }

  function endDrag() {
    if (activeEl) hideMarker(activeEl);
    dropCount = null;
  }

  // The single owner of "select the first added repo" (the drop itself is handled in windows.rs).
  function onAdded(r: AddResult) {
    const k = pendingK;
    pendingK = null;
    if (k !== null && r.added.length > 0) {
      const ids = r.added.map((a) => a.id);
      const full = normalizeOrder(order, selection.repos);
      void patchSettings({ ui: { repoOrder: insertAt(full, activeIds, ids, k) } });
    }
    if (r.added.length > 0) void select({ kind: "repo", repoId: r.added[0].id });
    notice = r.skipped.length > 0 ? r : null;
  }

  onMount(() => {
    let dead = false;
    const offs: (() => void)[] = [];
    const keep = (p: Promise<() => void>) =>
      void p.then((off) => (dead ? off() : offs.push(off))).catch((e) => console.error("listen failed", e));
    keep(on("repos-added", onAdded));
    keep(
      getCurrentWebview().onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === "enter") {
          dropCount = p.paths.length;
          pendingK = null;
          track(p.position);
        } else if (p.type === "over") track(p.position);
        else if (p.type === "drop") {
          pendingK = kAt(p.position);
          endDrag();
        } else {
          pendingK = null;
          endDrag();
        }
      }),
    );
    return () => {
      dead = true;
      offs.forEach((off) => off());
    };
  });

  const selectRepo = (repoId: RepoId) => void select({ kind: "repo", repoId });
</script>

<div class="sb-wrap" bind:this={wrapEl}>
{#if dropCount !== null}<DropOverlay count={dropCount} />{/if}
<div class="sidebar" data-sidebar-style={style}>
  <div class="section-h">
    Active repositories
    <button
      class="icon-btn"
      data-no-drag
      aria-label="Add repository"
      title="Add repository (or drop folders here)"
      onclick={() => void pickAndAddRepos()}
      ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14" /><path d="M5 12h14" /></svg></button
    >
    <button
      class="icon-btn"
      data-no-drag
      aria-label="Settings"
      title="Settings (⌘,)"
      onclick={() => void openSettings()}
      ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" /></svg></button
    >
  </div>
  {#if notice}
    <AddedNotice added={notice.added.length} skipped={notice.skipped} onDismiss={() => (notice = null)} />
  {/if}
  {#if selection.loaded && !selection.repos.some((r) => r.parent === null)}<EmptyState />{/if}
  <div class="active" bind:this={activeEl} use:dragReorder={{ ids: () => activeIds, onDrop: dropIn(activeIds) }}>
    {#each sections.active as r (r.id)}
      <RepoCard repo={r} onDeactivate={() => deactivate(r)} />
    {/each}
  </div>
  {#if sections.inactive.length > 0}
    <div class="spacer"></div>
    <InactiveCard
      repos={sections.inactive}
      {collapsed}
      onToggle={() => void patchSettings({ ui: { inactiveCollapsed: !collapsed } })}
      onActivate={(id) => void activateRepo(id)}
      onSelect={selectRepo}
      onDrop={dropIn(inactiveIds)}
    />
  {/if}
</div>
</div>

{#if pending}
  <DeactivateDialog
    repoName={pending.repo.name}
    processes={pending.processes}
    onCancel={() => (pending = null)}
    onConfirm={confirmDeactivate}
  />
{/if}

<style>
  .sb-wrap {
    position: relative;
    height: 100%;
  }
  .section-h {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 4px 0 8px;
    font-size: 11px;
    color: var(--faint);
    font-weight: 700;
  }
  .icon-btn {
    border: 0;
    background: transparent;
    color: var(--muted);
    padding: 3px;
    border-radius: 5px;
    cursor: pointer;
    display: inline-flex;
  }
  /* auto margin takes the free space, so + and the gear sit together on the right */
  .section-h .icon-btn:first-of-type {
    margin-left: auto;
  }
  .icon-btn:hover {
    background: var(--sidebar-hover);
    color: var(--text);
  }
  .i {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
  }
  .sidebar {
    height: 100%;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 8px;
    box-sizing: border-box;
    background: var(--sidebar);
  }
  /* When the column overflows, children keep their height and the sidebar scrolls; otherwise a
     child with `overflow: hidden` (the inactive card) is squashed out of reach. */
  .sidebar > :global(*) {
    flex-shrink: 0;
  }
  .active {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .sidebar[data-sidebar-style="list"] .active {
    gap: 6px;
  }
  /* Native source-list rows: no chrome, translucent hover, solid accent selection pill. */
  .sidebar :global(.row) {
    min-height: 26px;
    border-radius: 6px;
  }
  .sidebar :global(.row:hover) {
    background: var(--sidebar-hover);
  }
  .sidebar :global(.row.selected),
  .sidebar :global(.row.selected:hover) {
    background: var(--sidebar-sel);
    border-color: transparent;
    box-shadow: none;
    color: #fff;
  }
  /* Every descendant of the pill goes white, above any scoped `.row.x .lbl` colour. */
  .sidebar[data-sidebar-style] :global(.row.selected) :global(*) {
    color: #fff;
  }
  .sidebar :global(.row.selected .badge) {
    background: rgba(255, 255, 255, 0.2);
    border-color: transparent;
  }
  .sidebar :global(.row.selected .tag:not(.tag-done)) {
    background: rgba(255, 255, 255, 0.2);
  }
  .sidebar :global(.row.selected .tag.tag-wait) {
    background: var(--orange);
  }
  .sidebar :global(.row.selected .ci.yellow) {
    background: #fff;
  }
  .spacer {
    flex: 1;
    min-height: 8px;
  }
</style>
