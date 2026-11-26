<script lang="ts">
  import type { RepoData } from "../generated/RepoData";
  import type { RepoId } from "../generated/RepoId";
  import { branchGitHub } from "../stores/github.svelte";
  import { prItem, runPrItem } from "../sidebar/branchMenuActions";

  /** `ghId` and `data`: the repo that holds the GitHub data (a worktree's parent). */
  let { ghId, branch, data }: { ghId: RepoId; branch: string; data: RepoData } = $props();

  const item = $derived(prItem(ghId, branch, data));
  const prNumber = $derived(branchGitHub(ghId, branch)?.pr?.number);
  const id = $derived(item?.id === "openPr" ? "openPr" : "createPr");
</script>

{#if item}
  <button
    class="btn"
    disabled={item.disabled ?? false}
    title={item.tooltip ?? (id === "openPr" ? "Open pull request on GitHub" : "Open GitHub to create a pull request")}
    onclick={() => runPrItem(ghId, branch, id)}
  >
    {id === "openPr" ? `PR #${prNumber}` : "Create PR"}
  </button>
{/if}

<style>
  .btn {
    flex: none; white-space: nowrap;
    font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px;
    border: 1px solid var(--border-strong); background: var(--card); color: var(--text);
    cursor: pointer; display: inline-flex; align-items: center; gap: 5px;
  }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
</style>
