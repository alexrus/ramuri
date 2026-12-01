<script lang="ts">
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import Dialog from "../ui/Dialog.svelte";

  let {
    op,
    files,
    onConfirm,
    onCancel,
  }: { op: "pull" | "merge"; files: WorktreeFile[]; onConfirm: () => void | Promise<void>; onCancel: () => void } = $props();

  let confirmBtn = $state<HTMLButtonElement>();
  $effect(() => confirmBtn?.focus());
</script>

<Dialog label="Your local changes would be overwritten" {onCancel}>
  {#snippet children(d)}
  <div class="dialog selectable">
    <h3>Your local changes would be overwritten</h3>
    <ul class="files">
      {#each files as f (f.path)}
        <li><span class="st {f.status}">{f.status}</span> <span class="path">{f.path}</span></li>
      {/each}
    </ul>
    <p class="sub">The changes are stashed first and never applied automatically.</p>
    {#if d.error}<p class="err" role="alert">{d.error}</p>{/if}
    <div class="actions">
      <button class="btn" disabled={d.busy} onclick={onCancel}>Cancel</button>
      <button class="btn primary" bind:this={confirmBtn} disabled={d.busy} onclick={() => void d.run(onConfirm)}>Stash changes and {op}</button>
    </div>
  </div>
  {/snippet}
</Dialog>

<style>
  .dialog { background: var(--window); color: var(--text); border: 1px solid var(--border); border-radius: 10px; box-shadow: var(--shadow); padding: 16px 18px; width: 440px; max-width: calc(100vw - 32px); display: flex; flex-direction: column; gap: 10px; }
  h3 { margin: 0; font-size: 14px; }
  .sub { margin: 0; font-size: 12px; color: var(--muted); }
  .files { list-style: none; margin: 0; padding: 6px 10px; border: 1px solid var(--border); border-radius: 7px; font-size: 12px; max-height: 140px; overflow: auto; display: flex; flex-direction: column; gap: 3px; }
  .st { color: var(--muted); display: inline-block; min-width: 62px; }
  .st.untracked, .st.added { color: var(--green); }
  .st.deleted, .st.conflicted { color: var(--red); }
  .path { font-family: ui-monospace, monospace; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .btn { font: inherit; font-size: 12px; padding: 4px 12px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover { background: var(--card-hover); }
  .err { margin: 0; font-size: 12px; color: var(--red); white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
