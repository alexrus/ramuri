<script lang="ts">
  import { untrack } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import FetchBanner from "../remote/FetchBanner.svelte";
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
</script>

<section class="main">
  <Header {repoId} />
  <FetchBanner {repoId} lastFetch={repoStates.get(repoId)?.lastFetch} />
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
  .panel { flex: 1; min-height: 0; overflow: auto; padding: 18px 20px 28px; }
  .cols { display: grid; grid-template-columns: 1fr 320px; gap: 16px; align-items: start; }
  .stack { display: flex; flex-direction: column; gap: 16px; }
</style>
