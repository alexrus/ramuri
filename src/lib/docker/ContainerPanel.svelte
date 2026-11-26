<script lang="ts">
  import type { ContainerKey } from "../generated/ContainerKey";
  import type { RepoId } from "../generated/RepoId";
  import { selection } from "../stores/selection.svelte";

  /** Placeholder until the real container panel lands; the parent re-creates it when the key changes. */
  let { repoId, key }: { repoId: RepoId; key: ContainerKey } = $props();

  const repo = $derived(selection.repos.find((r) => r.id === repoId));
</script>

<div class="crumb">{repo?.name ?? ""} / {key.project} / {key.service}{key.number > 1 ? ` #${key.number}` : ""}</div>

<style>
  .crumb {
    padding: 12px 16px;
    color: var(--muted);
    font-size: 12px;
  }
</style>
