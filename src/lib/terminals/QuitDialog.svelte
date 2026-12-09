<script lang="ts">
  import Dialog from "../ui/Dialog.svelte";
  import { confirmQuit } from "../ipc";
  import { discardAll } from "../stores/files.svelte";
  import { selection } from "../stores/selection.svelte";
  import { terminalById } from "../stores/terminals.svelte";
  import { quitGroups } from "./actions";
  import { quitRequest } from "./quitRequest.svelte";
  import { clip } from "./rowView";

  const groups = $derived(
    quitRequest.value
      ? quitGroups(quitRequest.value, selection.repos, (id) => terminalById(id)?.shellName)
      : null,
  );

  let cancelBtn = $state<HTMLButtonElement>();
  $effect(() => cancelBtn?.focus());

  function quit() {
    quitRequest.clear();
    // quitting drops the edits (only once the quit went through); Cancel above keeps them
    void confirmQuit()
      .then(discardAll)
      .catch((e) => console.error("confirm_quit failed", e));
  }
</script>

{#if groups}
  <Dialog label="Quit Ramuri" onCancel={() => quitRequest.clear()}>
    {#snippet children(d)}
    <div class="dialog">
      <h3>Quit Ramuri?</h3>
      {#if quitRequest.unsaved}<p>Unsaved changes in Files</p>{/if}
      {#if groups.length > 0}<p>These will be stopped:</p>{/if}
      {#each groups as g (g.repoId)}
        <div class="group" role="group" aria-label={g.name}>
          <div class="repo">{g.name}</div>
          <ul>
            {#each g.labels as label, i (i)}<li title={label}>{clip(label)}</li>{/each}
          </ul>
        </div>
      {/each}
      {#if d.error}<p class="err" role="alert">{d.error}</p>{/if}
      <div class="actions">
        <button class="btn" bind:this={cancelBtn} disabled={d.busy} onclick={() => quitRequest.clear()}>Cancel</button>
        <button class="btn danger-fill" disabled={d.busy} onclick={() => void d.run(quit)}>Quit</button>
      </div>
    </div>
    {/snippet}
  </Dialog>
{/if}

<style>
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
    overflow-wrap: anywhere;
  }
  p {
    margin: 4px 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .group {
    margin: 8px 0 0;
  }
  .repo {
    font-size: 12.5px;
    font-weight: 600;
  }
  ul {
    margin: 2px 0 0;
    padding-left: 18px;
    font-size: 12.5px;
    font-family: ui-monospace, monospace;
  }
  li {
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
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
  .btn:hover {
    background: var(--card-hover);
  }
  .err { margin: 0; font-size: 12px; color: var(--red); white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
