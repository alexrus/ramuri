<script lang="ts">
  import type { RepoInfo } from "../generated/RepoInfo";
  import { clip } from "../terminals/rowView";
  import { selection } from "../stores/selection.svelte";
  import { childrenOf } from "../stores/worktrees";
  import { runningTerminals } from "../stores/terminals.svelte";
  import { removeRepo } from "../ipc";

  let { repo, onClose, onError }: { repo: RepoInfo; onClose: () => void; onError: (msg: string) => void } = $props();

  // Labels of the running terminals of the repo and its worktrees, captured when the dialog opens.
  // svelte-ignore state_referenced_locally
  const processes = [repo.id, ...childrenOf(selection.repos, repo.id).map((c) => c.id)]
    .flatMap((id) => runningTerminals(id))
    .map((t) => t.foreground?.label ?? t.shellName);

  async function remove() {
    onClose();
    try {
      await removeRepo(repo.id);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  }
</script>

<div class="scrim">
  <div class="dialog" role="dialog" aria-modal="true" aria-label="Remove {repo.name}">
    <h3>Remove {repo.name}?</h3>
    <p>It is removed from Ramuri only. Files on disk are untouched.</p>
    {#each processes as p, i (i)}
      <p><code title={p}>{clip(p)}</code> is running and will be stopped.</p>
    {/each}
    <div class="actions">
      <button class="btn" onclick={onClose}>Cancel</button>
      <button class="btn danger-fill" onclick={() => void remove()}>Remove</button>
    </div>
  </div>
</div>

<style>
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
  .btn:hover {
    background: var(--card-hover);
  }
  .danger-fill {
    background: var(--red);
    border-color: var(--red);
    color: var(--card);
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
