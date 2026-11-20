<script lang="ts">
  import { settings } from "../lib/stores/settings.svelte";
  import { trySave } from "./save";

  const options = [
    { value: "below", label: "Below changes" },
    { value: "above", label: "Above changes" },
  ] as const;

  let error = $state<string | null>(null);
  const ready = $derived(settings.value !== null);
  const position = $derived(settings.value?.stagedPosition ?? "below");
</script>

<div class="field">
  <span class="k">Staged files</span>
  <span class="d">Where the Staged list sits in the Changes view</span>
  <span class="v seg">
    {#each options as o (o.value)}
      <button
        type="button"
        class:on={position === o.value}
        aria-pressed={position === o.value}
        disabled={!ready}
        onclick={async () => (error = await trySave({ stagedPosition: o.value }))}>{o.label}</button>
    {/each}
  </span>
  {#if error}<span class="err" role="alert">{error}</span>{/if}
</div>

<style>
  .field { display: grid; grid-template-columns: 1fr auto; gap: 4px 14px; align-items: center; padding: 10px 0; border-top: 1px solid var(--border); }
  .k { font-weight: 500; font-size: 12.5px; color: var(--text); }
  .d { grid-column: 1; font-size: 11.5px; color: var(--muted); }
  .v { grid-column: 2; grid-row: 1 / span 2; }
  .seg { display: inline-flex; border: 1px solid var(--border); border-radius: 7px; overflow: hidden; }
  .seg button { border: 0; background: transparent; color: var(--muted); padding: 4px 10px; font: inherit; font-size: 12.5px; cursor: pointer; }
  .seg button.on { background: var(--blue); color: #fff; }
  .err { grid-column: 1 / -1; font-size: 11.5px; color: var(--red); }
</style>
