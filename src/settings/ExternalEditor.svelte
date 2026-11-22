<script lang="ts">
  import { onMount } from "svelte";
  import { detectEditors } from "../lib/ipc";
  import { settings } from "../lib/stores/settings.svelte";
  import { trySave } from "./save";
  import type { KnownEditor } from "../lib/generated/KnownEditor";

  let editors = $state<KnownEditor[]>([]);
  let detectFailed = $state(false);
  let error = $state<string | null>(null);
  let customDraft = $state<string | null>(null);
  const ready = $derived(settings.value !== null);

  function detect() {
    detectEditors()
      .then((e) => {
        editors = e;
        detectFailed = false;
      })
      .catch(() => (detectFailed = true));
  }
  onMount(detect);

  const current = $derived(settings.value?.externalEditor ?? null);
  const choice = $derived(
    customDraft !== null ? "custom" : current?.kind === "known" ? `known:${current.id}` : (current?.kind ?? "none"),
  );
  const command = $derived(customDraft ?? (current?.kind === "custom" ? current.command : ""));

  async function save(patch: unknown) {
    error = await trySave(patch);
  }
  async function pickKnown(id: string) {
    customDraft = null;
    await save({ externalEditor: { kind: "known", id } });
  }
  async function pickNone() {
    customDraft = null;
    await save({ externalEditor: { kind: "none" } });
  }
  function pickCustom() {
    customDraft = current?.kind === "custom" ? current.command : "";
  }
  async function onCommand(e: Event) {
    const value = (e.currentTarget as HTMLInputElement).value.trim();
    if (value === "") return;
    await save({ externalEditor: { kind: "custom", command: value } });
  }
</script>

<!-- An editor installed while Settings stays open is picked up when the window gets focus again. -->
<svelte:window onfocus={detect} />

<div class="field">
  <span class="k">External editor</span>
  <span class="d">Used for "Open in editor" (merge conflicts, files)</span>
  <div class="list" role="radiogroup" aria-label="External editor">
    {#each editors as ed (ed.id)}
      <label class:off={!ed.found}>
        <input type="radio" name="editor" checked={choice === `known:${ed.id}`} disabled={!ready || !ed.found} onchange={() => pickKnown(ed.id)} />
        {ed.name}
        {#if !ed.found}<span class="nf">Not found</span>{/if}
      </label>
    {/each}
    <label>
      <input type="radio" name="editor" checked={choice === "none"} disabled={!ready} onchange={pickNone} />None
    </label>
    <label>
      <input type="radio" name="editor" checked={choice === "custom"} disabled={!ready} onchange={pickCustom} />Custom command…
    </label>
    {#if choice === "custom"}
      <input class="inp mono" aria-label="Custom editor command" placeholder="code -g {'{file}'}" spellcheck="false" value={command} onchange={onCommand} />
      <span class="hint">Use {"{file}"} for the path; without it the path is appended.</span>
    {/if}
    {#if detectFailed}<span class="nf">Detection failed</span>{/if}
    {#if error}<span class="err" role="alert">{error}</span>{/if}
  </div>
</div>

<style>
  .field { display: grid; grid-template-columns: 1fr auto; gap: 4px 14px; align-items: start; padding: 10px 0; }
  .k { font-weight: 500; font-size: 12.5px; color: var(--text); }
  .d { grid-column: 1; font-size: 11.5px; color: var(--muted); }
  .list { grid-column: 2; grid-row: 1 / span 2; display: flex; flex-direction: column; gap: 4px; align-items: flex-start; font-size: 12.5px; }
  .list label { display: flex; align-items: center; gap: 6px; cursor: pointer; }
  .list label.off { opacity: 0.5; cursor: default; }
  .nf { font-size: 11.5px; color: var(--faint); }
  .hint { font-size: 11.5px; color: var(--muted); max-width: 260px; }
  .err { font-size: 11.5px; color: var(--red); }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .inp { width: 230px; font: inherit; font-size: 12.5px; padding: 4px 8px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); }
  .inp:focus { outline: 3px solid var(--blue-bg); border-color: var(--blue); }
</style>
