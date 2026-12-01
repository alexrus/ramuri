<script lang="ts">
  import { cancelGitJob } from "../ipc";
  import type { IconName } from "../ui/icons";
  import type { JobKind } from "../generated/JobKind";
  import type { RepoData } from "../generated/RepoData";
  import type { RepoId } from "../generated/RepoId";
  import { jobs } from "../stores/jobs.svelte";
  import Icon from "../ui/Icon.svelte";
  import { remoteButtons } from "./availability";
  import { remoteOps } from "./remoteOps.svelte";

  let {
    repoId,
    branch,
    data,
    remotes,
  }: { repoId: RepoId; branch: string; data: RepoData; remotes: string[] } = $props();

  const avail = $derived(remoteButtons(data, branch, remotes));
  const fetchJob = $derived(jobs.running(repoId, "fetch"));
  const pullJob = $derived(jobs.running(repoId, "pull"));
  const pushJob = $derived(jobs.running(repoId, "push"));
  const items = $derived([
    { kind: "fetch" as JobKind, label: { text: "Fetch", icon: "sync" as IconName }, job: fetchJob, a: { disabled: false, tooltip: null as string | null }, go: () => remoteOps.fetch(repoId, "panel") },
    { kind: "pull" as JobKind, label: avail.pull.label, job: pullJob, a: avail.pull, go: () => remoteOps.pull(repoId, branch, "panel") },
    { kind: "push" as JobKind, label: avail.push.label, job: pushJob, a: avail.push, go: () => remoteOps.push(repoId, branch, "panel") },
  ]);
</script>

{#each items as it (it.kind)}
  <span class="grp" class:running={!!it.job}>
    <button
      class="btn"
      disabled={!!it.job || it.a.disabled}
      title={it.job ? (it.job.progress ?? "Running…") : (it.a.tooltip ?? undefined)}
      onclick={it.go}
    >
      {#if it.job}<span class="spin" data-testid={`spinner-${it.kind}`}></span>{/if}<Icon name={it.label.icon} /> {it.label.text}
    </button>
    {#if it.job}
      <button class="cancel" aria-label={`Cancel ${it.kind}`} title="Cancel" onclick={() => cancelGitJob(repoId, it.job!.jobId)}><Icon name="x" /></button>
    {/if}
  </span>
{/each}

<style>
  .grp { display: inline-flex; align-items: center; gap: 2px; flex: none; white-space: nowrap; }
  .btn {
    flex: none; white-space: nowrap;
    font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px;
    border: 1px solid var(--border-strong); background: var(--card); color: var(--text);
    cursor: pointer; display: inline-flex; align-items: center; gap: 5px;
  }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .cancel {
    font: inherit; font-size: 14px; line-height: 1; padding: 1px 6px; border: none;
    background: none; color: var(--muted); cursor: pointer; border-radius: 4px;
  }
  .cancel:hover { background: var(--card-hover); color: var(--text); }
  /* Running: the group draws one shared border so the cancel X sits inside the button. */
  .grp.running {
    gap: 0; border: 1px solid var(--border-strong); border-radius: 6px;
    background: var(--card);
  }
  .grp.running .btn { border: none; border-radius: 0; background: transparent; }
  .grp.running .cancel {
    /* Own right radius instead of overflow: hidden on the group, so the focus ring isn't clipped. */
    border-left: 1px solid var(--border-strong); border-radius: 0 5px 5px 0; align-self: stretch;
    padding: 0 7px; display: inline-flex; align-items: center;
  }
  .spin {
    width: 10px; height: 10px; border: 1.5px solid var(--border-strong);
    border-top-color: var(--blue); border-radius: 50%; animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
</style>
