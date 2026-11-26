<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { selection } from "../stores/selection.svelte";

  /** Placeholder until the real compose group panel lands. */
  let { repoId, project }: { repoId: RepoId; project: string } = $props();

  const repo = $derived(selection.repos.find((r) => r.id === repoId));
</script>

<div class="crumb">{repo?.name ?? ""} / {project}</div>

<style>
  .crumb {
    padding: 12px 16px;
    color: var(--muted);
    font-size: 12px;
  }
</style>
