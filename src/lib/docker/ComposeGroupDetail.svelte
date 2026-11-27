<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { groupBy } from "../stores/containers.svelte";
  import ComposeGroupPanel from "./ComposeGroupPanel.svelte";
  import NotCreatedGroupPanel from "./NotCreatedGroupPanel.svelte";

  /** Picks the panel for a compose project: a group that never ran, or a real one. */
  let { repoId, project }: { repoId: RepoId; project: string } = $props();
</script>

{#if groupBy(repoId, project)?.notCreated}
  <NotCreatedGroupPanel {repoId} {project} />
{:else}
  <ComposeGroupPanel {repoId} {project} />
{/if}
