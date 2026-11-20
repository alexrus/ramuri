<script lang="ts">
  import { onMount } from "svelte";
  import EmptyDetail from "./lib/EmptyDetail.svelte";
  import FatalError from "./lib/FatalError.svelte";
  import Sidebar from "./lib/sidebar/Sidebar.svelte";
  import TwoPane from "./lib/layout/TwoPane.svelte";
  import { getFatal, on } from "./lib/ipc";
  import { initSettings, settings } from "./lib/stores/settings.svelte";
  import { initSnapshots, snapshots } from "./lib/stores/snapshots.svelte";
  import { initSelection, selection } from "./lib/stores/selection.svelte";
  import { initActivity } from "./lib/stores/activity.svelte";
  import { initRepoStates } from "./lib/stores/repoStates.svelte";
  import { initJobs } from "./lib/stores/jobs.svelte";
  import { initTerminals } from "./lib/stores/terminals.svelte";
  import { newBranch } from "./lib/sidebar/newBranchState.svelte";
  import { isNewBranchShortcut, isTypingElsewhere, newBranchShortcutTarget } from "./lib/sidebar/switchFlow";

  let fatal = $state<string | null>(null);

  function onKeydown(e: KeyboardEvent) {
    if (!isNewBranchShortcut(e)) return;
    if (isTypingElsewhere(document.activeElement)) return;
    const sel = selection.value;
    const t = newBranchShortcutTarget(sel, sel.kind === "none" ? null : snapshots.get(sel.repoId)?.data);
    if (!t) return;
    e.preventDefault();
    newBranch.open(t.repoId, t.from);
  }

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

<svelte:window onkeydown={onKeydown} />

{#if fatal}
  <FatalError message={fatal} />
{:else}
  <TwoPane>
    {#snippet sidebar()}<Sidebar />{/snippet}
    {#snippet detail()}{#if selection.repos.length === 0}<EmptyDetail />{/if}{/snippet}
  </TwoPane>
{/if}
