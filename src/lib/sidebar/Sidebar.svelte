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
  import { select, selection } from "../stores/selection.svelte";
  import { activateRepo, deactivateRepo, on, pickAndAddRepos } from "../ipc";
  import type { RepoId } from "../generated/RepoId";
  import type { RepoInfo } from "../generated/RepoInfo";
  import { childrenOf } from "../stores/worktrees";
  import { normalizeOrder, orderedSections, reorder } from "./order";
  import { dragReorder } from "./dragReorder";
  import RepoCard from "./RepoCard.svelte";
  import InactiveCard from "./InactiveCard.svelte";
  import DeactivateDialog from "./DeactivateDialog.svelte";

  const order = $derived(settings.value?.ui.repoOrder ?? []);
  const sections = $derived(orderedSections(selection.repos, order, (id) => activity.get(id)));
  const activeIds = $derived(sections.active.map((r) => r.id));
  const collapsed = $derived(settings.value?.ui.inactiveCollapsed ?? true);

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

  function confirmDeactivate() {
    const p = pending;
    pending = null;
    if (p) void deactivateRepo(p.repo.id);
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

  // The single owner of "select the first added repo" (the drop itself is handled in windows.rs).
  function onAdded(r: AddResult) {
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
        if (p.type === "enter") dropCount = p.paths.length;
        else if (p.type === "leave" || p.type === "drop") dropCount = null;
      }),
    );
    return () => {
      dead = true;
      offs.forEach((off) => off());
    };
  });

  const selectRepo = (repoId: RepoId) => void select({ kind: "repo", repoId });
</script>

<div class="sb-wrap">
{#if dropCount !== null}<DropOverlay count={dropCount} />{/if}
<div class="sidebar">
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
  </div>
  {#if notice}
    <AddedNotice added={notice.added.length} skipped={notice.skipped} onDismiss={() => (notice = null)} />
  {/if}
  {#if selection.loaded && !selection.repos.some((r) => r.parent === null)}<EmptyState />{/if}
  <div class="active" use:dragReorder={{ ids: () => activeIds, onDrop: dropIn(activeIds) }}>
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
    padding: 6px 4px 0;
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    font-weight: 600;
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
  .icon-btn:hover {
    background: var(--card-hover);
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
  .spacer {
    flex: 1;
    min-height: 8px;
  }
</style>
