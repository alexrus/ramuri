<script lang="ts">
  import { settings } from "../lib/stores/settings.svelte";
  import { trySave } from "./save";

  // Mirror the Rust `FONT_SIZE_*` consts.
  const MIN_FONT_SIZE = 7;
  const MAX_FONT_SIZE = 20;
  const DEFAULT_FONT_SIZE = 13;
  const fontSizes = Array.from({ length: MAX_FONT_SIZE - MIN_FONT_SIZE + 1 }, (_, i) => MIN_FONT_SIZE + i);

  // Mirrors the Rust bounds for `activityWindowDays`.
  const MIN_ACTIVITY_DAYS = 1;
  const MAX_ACTIVITY_DAYS = 30;

  const themes = [
    { value: "system", label: "System" },
    { value: "light", label: "Light" },
    { value: "dark", label: "Dark" },
  ] as const;

  const sidebarStyles = [
    { value: "list", label: "List" },
    { value: "blocks", label: "Blocks" },
  ] as const;

  const theme = $derived(settings.value?.theme ?? "system");
  const sidebarStyle = $derived(settings.value?.sidebarStyle ?? "list");
  const days = $derived(settings.value?.activityWindowDays ?? 2);
  const lineWrap = $derived(settings.value?.lineWrap ?? true);
  const fontSize = $derived(settings.value?.fontSize ?? DEFAULT_FONT_SIZE);

  type Field = "theme" | "size" | "sidebar" | "activity" | "wrap";
  /** Which rows to render (Settings spreads them over several groups); all by default. */
  let { fields }: { fields?: Field[] } = $props();
  const show = (f: Field) => !fields || fields.includes(f);

  let error = $state<string | null>(null);

  async function onFontSize(e: Event) {
    const select = e.currentTarget as HTMLSelectElement;
    error = await trySave({ fontSize: Number(select.value) });
    if (error) select.value = String(fontSize);
  }

  async function onDaysChange(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const raw = input.value.trim();
    const n = Number(raw);
    if (raw === "" || !Number.isFinite(n)) {
      input.value = String(days);
      return;
    }
    const clamped = Math.min(MAX_ACTIVITY_DAYS, Math.max(MIN_ACTIVITY_DAYS, Math.round(n)));
    input.value = String(clamped);
    error = await trySave({ activityWindowDays: clamped });
    if (error) input.value = String(days);
  }
</script>

{#if show("theme")}
<div class="field">
  <span class="k">Theme</span>
  <span class="d">System follows macOS appearance</span>
  <span class="v seg">
    {#each themes as t (t.value)}
      <button
        type="button"
        class:on={theme === t.value}
        aria-pressed={theme === t.value}
        onclick={async () => (error = await trySave({ theme: t.value }))}>{t.label}</button>
    {/each}
  </span>
</div>
{/if}
{#if show("size")}
<div class="field">
  <span class="k">Text size</span>
  <span class="d">Scales the whole interface</span>
  <select class="v sel" aria-label="Text size" value={String(fontSize)} onchange={onFontSize}>
    {#each fontSizes as px (px)}
      <option value={String(px)}>{px} px{px === DEFAULT_FONT_SIZE ? " (default)" : ""}</option>
    {/each}
  </select>
</div>
{/if}
{#if show("sidebar")}
<div class="field">
  <span class="k">Sidebar style</span>
  <span class="d">List is a plain source list; Blocks groups each repo</span>
  <span class="v seg">
    {#each sidebarStyles as st (st.value)}
      <button
        type="button"
        class:on={sidebarStyle === st.value}
        aria-pressed={sidebarStyle === st.value}
        onclick={async () => (error = await trySave({ sidebarStyle: st.value }))}>{st.label}</button>
    {/each}
  </span>
</div>
{/if}
{#if show("activity")}
<div class="field">
  <span class="k">Activity window</span>
  <span class="d">A repo stays active this long after your last change or Git action. Only active repos auto-fetch.</span>
  <span class="v num">
    <input
      class="inp"
      type="text"
      inputmode="numeric"
      aria-label="Activity window days"
      value={days}
      onchange={onDaysChange} />
    days
  </span>
</div>
{/if}
{#if show("wrap")}
<div class="field">
  <span class="k">Line wrapping</span>
  <span class="d">Wrap long lines in diffs and conflicts. Option+Z toggles it until you quit.</span>
  <span class="v">
    <input
      type="checkbox"
      class="switch"
      aria-label="Line wrapping"
      checked={lineWrap}
      onchange={async (e) => {
        const input = e.currentTarget;
        error = await trySave({ lineWrap: input.checked });
        if (error) input.checked = lineWrap;
      }} />
  </span>
</div>
{/if}
{#if error}<div class="err" role="alert">{error}</div>{/if}

<style>
  .field { display: grid; grid-template-columns: 1fr auto; gap: 4px 14px; align-items: center; padding: 10px 0; }
  .field + .field { border-top: 1px solid var(--border); }
  .k { font-weight: 500; font-size: 12.5px; color: var(--text); }
  .sel { font: inherit; font-size: 12.5px; padding: 4px 8px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); }
  .d { grid-column: 1; font-size: 11.5px; color: var(--muted); }
  .v { grid-column: 2; grid-row: 1 / span 2; }
  .seg { display: inline-flex; border: 1px solid var(--border); border-radius: 7px; overflow: hidden; }
  .seg button { border: 0; background: transparent; color: var(--muted); padding: 4px 10px; font: inherit; font-size: 12.5px; cursor: pointer; }
  .seg button.on { background: var(--blue); color: #fff; }
  .num { display: inline-flex; align-items: center; gap: 6px; font-size: 12.5px; color: var(--text); }
  .inp { width: 52px; text-align: right; font: inherit; font-size: 12.5px; padding: 4px 8px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); }
  .err { font-size: 11.5px; color: var(--red); padding-bottom: 6px; }
  .inp:focus { outline: 3px solid var(--blue-bg); border-color: var(--blue); }
</style>
