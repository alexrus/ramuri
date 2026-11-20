<script lang="ts">
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import { isUntracked, type Side } from "./changes";

  let {
    file,
    side,
    onCancel,
    onConfirm,
  }: {
    file: WorktreeFile;
    side: Side;
    onCancel: () => void;
    onConfirm: () => void;
  } = $props();

  const name = $derived(file.path.slice(file.path.lastIndexOf("/") + 1));
  // What is lost, per spec 3 Discard: Changes drops the unstaged part (untracked → Trash);
  // Staged drops the whole file (a file not in HEAD is unstaged and its copy goes to the Trash).
  const loss = $derived(
    side === "changes"
      ? isUntracked(file)
        ? "It is untracked: the file is moved to the Trash."
        : "Its unstaged changes are lost. Staged changes are kept."
      : file.indexStatus === "A"
        ? "It is not in the last commit: it is unstaged and the file is moved to the Trash."
        : "All its changes, staged and unstaged, are lost.",
  );
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onCancel()} />

<div class="scrim">
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Discard changes to {name}">
    <h3>Discard changes to {name}?</h3>
    <p><code>{file.path}</code></p>
    <p>{loss}</p>
    <div class="actions">
      <button class="btn" onclick={onCancel}>Cancel</button>
      <button class="btn danger-fill" onclick={onConfirm}>Discard</button>
    </div>
  </div>
</div>

<style>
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
  h3 { margin: 0 0 8px; font-size: 14px; word-break: break-all; }
  p { margin: 4px 0; font-size: 12.5px; color: var(--muted); }
  code { font-family: ui-monospace, monospace; color: var(--text); word-break: break-all; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px; }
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
  .btn:hover { background: var(--card-hover); }
  .danger-fill { background: var(--red); border-color: var(--red); color: var(--card); }
</style>
