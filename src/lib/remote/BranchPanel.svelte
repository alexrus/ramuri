<script lang="ts">
  import BranchView from "../branch-view/BranchView.svelte";
  import { getRemoteNames } from "../ipc";
  import type { RepoId } from "../generated/RepoId";
  import { repoStates } from "../stores/repoStates.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import { remoteButtons } from "./availability";
  import FetchBanner from "./FetchBanner.svelte";
  import OpErrorLine from "./OpErrorLine.svelte";
  import RemoteButtons from "./RemoteButtons.svelte";
  import { remoteOps } from "./remoteOps.svelte";

  let { repoId, name }: { repoId: RepoId; name: string } = $props();

  const data = $derived(snapshots.get(repoId)?.data ?? null);
  const lastFetch = $derived(repoStates.get(repoId)?.lastFetch);
  let remotes = $state<string[]>([]);
  $effect(() => {
    const id = repoId;
    remotes = [];
    getRemoteNames(id)
      .then((r) => {
        if (id === repoId) remotes = r;
      })
      .catch(() => {
        if (id === repoId) remotes = [];
      });
  });
  const pull = $derived(data ? remoteButtons(data, name, remotes).pull : null);
</script>

<div class="panel">
  <FetchBanner {repoId} {lastFetch} />
  <OpErrorLine scope="panel" {repoId} branch={name} />
  <div class="view">
    <BranchView {repoId} {name}>
      {#snippet headerActions()}
        {#if data}<RemoteButtons {repoId} branch={name} {data} {remotes} />{/if}
      {/snippet}
      {#snippet notPulledAction()}
        <button class="btn sm" disabled={pull?.disabled ?? true} title={pull?.tooltip ?? undefined} onclick={() => remoteOps.pull(repoId, name, "panel")}>Pull</button>
      {/snippet}
    </BranchView>
  </div>
</div>

<style>
  .panel { display: flex; flex-direction: column; height: 100%; min-width: 0; }
  .view { flex: 1; min-height: 0; }
  .btn { font: inherit; font-size: 11.5px; padding: 2px 9px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
</style>
