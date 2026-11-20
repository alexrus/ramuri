<script lang="ts">
  import { onMount } from "svelte";
  import FatalError from "./lib/FatalError.svelte";
  import Sidebar from "./lib/sidebar/Sidebar.svelte";
  import TwoPane from "./lib/layout/TwoPane.svelte";
  import { getFatal, on } from "./lib/ipc";
  import { initSettings, settings } from "./lib/stores/settings.svelte";
  import { initSnapshots } from "./lib/stores/snapshots.svelte";
  import { initSelection } from "./lib/stores/selection.svelte";
  import { initActivity } from "./lib/stores/activity.svelte";
  import { initRepoStates } from "./lib/stores/repoStates.svelte";
  import { initJobs } from "./lib/stores/jobs.svelte";
  import { initTerminals } from "./lib/stores/terminals.svelte";

  let fatal = $state<string | null>(null);

  onMount(() => {
    void (async () => {
      await on("fatal-error", (e) => (fatal = e.message));
      fatal = (await getFatal()) ?? fatal;
      if (fatal) return;
      await initSettings();
      await initSnapshots();
      await initSelection(settings.value?.ui.lastSelection ?? null);
      await Promise.all([initActivity(), initRepoStates(), initJobs(), initTerminals()]);
    })();
  });
</script>

{#if fatal}
  <FatalError message={fatal} />
{:else}
  <TwoPane>
    {#snippet sidebar()}<Sidebar />{/snippet}
    {#snippet detail()}{/snippet}
  </TwoPane>
{/if}
