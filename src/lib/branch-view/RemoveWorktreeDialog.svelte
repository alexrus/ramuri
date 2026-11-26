<script lang="ts">
  import { errText } from "../merge/conflict";
  import { removeWorktree } from "../ipc";
  import { removeWorktreeRequest } from "../stores/removeWorktree.svelte";
  import { selection } from "../stores/selection.svelte";
  import { snapshots } from "../stores/snapshots.svelte";

  const id = $derived(removeWorktreeRequest.value);
  const repo = $derived(id === null ? null : (selection.repos.find((r) => r.id === id) ?? null));
  const head = $derived(id === null ? null : (snapshots.get(id)?.data?.head ?? null));
  // A detached worktree keeps no branch, so the copy names none.
  const branch = $derived(head && head.kind !== "detached" ? head.name : null);

  let busy = $state(false);
  let error = $state<string | null>(null);
  // A new request starts clean.
  $effect(() => {
    void id;
    error = null;
  });

  function close() {
    removeWorktreeRequest.value = null;
  }
  async function remove() {
    if (id === null) return;
    busy = true;
    error = null;
    try {
      await removeWorktree(id);
      close();
    } catch (e) {
      // Git's own refusal (locked, untracked files, running terminal) stays in the dialog.
      error = errText(e);
    } finally {
      busy = false;
    }
  }
</script>

{#if repo}
  <div class="scrim">
    <div class="dialog" role="dialog" aria-modal="true" aria-label="Remove worktree {repo.name}">
      <p class="q">Remove worktree <code>{repo.name}</code>? The folder is deleted.{#if branch}{" "}The branch <code>{branch}</code> is kept.{/if}</p>
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      <div class="actions">
        <button class="btn" disabled={busy} onclick={close}>Cancel</button>
        <button class="btn danger-fill" disabled={busy} onclick={() => void remove()}>Remove</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .btn { font: inherit; font-size: 12px; padding: 4px 12px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .danger-fill { background: var(--red); border-color: var(--red); color: var(--card); }
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.35); display: flex; align-items: center; justify-content: center; z-index: 100; }
  .dialog { background: var(--window); color: var(--text); border: 1px solid var(--border); border-radius: 10px; box-shadow: var(--shadow); padding: 16px 18px; min-width: 320px; max-width: 460px; }
  p { margin: 4px 0; font-size: 12.5px; color: var(--muted); }
  .q { color: var(--text); }
  .err { color: var(--red); overflow-wrap: anywhere; }
  code { font-family: ui-monospace, monospace; color: var(--text); }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px; }
</style>
