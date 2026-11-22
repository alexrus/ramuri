<script lang="ts">
  import { settings } from "../lib/stores/settings.svelte";
  import { trySave } from "./save";

  const intervals = [0, 1, 5, 10, 15, 30];
  const modes = [
    { value: "merge", label: "Merge" },
    { value: "rebase", label: "Rebase" },
  ] as const;

  let error = $state<string | null>(null);
  const ready = $derived(settings.value !== null);
  const interval = $derived(settings.value?.autoFetchIntervalMin ?? 5);
  const mode = $derived(settings.value?.pullMode ?? "merge");

  async function onInterval(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    error = await trySave({ autoFetchIntervalMin: Number(select.value) });
    if (error) select.value = String(interval);
  }

  async function onMode(value: string, e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    error = await trySave({ pullMode: value });
    if (error) {
      input.checked = false;
      const stored = input.closest('[role="radiogroup"]')?.querySelector<HTMLInputElement>(`input[value="${mode}"]`);
      if (stored) stored.checked = true;
    }
  }
</script>

<div class="field">
  <span class="k">Auto-fetch interval</span>
  <span class="d">Active repos only · can be turned off per repo in repo details</span>
  <select class="v sel" aria-label="Auto-fetch interval" value={String(interval)} disabled={!ready} onchange={onInterval}>
    {#each intervals as m (m)}
      <option value={String(m)}>{m === 0 ? "Off" : `${m} min`}</option>
    {/each}
  </select>
</div>
<div class="field">
  <span class="k">Pull</span>
  <span class="d">Merge: <span class="mono">git pull --no-rebase</span> · Rebase: <span class="mono">git pull --rebase</span> (your local commits go on top)</span>
  <span class="v seg" role="radiogroup" aria-label="Pull">
    {#each modes as m (m.value)}
      <label class:on={mode === m.value}>
        <input type="radio" name="pull-mode" value={m.value} checked={mode === m.value} disabled={!ready} onchange={(e) => onMode(m.value, e)} />{m.label}
      </label>
    {/each}
  </span>
</div>
{#if error}<p class="err" role="alert">{error}</p>{/if}

<style>
  .field { display: grid; grid-template-columns: 1fr auto; gap: 4px 14px; align-items: center; padding: 10px 0; }
  .field + .field { border-top: 1px solid var(--border); }
  .k { font-weight: 500; font-size: 12.5px; color: var(--text); }
  .d { grid-column: 1; font-size: 11.5px; color: var(--muted); }
  .v { grid-column: 2; grid-row: 1 / span 2; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .sel { font: inherit; font-size: 12.5px; padding: 4px 8px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); }
  .seg { display: inline-flex; border: 1px solid var(--border); border-radius: 7px; overflow: hidden; }
  .seg label { padding: 4px 10px; font-size: 12.5px; color: var(--muted); cursor: pointer; }
  .seg label.on { background: var(--blue); color: #fff; }
  .seg input { position: absolute; opacity: 0; width: 0; height: 0; }
  .seg label:has(input:focus-visible) { outline: 3px solid var(--blue-bg); }
  .err { margin: 0; font-size: 11.5px; color: var(--red); }
</style>
