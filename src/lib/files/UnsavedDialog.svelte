<script lang="ts">
  import Dialog from "../ui/Dialog.svelte";
  import type { UnsavedAnswer } from "./guard";

  let { paths, onAnswer }: { paths: string[]; onAnswer(a: UnsavedAnswer): void } = $props();

  let saveBtn = $state<HTMLButtonElement>();
  $effect(() => saveBtn?.focus());
</script>

<Dialog label="Unsaved changes" onCancel={() => onAnswer("cancel")}>
  {#snippet children()}
    <div class="dialog">
      <h3>Unsaved changes</h3>
      <ul>
        {#each paths as p, i (i)}<li title={p}>{p}</li>{/each}
      </ul>
      <div class="actions">
        <button class="btn" onclick={() => onAnswer("cancel")}>Cancel</button>
        <button class="btn" onclick={() => onAnswer("discard")}>Discard</button>
        <button class="btn" bind:this={saveBtn} onclick={() => onAnswer("save")}>Save</button>
      </div>
    </div>
  {/snippet}
</Dialog>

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
  }
  ul {
    margin: 2px 0 0;
    padding-left: 18px;
    font-size: 12.5px;
    font-family: ui-monospace, monospace;
    max-height: 200px;
    overflow-y: auto;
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
</style>
