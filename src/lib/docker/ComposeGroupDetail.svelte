<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { groupBy } from "../stores/containers.svelte";
  import { dropActionLog, groupScope } from "./dockerOps.svelte";
  import ComposeGroupPanel from "./ComposeGroupPanel.svelte";
  import NotCreatedGroupPanel from "./NotCreatedGroupPanel.svelte";

  /** Picks the panel for a compose project: a group that never ran, or a real one. */
  let { repoId, project }: { repoId: RepoId; project: string } = $props();

  // Both panels share the scope's action output, so a run that flips the group keeps its strip;
  // it goes when this panel is left.
  $effect(() => {
    const scope = groupScope(repoId, project);
    return () => dropActionLog(scope);
  });
</script>

{#if groupBy(repoId, project)?.notCreated}
  <NotCreatedGroupPanel {repoId} {project} />
{:else}
  <ComposeGroupPanel {repoId} {project} />
{/if}
