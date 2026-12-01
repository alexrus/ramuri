<script lang="ts">
  import { tick } from "svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { trySave } from "./save";
  import { dragReorder } from "../lib/sidebar/dragReorder";
  import type { FileGroup } from "../lib/generated/FileGroup";

  // Mirrors the Rust bounds for `fileGroupsCollapseThreshold`.
  const MIN_THRESHOLD = 1;
  const MAX_THRESHOLD = 999;

  const threshold = $derived(settings.value?.fileGroupsCollapseThreshold ?? 10);
  const groups = $derived<FileGroup[]>(settings.value?.fileGroups ?? []);
  // The last group (`Source`) is the catch-all: renamable, never draggable or deletable.
  const lastIndex = $derived(groups.length - 1);
  let error = $state<string | null>(null);
  // Editing before the settings load would patch an empty list and wipe the defaults.
  const ready = $derived(settings.value !== null);
  const drafts = $state<Record<number, string>>({});

  /** Resolves to true when the patch was saved. */
  async function commit(patch: unknown, reset?: () => void): Promise<boolean> {
    error = await trySave(patch);
    if (error) reset?.();
    return error === null;
  }

  function save(next: FileGroup[], reset?: () => void): Promise<boolean> {
    return commit({ fileGroups: next }, reset);
  }

  function onThresholdChange(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const raw = input.value.trim();
    const n = Number(raw);
    if (raw === "" || !Number.isFinite(n)) {
      input.value = String(threshold);
      return;
    }
    const clamped = Math.min(MAX_THRESHOLD, Math.max(MIN_THRESHOLD, Math.round(n)));
    input.value = String(clamped);
    void commit({ fileGroupsCollapseThreshold: clamped }, () => (input.value = String(threshold)));
  }

  function rename(i: number, e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const name = input.value.trim();
    if (name === "") {
      input.value = groups[i].name;
      return;
    }
    save(
      groups.map((g, j) => (j === i ? { ...g, name } : g)),
      () => (input.value = groups[i].name),
    );
  }

  function removePattern(i: number, p: number) {
    save(groups.map((g, j) => (j === i ? { ...g, patterns: g.patterns.filter((_, k) => k !== p) } : g)));
  }

  function addPattern(i: number) {
    const value = (drafts[i] ?? "").trim();
    drafts[i] = "";
    if (value === "") return;
    save(groups.map((g, j) => (j === i ? { ...g, patterns: [...g.patterns, value] } : g)));
  }

  function deleteGroup(i: number) {
    save(groups.filter((_, j) => j !== i));
  }

  function addGroup() {
    if (!ready) return;
    const next = [...groups];
    next.splice(Math.max(0, lastIndex), 0, { name: "New group", patterns: [] });
    save(next);
  }

  function onDrop(moved: number, k: number): Promise<boolean> {
    const rest = groups.filter((_, j) => j !== moved);
    rest.splice(k, 0, groups[moved]);
    return save(rest);
  }

  let announcement = $state("");
  let listEl: HTMLElement | undefined;
  // `groups` changes only after the save round trip; a second move before that would use the stale order.
  let moving = false;

  async function onGripKey(i: number, e: KeyboardEvent) {
    const to = e.key === "ArrowUp" ? i - 1 : e.key === "ArrowDown" ? i + 1 : null;
    if (to === null) return;
    e.preventDefault();
    if (moving || to < 0 || to >= lastIndex) return;
    const name = groups[i].name;
    moving = true;
    try {
      if (!(await onDrop(i, to))) return;
    } finally {
      moving = false;
    }
    announcement = `Moved ${name} to position ${to + 1}`;
    await tick();
    listEl?.querySelectorAll<HTMLElement>(".grip")[to]?.focus();
  }

  // Ids are indexes of the draggable groups (everything but the catch-all).
  const dragIds = () => groups.slice(0, Math.max(0, lastIndex)).map((_, i) => i);
</script>

<div class="field">
  <span class="k">Auto-collapse</span>
  <span class="d">Groups with more than this many files start collapsed in Changes and Staged</span>
  <span class="v num">
    <input
      class="inp"
      type="text"
      inputmode="numeric"
      aria-label="Auto-collapse threshold"
      value={threshold}
      disabled={!ready}
      onchange={onThresholdChange} />
    files
  </span>
</div>

