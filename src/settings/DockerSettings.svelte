<script lang="ts">
  import { settings } from "../lib/stores/settings.svelte";
  import { trySave } from "./save";

  const showComposeFiles = $derived(settings.value?.dockerShowComposeFiles ?? true);

  let error = $state<string | null>(null);
</script>

<label class="field">
  <span class="k">Show compose files</span>
  <span class="d">List every compose project in your repos, even before it runs. Off: only projects Docker already has containers for.</span>
  <span class="v">
    <input
      type="checkbox"
      class="switch"
      aria-label="Show compose files"
      checked={showComposeFiles}
      onchange={async (e) => {
        const input = e.currentTarget;
        error = await trySave({ dockerShowComposeFiles: input.checked });
        if (error) input.checked = showComposeFiles;
      }} />
  </span>
</label>
{#if error}<div class="err" role="alert">{error}</div>{/if}

<style>
  .field { display: grid; grid-template-columns: 1fr auto; gap: 4px 14px; align-items: center; padding: 10px 0; }
  .k { font-weight: 500; font-size: 12.5px; color: var(--text); }
  .d { grid-column: 1; font-size: 11.5px; color: var(--muted); }
  .v { grid-column: 2; grid-row: 1 / span 2; }
  .err { font-size: 11.5px; color: var(--red); padding-bottom: 6px; }
</style>
