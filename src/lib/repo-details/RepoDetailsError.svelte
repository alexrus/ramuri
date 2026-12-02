<script lang="ts">
  import type { RepoInfo } from "../generated/RepoInfo";
  import type { SnapshotStatus } from "../generated/SnapshotStatus";
  import { repoRecovery } from "./recovery.svelte";

  let { repo, status }: { repo: RepoInfo; status: SnapshotStatus } = $props();

  const rec = repoRecovery(() => repo.id);
</script>

{#if status.kind === "error" && status.errorKind === "folderMissing"}
  <div class="err" role="alert">
    <b>Folder not found</b>
    <span class="mono muted">{repo.root}</span>
    {#if rec.failure}<span class="fail">{rec.failure}</span>{/if}
    <span class="btns"><button class="btn" onclick={() => void rec.locate()}>Locate…</button></span>
  </div>
{:else if status.kind === "error"}
  <div class="err" role="alert">
    <b>Couldn't read repository</b>
    <span class="muted">{status.message}</span>
    {#if rec.failure}<span class="fail">{rec.failure}</span>{/if}
    <span class="btns"><button class="btn" onclick={() => void rec.retry()}>Retry</button></span>
  </div>
{/if}

<style>
  .err { display: flex; flex-direction: column; gap: 2px; margin: 12px 20px 0; padding: 10px 12px; border-radius: 8px; border: 1px solid color-mix(in srgb, var(--red) 40%, transparent); background: color-mix(in srgb, var(--red) 8%, var(--card)); font-size: 12.5px; }
  b { color: var(--red); }
  .muted { color: var(--muted); overflow-wrap: anywhere; }
  .fail { color: var(--red); overflow-wrap: anywhere; }
  .mono { font-family: ui-monospace, Menlo, monospace; }
  .btns { margin-top: 6px; }
  .btn { font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover { background: var(--card-hover); }
</style>