<div class="grps" bind:this={listEl} use:dragReorder={{ ids: dragIds, onDrop }}>
  {#each groups as g, i (i)}
    {@const locked = i === lastIndex}
    <div class="grp" class:locked data-repo-id={locked ? undefined : i}>
      {#if locked}
        <span class="grip" title="Always last">⏤</span>
      {:else}
        <button
          type="button"
          class="grip"
          title="Drag to reorder, or use the arrow keys"
          aria-label={`Move ${g.name}`}
          onkeydown={(e) => onGripKey(i, e)}>⠿</button>
      {/if}
      <input
        class="inp g-name"
        aria-label={`Group name ${g.name}`}
        value={g.name}
        disabled={!ready}
        spellcheck="false"
        onchange={(e) => rename(i, e)} />
      {#if locked}
        <span class="chips muted">Files matching no group · always last</span>
        <span></span>
      {:else}
        <span class="chips">
          {#each g.patterns as p, pi (pi)}
            <span class="chip mono">{p}<button
                type="button"
                data-no-drag
                aria-label={`Remove pattern ${p} from ${g.name}`}
                onclick={() => removePattern(i, pi)}>×</button></span>
          {/each}
          <input
            class="chip-add mono"
            placeholder="+ pattern"
            spellcheck="false"
            aria-label={`Add pattern to ${g.name}`}
            bind:value={drafts[i]}
            disabled={!ready}
            onkeydown={(e) => e.key === "Enter" && addPattern(i)}
            onblur={() => addPattern(i)} />
        </span>
        <button
          type="button"
          class="g-del"
          data-no-drag
          title="Delete group"
          aria-label={`Delete group ${g.name}`}
          onclick={() => deleteGroup(i)}>×</button>
      {/if}
    </div>
  {/each}
</div>
<p class="sr-only" aria-live="polite">{announcement}</p>
<div class="grps-f">
  {#if error}<div class="err" role="alert">{error}</div>{/if}
  <button type="button" class="btn" disabled={!ready} onclick={addGroup}>Add group</button>
</div>

<style>
  .field { display: grid; grid-template-columns: 1fr auto; gap: 4px 14px; align-items: center; padding: 10px 0; }
  .k { font-weight: 500; font-size: 12.5px; color: var(--text); }
  .d { grid-column: 1; font-size: 11.5px; color: var(--muted); }
  .v { grid-column: 2; grid-row: 1 / span 2; }
  .num { display: inline-flex; align-items: center; gap: 6px; font-size: 12.5px; color: var(--text); }
  .inp { font: inherit; font-size: 12.5px; padding: 4px 8px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); }
  .num .inp { width: 52px; text-align: right; }
  .inp:focus { outline: 3px solid var(--blue-bg); border-color: var(--blue); }
  .grps { position: relative; border-top: 1px solid var(--border); padding: 6px 8px; display: flex; flex-direction: column; gap: 2px; }
  .grp { display: grid; grid-template-columns: 18px 120px 1fr 24px; gap: 8px; align-items: start; padding: 6px; border-radius: 7px; }
  .grp:hover { background: var(--card-hover); }
  .grip { color: var(--faint); cursor: grab; padding-top: 5px; font-size: 12px; -webkit-user-select: none; user-select: none; }
  button.grip { border: 0; background: transparent; font: inherit; font-size: 12px; line-height: inherit; text-align: left; }
  button.grip:focus-visible { outline: 3px solid var(--blue-bg); border-radius: 4px; }
  .sr-only { position: absolute; width: 1px; height: 1px; margin: -1px; padding: 0; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; border: 0; }
  .grp.locked .grip { cursor: default; }
  .g-name { width: 100%; box-sizing: border-box; }
  .chips { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; padding-top: 2px; font-size: 12px; }
  .chips.muted { color: var(--muted); }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .chip { font-size: 11.5px; padding: 2px 4px 2px 7px; border-radius: 5px; background: var(--blue-bg); color: var(--text); display: inline-flex; gap: 4px; align-items: center; }
  .chip button { border: 0; background: transparent; color: var(--muted); cursor: pointer; padding: 0 2px; font: inherit; }
  .chip button:hover { color: var(--red); }
  .chip-add { width: 90px; font-size: 11.5px; border: 1px dashed var(--border-strong); border-radius: 5px; padding: 2px 6px; background: transparent; color: var(--text); }
  .chip-add:focus { outline: none; border-style: solid; border-color: var(--blue); }
  .g-del { border: 0; background: transparent; margin-top: 2px; color: var(--faint); cursor: pointer; font: inherit; }
  .g-del:hover { color: var(--red); }
  .err { font-size: 11.5px; color: var(--red); padding-bottom: 6px; }
  .grps-f { padding: 4px 14px 12px; }
  .btn { font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
</style>
