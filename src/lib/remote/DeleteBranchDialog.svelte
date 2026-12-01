<script lang="ts">
  import Dialog from "../ui/Dialog.svelte";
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
  let impactError = $state<string | null>(null);
  let remoteError = $state<string | null>(null);
  // Bumped by Retry so the query effect re-runs for the current `alsoRemote`.
  let attempt = $state(0);
  let seq = 0;

  // Re-query on every toggle; a slower older answer must not overwrite a newer one.
  $effect(() => {
    const also = alsoRemote;
    void attempt;
    const mine = ++seq;
    impactError = null;
    getDeleteImpact(repoId, branch, also)
      .then((i) => {
        if (mine === seq) result = { also, impact: i };
      })
      .catch((e) => {
        if (mine === seq) {
          // Keep the last good result: the checkbox must stay so the toggle can be undone.
          impactError = (e as OpError)?.message ?? String(e);
        }
      });
  });

  let confirmBtn = $state<HTMLButtonElement>();
  $effect(() => confirmBtn?.focus());

  async function confirm() {
    const res = await deleteBranch(repoId, branch, alsoRemote);
    if (res.remoteError) {
      remoteError = `Deleted locally. Couldn't delete origin/${branch}: ${res.remoteError.message}`;
    } else {
      onClose();
    }
  }
</script>

<Dialog label={`Delete branch ${branch}?`} onCancel={onClose}>
  {#snippet children(d)}
  <div class="dialog selectable">
    <h3>Delete branch {branch}?</h3>
    {#if remoteError}
      <p class="err" role="alert">{remoteError}</p>
      <div class="actions">
        <button class="btn primary" onclick={onClose}>Close</button>
      </div>
    {:else}
      {#if impactError}
        <p class="err" role="alert">{impactError}</p>
        <div><button class="link" onclick={() => attempt++}>Retry</button></div>
      {:else if checking || !impact}
        <p class="sub">Checking…</p>
      {/if}
      {#if impact}
        {#if !checking}
          {#if impact.lostCommits > 0}
            <p class="sub">
              It has {impact.lostCommits} {impact.lostCommits === 1 ? "commit" : "commits"} that {impact.lostCommits === 1 ? "is" : "are"} not in {base ?? "the base branch"} and not pushed. Deleting it loses {impact.lostCommits === 1 ? "it" : "them"}.
            </p>
          {:else if !impact.mergedIntoBase}
            <p class="sub">Its commits stay on origin/{branch}.</p>
          {/if}
        {/if}
        {#if impact.originExists}
          <label class="opt">
            <input type="checkbox" bind:checked={alsoRemote} disabled={d.busy} />
            <span>Also delete origin/{branch}</span>
          </label>
        {/if}
      {/if}
      {#if d.error}<p class="err" role="alert">{d.error}</p>{/if}
      <div class="actions">
        <button class="btn" onclick={onClose} disabled={d.busy}>Cancel</button>
        <button class="btn danger-fill" bind:this={confirmBtn} onclick={() => void d.run(confirm)} disabled={d.busy || !impact || checking}>Delete branch</button>
      </div>
    {/if}
  </div>
  {/snippet}
</Dialog>

<style>
  .dialog { background: var(--window); color: var(--text); border: 1px solid var(--border); border-radius: 10px; box-shadow: var(--shadow); padding: 16px 18px; width: 440px; max-width: calc(100vw - 32px); display: flex; flex-direction: column; gap: 10px; }
  h3 { margin: 0; font-size: 14px; word-break: break-all; }
  .sub { margin: 0; font-size: 12px; color: var(--muted); }
  .err { margin: 0; font-size: 12px; color: var(--red); }
  .opt { display: flex; align-items: center; gap: 8px; font-size: 12.5px; cursor: pointer; }
  .link { font: inherit; font-size: 12px; border: none; background: none; color: var(--text); cursor: pointer; padding: 0; text-decoration: underline; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .btn { font: inherit; font-size: 12px; padding: 4px 12px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
</style>
