<script lang="ts">
  import { untrack } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import FetchBanner from "../remote/FetchBanner.svelte";
  import OpErrorAction from "../remote/OpErrorAction.svelte";
  import { remoteOps } from "../remote/remoteOps.svelte";
  import { repoStates } from "../stores/repoStates.svelte";
  import { selection } from "../stores/selection.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import Header from "./Header.svelte";
  import RemoveSection from "./RemoveSection.svelte";
  import RepoDetailsError from "./RepoDetailsError.svelte";
  import RepoSettings from "./RepoSettings.svelte";
  import PullRequests from "./PullRequests.svelte";
  import Remotes from "./Remotes.svelte";
  import StatsRow from "./StatsRow.svelte";
  import Stashes from "./Stashes.svelte";
  import { repoDetails } from "./store.svelte";

  let { repoId }: { repoId: RepoId } = $props();

  // `show` on the repo already shown is a no-op; a changed id re-shows.
  $effect(() => {
    const id = repoId;
    untrack(() => repoDetails.show(id));
  });
  $effect(() => () => repoDetails.hide());

  // A failed manual fetch (panel scope); background failures use the banner.
  const fetchError = $derived(remoteOps.error("panel", repoId));
  const repo = $derived(selection.repos.find((r) => r.id === repoId));
  const snap = $derived(snapshots.get(repoId));
  const status = $derived(snap?.status);
  const folderMissing = $derived(status?.kind === "error" && status.errorKind === "folderMissing");
  const unreadable = $derived(status?.kind === "error" && !folderMissing);
  const loading = $derived(status?.kind === "firstLoad" && !snap?.data);
  const loadError = $derived(repoDetails.state.statsError ?? repoDetails.state.stashError);
  let details = $state(false);
  $effect(() => {
    void fetchError;
    details = false;
  });
</script>

<section class="main">
  <Header {repoId} />
  <FetchBanner {repoId} lastFetch={repoStates.get(repoId)?.lastFetch} />
  {#if fetchError}
    <div class="err" role="alert">
      <div class="row">
        <span class="msg">{fetchError.error.message}</span>
        <OpErrorAction scope="panel" {repoId} error={fetchError.error} onDetails={() => (details = !details)} />
        <button class="x" aria-label="Dismiss" onclick={() => remoteOps.dismiss("panel", repoId)}>×</button>
      </div>
      {#if details}<pre>{fetchError.error.stderr}</pre>{/if}
    </div>
  {/if}
  {#if repo && status}<RepoDetailsError {repo} {status} />{/if}
  <div class="panel">
    {#if folderMissing}
      <div class="cols one"><div class="stack"><RemoveSection {repoId} /></div></div>
    {:else if loading}
      <div class="skeletons" aria-busy="true">
        {#each ["Pull requests", "Remotes", "Stashes", "Repository settings"] as name (name)}
          <div class="sk-box" data-testid="section-skeleton" aria-label={name}><span class="sk"></span><span class="sk short"></span></div>
        {/each}
      </div>
    {:else}
      {#if loadError}<div class="muted-err" role="status">Couldn't load all details: {loadError}</div>{/if}
      <div class:dim={unreadable}>
        <StatsRow {repoId} />
        <PullRequests {repoId} />
      </div>
      <div class="cols">
        <div class="stack" class:dim={unreadable}>
          <Remotes />
          <Stashes {repoId} />
        </div>
        <div class="stack">
          <div class:dim={unreadable}><RepoSettings {repoId} /></div>
          <RemoveSection {repoId} />
        </div>
      </div>
    {/if}
  </div>
</section>

<style>
  .main { display: flex; flex-direction: column; min-height: 0; height: 100%; }
  .err { border-bottom: 1px solid var(--border); background: var(--diff-del); color: var(--red); padding: 6px 16px; font-size: 12.5px; }
  .row { display: flex; align-items: center; gap: 10px; }
  .msg { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  pre { margin: 6px 0 0; white-space: pre-wrap; font-family: ui-monospace, monospace; font-size: 11.5px; user-select: text; }
  .x { font: inherit; font-size: 15px; line-height: 1; border: none; background: none; color: var(--muted); cursor: pointer; padding: 0 4px; }
  .panel { flex: 1; min-height: 0; overflow: auto; padding: 18px 20px 28px; }
  .cols { display: grid; grid-template-columns: 1fr 320px; gap: 16px; align-items: start; }
  .cols.one { grid-template-columns: 320px; }
  .stack { display: flex; flex-direction: column; gap: 16px; }
  .dim { opacity: 0.55; }
  .muted-err { margin-bottom: 12px; font-size: 12px; color: var(--muted); }
  .skeletons { display: flex; flex-direction: column; gap: 16px; max-width: 640px; }
  .sk-box { background: var(--card); border: 1px solid var(--border); border-radius: 9px; padding: 14px; display: flex; flex-direction: column; gap: 8px; }
  .sk { height: 10px; width: 60%; border-radius: 5px; background: var(--badge); animation: pulse 1.4s ease-in-out infinite; }
  .sk.short { width: 35%; }
  @keyframes pulse { 50% { opacity: 0.45; } }
</style>
