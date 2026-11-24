<script lang="ts">
  import type { RepoInfo } from "../generated/RepoInfo";
  import type { SnapshotStatus } from "../generated/SnapshotStatus";
  import { features } from "../features";
  import { openTerminalFor } from "../terminals/actions";
  import { clip } from "../terminals/rowView";
  import { runningTerminals } from "../stores/terminals.svelte";
  import { locateRepo, removeRepo, rescanRepo } from "../ipc";
  import { open } from "@tauri-apps/plugin-dialog";

  let { repo, status }: { repo: RepoInfo; status: SnapshotStatus } = $props();

  let confirming = $state(false);
  // Labels of the repo's running terminals, captured when the Remove dialog opens.
  let processes = $state<string[]>([]);
  let failure = $state<string | null>(null);
  const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

  async function locate() {
    failure = null;
    try {
      const picked = await open({ directory: true, multiple: false });
      if (typeof picked === "string") await locateRepo(repo.id, picked);
    } catch (e) {
      failure = msg(e);
    }
  }
  async function retry() {
    failure = null;
    try {
      await rescanRepo(repo.id);
    } catch (e) {
      failure = msg(e);
    }
  }
  function askRemove() {
    processes = runningTerminals(repo.id).map((t) => t.foreground?.label ?? t.shellName);
    confirming = true;
  }
  async function remove() {
    confirming = false;
    failure = null;
    try {
      await removeRepo(repo.id);
    } catch (e) {
      failure = msg(e);
    }
  }
</script>

{#if status.kind === "firstLoad"}
  <div class="scanning" role="status">
    <svg class="i spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.2-8.56" /></svg>Reading…
  </div>
  <div class="sk-row"><span class="sk" style="width:14px"></span><span class="sk" style="width:90px"></span><span class="sk" style="width:34px;margin-left:auto"></span></div>
  <div class="sk-row"><span class="sk" style="width:14px"></span><span class="sk" style="width:130px"></span><span class="sk" style="width:50px;margin-left:auto"></span></div>
  <div class="sk-row"><span class="sk" style="width:14px;margin-left:14px"></span><span class="sk" style="width:110px"></span></div>
{:else if status.kind === "error" && status.errorKind === "folderMissing"}
  <div class="inline-err" role="alert">
    <span class="body">
      <b>Folder not found</b>
      <span class="mono muted">{repo.root}</span>
      {#if failure}<span class="fail">{failure}</span>{/if}
      <span class="btns">
        <button class="btn sm" data-no-drag onclick={() => void locate()}>Locate…</button>
        <button class="btn sm danger" data-no-drag onclick={askRemove}>Remove</button>
      </span>
    </span>
  </div>
{:else if status.kind === "error"}
  <div class="inline-err" role="alert">
    <span class="body">
      <b>Couldn't read repository</b>
      <span class="muted">{status.message}</span>
      {#if failure}<span class="fail">{failure}</span>{/if}
      <span class="btns">
        <button class="btn sm" data-no-drag onclick={() => void retry()}>Retry</button>
        {#if features.terminals}<button class="btn sm" data-no-drag onclick={() => void openTerminalFor(repo.id).catch((e) => (failure = msg(e)))}>Open terminal</button>{/if}
      </span>
    </span>
  </div>
{/if}

{#if confirming}
  <div class="scrim">
    <div class="dialog" role="dialog" aria-modal="true" aria-label="Remove {repo.name}">
      <h3>Remove {repo.name}?</h3>
      <p>It is removed from BranchKite only. Files on disk are untouched.</p>
      {#each processes as p, i (i)}
        <p><code title={p}>{clip(p)}</code> is running and will be stopped.</p>
      {/each}
      <div class="actions">
        <button class="btn" onclick={() => (confirming = false)}>Cancel</button>
        <button class="btn danger-fill" onclick={() => void remove()}>Remove</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .inline-err {
    margin: 0 2px 4px;
    padding: 8px 10px;
    border-radius: 8px;
    border: 1px solid color-mix(in srgb, var(--red) 40%, transparent);
    background: color-mix(in srgb, var(--red) 8%, var(--card));
    font-size: 12px;
    cursor: default;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .muted {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .fail {
    color: var(--red);
    overflow-wrap: anywhere;
  }
  .mono {
    font-family: ui-monospace, monospace;
  }
  .btns {
    display: inline-flex;
    gap: 6px;
    margin-top: 6px;
  }
  .btn {
    font: inherit;
    font-size: 12px;
    padding: 4px 12px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--card);
    color: var(--text);
    cursor: pointer;
  }
  .btn.sm {
    padding: 2px 9px;
  }
  .btn:hover {
    background: var(--card-hover);
  }
  .btn.danger {
    color: var(--red);
  }
  .danger-fill {
    background: var(--red);
    border-color: var(--red);
    color: var(--card);
  }
  .scanning {
    font-size: 11.5px;
    color: var(--muted);
    display: flex;
    gap: 5px;
    align-items: center;
    padding: 2px 8px;
  }
  .i {
    width: 12px;
    height: 12px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
  }
  .spin {
    animation: spin 1s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .sk {
    height: 10px;
    border-radius: 5px;
    background: var(--badge);
    position: relative;
    overflow: hidden;
  }
  .sk::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent, color-mix(in srgb, var(--card) 70%, transparent), transparent);
    animation: shim 1.3s infinite;
    transform: translateX(-100%);
  }
  @keyframes shim {
    to {
      transform: translateX(100%);
    }
  }
  .sk-row {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 8px;
  }
  .scrim {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.35);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 100;
  }
  .dialog {
    background: var(--window);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: var(--shadow);
    padding: 16px 18px;
    min-width: 320px;
    max-width: 460px;
  }
  h3 {
    margin: 0 0 8px;
    font-size: 14px;
  }
  p {
    margin: 4px 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  code {
    font-family: ui-monospace, monospace;
    color: var(--text);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
  }
</style>
