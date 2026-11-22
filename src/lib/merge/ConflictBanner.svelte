<script lang="ts">
  import type { OperationInfo } from "../generated/OperationInfo";
  import type { RepoId } from "../generated/RepoId";
  import { abortOperation } from "../ipc";
  import { bannerText, errText } from "./conflict";

  let { repoId, info, active }: { repoId: RepoId; info: OperationInfo; active: string } = $props();

  const text = $derived(bannerText(info, active));
  const noun = $derived(info.kind.kind === "merge" ? "merge" : info.kind.kind === "rebase" ? "rebase" : null);
  let confirming = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function abort() {
    confirming = false;
    busy = true;
    error = null;
    try {
      await abortOperation(repoId);
    } catch (e) {
      error = errText(e);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (confirming = false)} />

{#if text}
  <div class="banner" data-testid="conflict-banner">
    <span class="text">{text}</span>
    {#if noun}
      <button class="btn danger" disabled={busy} onclick={() => (confirming = true)}>Abort {noun}</button>
    {/if}
  </div>
  {#if error}<div class="err" role="alert">{error}</div>{/if}
{/if}

{#if confirming && noun}
  <div class="scrim">
    <div class="dialog" role="dialog" aria-modal="true" aria-label="Abort {noun}">
      <h3>Abort {noun}? Your conflict resolutions so far are lost.</h3>
      <div class="actions">
        <button class="btn" onclick={() => (confirming = false)}>Cancel</button>
        <button class="btn danger-fill" onclick={() => void abort()}>Abort</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .banner { display: flex; align-items: center; gap: 8px; padding: 7px 10px; border-bottom: 1px solid var(--border); background: color-mix(in srgb, var(--red) 9%, var(--window)); font-size: 12px; }
  .text { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .err { padding: 4px 10px; font-size: 11.5px; color: var(--red); white-space: pre-wrap; }
  .btn { font: inherit; font-size: 11.5px; padding: 2px 9px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .btn.danger { color: var(--red); }
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.35); display: flex; align-items: center; justify-content: center; z-index: 100; }
  .dialog { background: var(--window); color: var(--text); border: 1px solid var(--border); border-radius: 10px; box-shadow: var(--shadow); padding: 16px 18px; min-width: 320px; max-width: 460px; }
  h3 { margin: 0; font-size: 13.5px; font-weight: 600; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 14px; }
  .danger-fill { background: var(--red); border-color: var(--red); color: var(--card); }
</style>
