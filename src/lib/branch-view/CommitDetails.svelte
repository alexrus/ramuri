<script lang="ts">
  import { onDestroy } from "svelte";
  import DiffViewer from "../diff/DiffViewer.svelte";
  import { branchView, closeCommit, retryCommitDiff, selectCommitFile, showFullCommitDiff } from "../stores/branchView.svelte";
  import { formatDate } from "./history";

  const info = $derived(branchView.commitInfo);
  const name = (p: string) => p.slice(p.lastIndexOf("/") + 1);
  let copyState = $state<"idle" | "copied" | "failed">("idle");
  let timer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(timer));

  async function copy() {
    if (!info) return;
    try {
      await navigator.clipboard.writeText(info.sha);
      copyState = "copied";
    } catch {
      copyState = "failed";
    }
    clearTimeout(timer);
    timer = setTimeout(() => (copyState = "idle"), 1500);
  }
</script>

<div class="cd" data-testid="commit-details">
  <button class="close" aria-label="Close details" title="Close details" onclick={closeCommit}>✕</button>
  {#if branchView.detailsError}
    <div class="err" role="alert">{branchView.detailsError}</div>
  {:else if !info}
    <div class="muted pad">Loading…</div>
  {:else}
    <div class="meta">
      <span class="t">{info.subject}</span>
      {#if info.body}<span class="b">{info.body}</span>{/if}
      <span class="m">
        {info.authorName} · {formatDate(info.authorTime)} ·
        <span class="mono">{info.sha}</span>
        <button class="copy" aria-label="Copy hash" title="Copy hash" onclick={copy}>{copyState === "copied" ? "Copied" : copyState === "failed" ? "Copy failed" : "Copy"}</button>
        {#if info.parents.length > 0}
          · {info.parents.length > 1 ? "parents" : "parent"}
          {#each info.parents as p (p)}<span class="mono"> {p.slice(0, 7)}</span>{/each}
        {/if}
      </span>
    </div>
    <div class="files">
      {#each info.files as f (f.path)}
        <button
          class="chip"
          class:on={branchView.selectedCommitFile === f.path}
          aria-pressed={branchView.selectedCommitFile === f.path}
          title={f.path}
          onclick={() => selectCommitFile(f.path)}
        >
          <span class="st">{f.status}</span>{name(f.path)}
          {#if f.binary}<span class="muted">bin</span>{:else}
            {#if f.added > 0}<span class="add">+{f.added}</span>{/if}
            {#if f.removed > 0}<span class="del">−{f.removed}</span>{/if}
          {/if}
        </button>
      {/each}
    </div>
    <div class="diff">
      {#if branchView.commitDiffError}
        <div class="err" role="alert">
          {branchView.commitDiffError}
          <button class="retry" onclick={retryCommitDiff}>Retry</button>
        </div>
      {:else}
        <DiffViewer diff={branchView.commitDiff} loading={branchView.loadingCommitDiff} onShowFull={showFullCommitDiff} />
      {/if}
    </div>
  {/if}
</div>

<style>
  .cd { position: relative; display: flex; flex-direction: column; min-height: 0; min-width: 0; height: 100%; }
  .close { position: absolute; top: 6px; right: 8px; border: 0; background: transparent; color: inherit; cursor: pointer; }
  .meta { padding: 14px 32px 14px 16px; border-bottom: 1px solid var(--border, #ddd); display: flex; flex-direction: column; gap: 6px; }
  .t { font-weight: 600; }
  .b { white-space: pre-wrap; color: var(--muted, #777); font-size: 12.5px; }
  .m { font-size: 12px; color: var(--muted, #777); }
  .retry { margin-left: 6px; font: inherit; font-size: 11.5px; padding: 1px 8px; border-radius: 5px; border: 1px solid var(--border-strong, #ccc); background: var(--card, transparent); color: var(--text, inherit); cursor: pointer; }
  .mono { font-family: ui-monospace, monospace; }
  .copy { border: 0; background: transparent; color: var(--blue, #2f6fed); cursor: pointer; font-size: 12px; }
  .files { display: flex; flex-wrap: wrap; gap: 6px; padding: 8px 16px; border-bottom: 1px solid var(--border, #ddd); }
  .chip { display: inline-flex; gap: 5px; align-items: center; border: 1px solid var(--border, #ddd); border-radius: 12px; background: transparent; color: inherit; padding: 2px 8px; font-size: 12px; cursor: pointer; }
  .chip.on { background: var(--selected, rgba(128, 128, 128, 0.2)); }
  .add { color: var(--green, #2a9d4a); } .del { color: var(--red, #c0392b); }
  .diff { flex: 1; min-height: 0; }
  .muted { color: var(--muted, #777); } .pad { padding: 16px; }
  .err { padding: 12px 16px; color: var(--danger, #c0392b); font-size: 12px; }
</style>
