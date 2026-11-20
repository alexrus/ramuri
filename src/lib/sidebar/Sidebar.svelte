<script lang="ts">
  import { activity } from "../stores/activity.svelte";
  import { runningTerminals } from "../stores/terminals.svelte";
  import { patchSettings, settings } from "../stores/settings.svelte";
  import { select, selection } from "../stores/selection.svelte";
  import { activateRepo, deactivateRepo } from "../ipc";
  import type { RepoId } from "../generated/RepoId";
  import type { RepoInfo } from "../generated/RepoInfo";
  import { normalizeOrder, orderedSections, reorder } from "./order";
  import { dragReorder } from "./dragReorder";
  import InactiveCard from "./InactiveCard.svelte";
  import DeactivateDialog from "./DeactivateDialog.svelte";

  const order = $derived(settings.value?.ui.repoOrder ?? []);
  const sections = $derived(orderedSections(selection.repos, order, (id) => activity.get(id)));
  const activeIds = $derived(sections.active.map((r) => r.id));
  const collapsed = $derived(settings.value?.ui.inactiveCollapsed ?? true);

  let pending = $state<{ repo: RepoInfo; processes: string[] } | null>(null);

  function deactivate(repo: RepoInfo) {
    const running = runningTerminals(repo.id);
    if (running.length === 0) {
      void deactivateRepo(repo.id);
      return;
    }
    pending = { repo, processes: running.map((t) => t.foreground?.label ?? t.shellName) };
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

  const selectRepo = (repoId: RepoId) => void select({ kind: "repo", repoId });
</script>

<div class="sidebar">
  <div class="active" use:dragReorder={{ ids: () => activeIds, onDrop: dropIn(activeIds) }}>
    {#each sections.active as r (r.id)}
      <!-- Task 8 replaces this inline row with RepoCard -->
      <div class="repo" data-repo-id={r.id}>
        <button class="name" onclick={() => selectRepo(r.id)}>{r.name}</button>
        <button class="btn sm" data-no-drag aria-label="Deactivate {r.name}" onclick={() => deactivate(r)}>
          Deactivate
        </button>
      </div>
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

{#if pending}
  <DeactivateDialog
    repoName={pending.repo.name}
    processes={pending.processes}
    onCancel={() => (pending = null)}
    onConfirm={confirmDeactivate}
  />
{/if}

<style>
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
  .repo {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 8px;
    cursor: grab;
    user-select: none;
  }
  .name {
    all: unset;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-weight: 600;
    cursor: pointer;
  }
  .btn {
    font: inherit;
    font-size: 11.5px;
    padding: 2px 8px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--card);
    color: var(--text);
    cursor: pointer;
  }
  .btn:hover {
    background: var(--card-hover);
  }
</style>
