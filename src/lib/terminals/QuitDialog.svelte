<script lang="ts">
  import { confirmQuit } from "../ipc";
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
    void confirmQuit().catch((e) => console.error("confirm_quit failed", e));
  }
</script>

{#if groups}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scrim" data-no-drag onkeydown={(e) => e.key === "Escape" && quitRequest.clear()}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label="Quit BranchKite">
      <h3>Quit BranchKite?</h3>
      <p>These will be stopped:</p>
      {#each groups as g (g.repoId)}
        <div class="group" role="group" aria-label={g.name}>
          <div class="repo">{g.name}</div>
          <ul>
            {#each g.labels as label, i (i)}<li title={label}>{clip(label)}</li>{/each}
          </ul>
        </div>
      {/each}
      <div class="actions">
        <button class="btn" bind:this={cancelBtn} onclick={() => quitRequest.clear()}>Cancel</button>
        <button class="btn danger-fill" onclick={quit}>Quit</button>
      </div>
    </div>
  </div>
{/if}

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
  .danger-fill {
    background: var(--red);
    border-color: var(--red);
    color: var(--card);
  }
</style>
