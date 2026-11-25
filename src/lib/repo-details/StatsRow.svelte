<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { snapshots } from "../stores/snapshots.svelte";
  import { formatSize } from "./logic";
  import { repoDetails } from "./store.svelte";

  let { repoId }: { repoId: RepoId } = $props();

  const data = $derived(snapshots.get(repoId)?.data ?? null);
  const stats = $derived(repoDetails.state.stats);
  const base = $derived(data?.base?.name ?? null);
  const num = (n: number | null | undefined) => (n == null ? "—" : n.toLocaleString("en-US"));

  // `null` value = loading (skeleton); text otherwise.
  const items = $derived([
    { label: `Commits on ${base ?? "base"}`, value: stats ? num(stats.baseCommits) : null },
    { label: "Contributors", value: stats ? num(stats.contributors) : null },
    { label: "Local branches", value: data ? num(data.localBranches.length) : null },
    { label: "Remote branches", value: data ? num(data.remoteBranches.length) : null },
    { label: "Stashes", value: data ? num(data.stashCount) : null },
    { label: "Size on disk", value: stats ? formatSize(stats.gitSizeBytes) : null },
  ]);
</script>

<div class="stats">
  {#each items as it (it.label)}
    <div class="stat">
      <div class="n">{#if it.value === null}<span class="skeleton"></span>{:else}{it.value}{/if}</div>
      <div class="l">{it.label}</div>
    </div>
  {/each}
</div>

<style>
  .stats { display: grid; grid-template-columns: repeat(6, 1fr); gap: 10px; margin-bottom: 16px; }
  .stat { background: var(--card); border: 1px solid var(--border); border-radius: 9px; padding: 10px 12px; min-width: 0; }
  .n { font-size: 20px; font-weight: 650; min-height: 28px; }
  .l { font-size: 11.5px; color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .skeleton { display: inline-block; width: 56px; height: 18px; border-radius: 4px; background: var(--badge); animation: pulse 1.4s ease-in-out infinite; vertical-align: middle; }
  @keyframes pulse { 50% { opacity: 0.45; } }
</style>
