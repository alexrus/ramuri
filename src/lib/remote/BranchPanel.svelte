<script lang="ts">
  import BranchView from "../branch-view/BranchView.svelte";
  import { getOperationInfo, getRemoteNames } from "../ipc";
  import ConflictBanner from "../merge/ConflictBanner.svelte";
  import ConflictDiff from "../merge/ConflictDiff.svelte";
  import MergeCommitArea from "../merge/MergeCommitArea.svelte";
  import OpenInEditor from "../merge/OpenInEditor.svelte";
  import RebaseContinueArea from "../merge/RebaseContinueArea.svelte";
  import type { OperationInfo } from "../generated/OperationInfo";
  import type { RepoId } from "../generated/RepoId";
  import { repoStates } from "../stores/repoStates.svelte";
  import { onSnapshotsChanged, snapshots } from "../stores/snapshots.svelte";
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
  const opKind = $derived(data?.operation?.kind ?? "none");
  // Bumps on every applied snapshot, so the info reloads even when the version read is not tracked.
  let tick = $state(0);
  $effect(() => onSnapshotsChanged(() => tick++));
  let loaded = $state<{ repoId: RepoId; info: OperationInfo } | null>(null);
  let opGen = 0;
  // While an operation runs, reload its info on every new snapshot (a rebase can stop again).
  $effect(() => {
    const id = repoId;
    void tick;
    const mine = ++opGen;
    if (opKind === "none") {
      loaded = null;
      return;
    }
    getOperationInfo(id)
      .then((i) => {
        if (mine === opGen) loaded = { repoId: id, info: i };
      })
      .catch(() => {
        if (mine === opGen) loaded = null;
      });
  });
  const info = $derived(loaded && loaded.repoId === repoId && loaded.info.kind.kind === opKind ? loaded.info : null);
  const hasOverride = $derived(opKind === "merge" || opKind === "rebase");
  const pull = $derived(data ? remoteButtons(data, name, remotes).pull : null);
</script>

<div class="panel">
  <FetchBanner {repoId} {lastFetch} />
  <OpErrorLine scope="panel" {repoId} branch={name} />
  <div class="view">
    <BranchView {repoId} {name} commitAreaOverride={hasOverride ? commitArea : undefined}>
      {#snippet headerActions()}
        {#if data}<RemoteButtons {repoId} branch={name} {data} {remotes} />{/if}
      {/snippet}
      {#snippet changesBanner()}
        {#if info}<ConflictBanner {repoId} {info} active={name} />{/if}
      {/snippet}
      {#snippet conflictRowActions(file)}
        <OpenInEditor {repoId} path={file.path} />
      {/snippet}
      {#snippet conflictDiff(file)}
        <ConflictDiff {repoId} {file} />
      {/snippet}
      {#snippet notPulledAction()}
        <button class="btn sm" disabled={pull?.disabled ?? true} title={pull?.tooltip ?? undefined} onclick={() => remoteOps.pull(repoId, name, "panel")}>Pull</button>
      {/snippet}
    </BranchView>
  </div>
</div>

{#snippet commitArea()}
  {#if opKind === "merge"}
    <MergeCommitArea {repoId} {info} />
  {:else}
    <RebaseContinueArea {repoId} {info} />
  {/if}
{/snippet}

<style>
  .panel { display: flex; flex-direction: column; height: 100%; min-width: 0; }
  .view { flex: 1; min-height: 0; }
  .btn { font: inherit; font-size: 11.5px; padding: 2px 9px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
</style>
