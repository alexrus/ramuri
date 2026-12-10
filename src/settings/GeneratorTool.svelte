<script lang="ts">
  import { onMount } from "svelte";
  import { refreshGenerators } from "../lib/ipc";
  import { settings } from "../lib/stores/settings.svelte";
  import { trySave } from "./save";
  import type { GeneratorAvailability } from "../lib/generated/GeneratorAvailability";
  import { MODEL_SUGGESTIONS } from "./generatorModels";

  const options = [
    { value: "none", label: "None" },
    { value: "claude", label: "Claude CLI" },
    { value: "codex", label: "Codex CLI" },
  ] as const;

  let found = $state<GeneratorAvailability | null>(null);
  let detectFailed = $state(false);
  let error = $state<string | null>(null);
  const ready = $derived(settings.value !== null);

  function detect() {
    refreshGenerators()
      .then((a) => {
        found = a;
        detectFailed = false;
      })
      .catch(() => (detectFailed = true));
  }

  onMount(detect);

  const generator = $derived(settings.value?.generator ?? "none");
  const model = $derived(generator === "none" ? "" : (settings.value?.generatorModel?.[generator] ?? ""));
  const path = (cli: "claude" | "codex") => found?.[cli] ?? null;
  const missing = (cli: "claude" | "codex") => found !== null && found[cli] === null;

  async function onGeneratorChange(value: string, e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    error = await trySave({ generator: value });
    if (error) {
      // `checked` does not re-render while the stored value is unchanged: resync the group.
      input.checked = false;
      const group = input.closest('[role="radiogroup"]');
      const stored = group?.querySelector<HTMLInputElement>(`input[value="${generator}"]`);
      if (stored) stored.checked = true;
    }
  }

  async function onModelChange(e: Event) {
    if (generator === "none") return;
    const input = e.currentTarget as HTMLInputElement;
    error = await trySave({ generatorModel: { [generator]: input.value.trim() } });
    if (error) input.value = model;
  }
</script>

<!-- A CLI installed while Settings stays open is picked up when the window gets focus again. -->
<svelte:window onfocus={detect} />

<div class="field">
  <span class="k">Commit message generator</span>
  <span class="d">Runs only when you click Generate, with your own CLI login.</span>
  <span class="v wide">
    <span class="seg" role="radiogroup" aria-label="Commit message generator">
      {#each options as o (o.value)}
        <label class:on={generator === o.value} class:off={o.value !== "none" && missing(o.value)}>
          <input
            type="radio"
            name="generator"
            value={o.value}
            checked={generator === o.value}
            disabled={!ready || (o.value !== "none" && missing(o.value))}
            onchange={(e) => onGeneratorChange(o.value, e)} />{o.label}
        </label>
      {/each}
    </span>
    {#each ["claude", "codex"] as const as cli (cli)}
      {#if found}
        <span class="det" class:ok={path(cli) !== null}>
          <span class="mono">{cli}</span>
          {path(cli) !== null ? `Found at ${path(cli)}` : "Not found on PATH"}
        </span>
      {/if}
    {/each}
    {#if detectFailed}<span class="det">Detection failed</span>{/if}
    {#if error}<span class="err" role="alert">{error}</span>{/if}
  </span>
</div>
{#if generator !== "none"}
  <div class="field">
    <span class="k">Model</span>
    <span class="d">Passed as <span class="mono">--model</span> to <span class="mono">claude</span> · <span class="mono">-m</span> to <span class="mono">codex</span> · empty uses the CLI's default</span>
    <span class="v">
      <input
        class="inp mono"
        aria-label="Model"
        list={`models-${generator}`}
        placeholder="CLI default"
        spellcheck="false"
        value={model}
        disabled={!ready}
        onchange={onModelChange} />
      <datalist id={`models-${generator}`}>
        {#each MODEL_SUGGESTIONS[generator] as m (m)}<option value={m}></option>{/each}
      </datalist>
    </span>
  </div>
{/if}

<style>
  .field { display: grid; grid-template-columns: 1fr auto; gap: 4px 14px; align-items: center; padding: 10px 0; }
  .field + .field { border-top: 1px solid var(--border); }
  .k { font-weight: 500; font-size: 12.5px; color: var(--text); }
  .d { grid-column: 1; font-size: 11.5px; color: var(--muted); }
  .v { grid-column: 2; grid-row: 1 / span 2; }
  .wide { display: flex; flex-direction: column; align-items: flex-end; gap: 4px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .seg { display: inline-flex; border: 1px solid var(--border); border-radius: 7px; overflow: hidden; }
  .seg label { padding: 4px 10px; font-size: 12.5px; color: var(--muted); cursor: pointer; }
  .seg label.on { background: var(--blue); color: #fff; }
  .seg label.off { opacity: 0.4; cursor: default; }
  .seg input { position: absolute; opacity: 0; width: 0; height: 0; }
  .seg label:has(input:focus-visible) { outline: 3px solid var(--blue-bg); }
  .det { font-size: 11.5px; color: var(--faint); }
  .err { font-size: 11.5px; color: var(--red); }
  .det.ok { color: var(--green); }
  .inp { width: 170px; font: inherit; font-size: 12.5px; padding: 4px 8px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); }
  .inp:focus { outline: 3px solid var(--blue-bg); border-color: var(--blue); }
</style>
