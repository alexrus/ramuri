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
  import RepoCard from "./RepoCard.svelte";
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
</style>
