<script lang="ts">
  import { untrack } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import FetchBanner from "../remote/FetchBanner.svelte";
  import OpErrorAction from "../remote/OpErrorAction.svelte";
  import { remoteOps } from "../remote/remoteOps.svelte";
  import { repoStates } from "../stores/repoStates.svelte";
  import Header from "./Header.svelte";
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
  <div class="panel">
    <StatsRow {repoId} />
    <PullRequests {repoId} />
    <div class="cols">
      <div class="stack">
        <Remotes />
        <Stashes {repoId} />
      </div>
      <!-- Right column: Task 6 adds Repository settings and Remove here. -->
      <div class="stack" data-slot="repo-right"></div>
    </div>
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
  .stack { display: flex; flex-direction: column; gap: 16px; }
</style>
