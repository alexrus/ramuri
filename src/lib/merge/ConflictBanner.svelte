<script lang="ts">
  import type { OperationInfo } from "../generated/OperationInfo";
  import type { RepoId } from "../generated/RepoId";
  import { abortOperation } from "../ipc";
  import Dialog from "../ui/Dialog.svelte";
  import { bannerText, errText } from "./conflict";

  let { repoId, info, active }: { repoId: RepoId; info: OperationInfo; active: string } = $props();

  const text = $derived(bannerText(info, active));
  const noun = $derived(info.kind.kind === "merge" ? "merge" : info.kind.kind === "rebase" ? "rebase" : null);
  let confirming = $state(false);
  let error = $state<string | null>(null);

  async function abort() {
    error = null;
    try {
      await abortOperation(repoId);
    } catch (e) {
      error = errText(e);
      throw e;
    }
  }
</script>

{#if text}
  <div class="banner" data-testid="conflict-banner">
    <span class="text">{text}</span>
    {#if noun}
      <button class="btn danger" onclick={() => (confirming = true)}>Abort {noun}</button>
    {/if}
  </div>
  {#if error}<div class="err" role="alert">{error}</div>{/if}
{/if}

{#if confirming && noun}
  <Dialog label="Abort {noun}" onCancel={() => (confirming = false)}>
    {#snippet children(d)}
      <div class="dialog">
        <h3>Abort {noun}? Your conflict resolutions so far are lost.</h3>
        <div class="actions">
          <button class="btn" disabled={d.busy} onclick={() => (confirming = false)}>Cancel</button>
          <!-- abort() sets the banner error as a side effect, so closing the confirm after a failed run is intended. -->
          <button class="btn danger-fill" disabled={d.busy} onclick={async () => { await d.run(abort); confirming = false; }}>Abort</button>
        </div>
      </div>
    {/snippet}
  </Dialog>
{/if}

<style>
  .banner { display: flex; align-items: center; gap: 8px; padding: 7px 10px; border-bottom: 1px solid var(--border); background: color-mix(in srgb, var(--red) 9%, var(--window)); font-size: 12px; }
  .text { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .err { padding: 4px 10px; font-size: 11.5px; color: var(--red); white-space: pre-wrap; }
  .btn { font: inherit; font-size: 11.5px; padding: 2px 9px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .btn.danger { color: var(--red); }
  .dialog { background: var(--window); color: var(--text); border: 1px solid var(--border); border-radius: 10px; box-shadow: var(--shadow); padding: 16px 18px; min-width: 320px; max-width: 460px; }
  h3 { margin: 0; font-size: 13.5px; font-weight: 600; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px; }
</style>
