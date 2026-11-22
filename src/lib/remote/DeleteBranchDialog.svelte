<script lang="ts">
  import { deleteBranch, getDeleteImpact } from "../ipc";
  import type { DeleteImpact } from "../generated/DeleteImpact";
  import type { OpError } from "../generated/OpError";
  import type { RepoId } from "../generated/RepoId";

  let {
    repoId,
    branch,
    base,
    onClose,
  }: { repoId: RepoId; branch: string; base: string | null; onClose: () => void } = $props();

  // The newest answer and the `alsoRemote` it was asked for. Kept (not
  // nulled) while a re-query runs, so the checkbox stays visible.
  let result = $state<{ also: boolean; impact: DeleteImpact } | null>(null);
  let alsoRemote = $state(false);
  const impact = $derived(result?.impact ?? null);
  // The answer for the current `alsoRemote` has not landed yet.
  const checking = $derived(result !== null && result.also !== alsoRemote);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let remoteError = $state<string | null>(null);
  let seq = 0;

  // Re-query on every toggle; a slower older answer must not overwrite a newer one.
  $effect(() => {
    const also = alsoRemote;
    const mine = ++seq;
    getDeleteImpact(repoId, branch, also)
      .then((i) => {
        if (mine === seq) result = { also, impact: i };
      })
      .catch((e) => {
        if (mine === seq) error = (e as OpError)?.message ?? String(e);
      });
  });

  let confirmBtn = $state<HTMLButtonElement>();
  $effect(() => confirmBtn?.focus());

  async function confirm() {
    busy = true;
    error = null;
    try {
      const res = await deleteBranch(repoId, branch, alsoRemote);
      if (res.remoteError) {
        remoteError = `Deleted locally. Couldn't delete origin/${branch}: ${res.remoteError.message}`;
      } else {
        onClose();
      }
    } catch (e) {
      error = (e as OpError)?.message ?? String(e);
    } finally {
      busy = false;
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="scrim" data-no-drag onkeydown={(e) => e.key === "Escape" && !busy && onClose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={`Delete branch ${branch}?`}>
    <h3>Delete branch {branch}?</h3>
    {#if remoteError}
      <p class="err" role="alert">{remoteError}</p>
      <div class="actions">
        <button class="btn primary" onclick={onClose}>Close</button>
      </div>
    {:else}
      {#if impact}
        {#if checking}
          <p class="sub">Checking…</p>
        {:else if impact.lostCommits > 0}
          <p class="sub">
            It has {impact.lostCommits} {impact.lostCommits === 1 ? "commit" : "commits"} that {impact.lostCommits === 1 ? "is" : "are"} not in {base ?? "the base branch"} and not pushed. Deleting it loses {impact.lostCommits === 1 ? "it" : "them"}.
          </p>
        {:else if !impact.mergedIntoBase}
          <p class="sub">Its commits stay on origin/{branch}.</p>
        {/if}
        {#if impact.originExists}
          <label class="opt">
            <input type="checkbox" bind:checked={alsoRemote} disabled={busy} />
            <span>Also delete origin/{branch}</span>
          </label>
        {/if}
      {/if}
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      <div class="actions">
        <button class="btn" onclick={onClose} disabled={busy}>Cancel</button>
        <button class="btn danger" bind:this={confirmBtn} onclick={confirm} disabled={busy || !impact || checking}>Delete branch</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.35); display: flex; align-items: center; justify-content: center; z-index: 100; cursor: default; }
  .dialog { background: var(--window); color: var(--text); border: 1px solid var(--border); border-radius: 10px; box-shadow: var(--shadow); padding: 16px 18px; width: 440px; max-width: calc(100vw - 32px); display: flex; flex-direction: column; gap: 10px; user-select: text; }
  h3 { margin: 0; font-size: 14px; word-break: break-all; }
  .sub { margin: 0; font-size: 12px; color: var(--muted); }
  .err { margin: 0; font-size: 12px; color: var(--red); }
  .opt { display: flex; align-items: center; gap: 8px; font-size: 12.5px; cursor: pointer; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .btn { font: inherit; font-size: 12px; padding: 4px 12px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .btn.primary { background: var(--blue); border-color: var(--blue); color: var(--card); }
  .btn.danger { background: var(--red); border-color: var(--red); color: var(--card); }
</style>
