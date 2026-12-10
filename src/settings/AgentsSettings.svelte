<script lang="ts">
  import { onMount } from "svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { hooksStatus } from "../lib/stores/agents.svelte";
  import { agentHooksPreview, agentHooksStatus, installAgentHooks, removeAgentHooks } from "../lib/ipc";
  import type { HooksDirStatus } from "../lib/generated/HooksDirStatus";
  import type { HooksPreview } from "../lib/generated/HooksPreview";
  import type { HooksStatus } from "../lib/generated/HooksStatus";
  import { trySave } from "./save";

  const showWarm = $derived(settings.value?.agentsShowCacheWarm ?? true);
  const showOpen = $derived(settings.value?.agentsShowOpen ?? true);
  const showDesktop = $derived(settings.value?.agentsShowDesktop ?? false);
  const showTimer = $derived(settings.value?.agentsShowCacheTimer ?? true);
  const notifyCache = $derived(settings.value?.agentsNotifyCacheExpiring ?? true);
  const notifyWaiting = $derived(settings.value?.agentsNotifyWaiting ?? false);
  const extraDirs = $derived<string[]>(settings.value?.agentsClaudeDirs ?? []);

  type Part = "list" | "claude" | "notifications";
  /** Which parts to render (Settings puts notifications in their own group); all by default. */
  let { parts }: { parts?: Part[] } = $props();
  const show = (p: Part) => !parts || parts.includes(p);

  let error = $state<string | null>(null);
  let hooksError = $state<string | null>(null);
  /** One row per watched Claude Code folder, the default one first. */
  let rows = $state<HooksDirStatus[] | null>(null);
  let preview = $state<HooksPreview | null>(null);
  /** The row whose Install… opened the dialog. */
  let previewRow = $state<HooksDirStatus | null>(null);
  let busy = $state(false);
  const openerBtns = $state<Record<string, HTMLButtonElement | undefined>>({});
  let newDir = $state("");
  let dirError = $state<string | null>(null);
  let dirWarning = $state<string | null>(null);
  let dialogEl = $state<HTMLDivElement>();
  let cancelBtn = $state<HTMLButtonElement>();
  let installBtn = $state<HTMLButtonElement>();

  $effect(() => cancelBtn?.focus());

  function closePreview() {
    const dir = previewRow?.dir;
    preview = null;
    previewRow = null;
    // A bound ref, not document.activeElement: WebKit does not focus a clicked button.
    if (dir !== undefined) openerBtns[dir]?.focus();
  }

  // Document-level while open: Escape cancels; Tab never reaches the page behind.
  function onDocKeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closePreview();
    } else if (e.key === "Tab") {
      const inside = dialogEl?.contains(document.activeElement) ?? false;
      const first = cancelBtn;
      const last = installBtn?.disabled ? cancelBtn : installBtn;
      if (!inside) {
        e.preventDefault();
        first?.focus();
      } else if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last?.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first?.focus();
      }
    }
  }

  $effect(() => {
    if (preview === null) return;
    document.addEventListener("keydown", onDocKeydown, true);
    return () => document.removeEventListener("keydown", onDocKeydown, true);
  });

  const statusText: Record<HooksStatus, string> = {
    notInstalled: "Not installed",
    installed: "Installed",
    outdated: "Outdated",
    unreadable: "settings.json is not plain JSON",
  };

  const msg = (e: unknown) => (e instanceof Error ? e.message : typeof e === "string" ? e : JSON.stringify(e));

  /** Re-reads the hooks rows; false (rows kept, error shown) when that failed. */
  async function refresh(): Promise<boolean> {
    try {
      rows = await agentHooksStatus();
      // The sidebar's install hint reads the shared store; share the fresh rows with it.
      hooksStatus.value = rows;
      return true;
    } catch (e) {
      hooksError = msg(e);
      return false;
    }
  }
  // Only the Claude Code part shows hook rows and folders; the other parts skip the IPC call.
  onMount(() => {
    if (show("claude")) void refresh();
  });

  const isFullPath = (d: string) => d.startsWith("/") || d === "~" || d.startsWith("~/");

  async function addDir() {
    const dir = newDir.trim();
    dirError = null;
    dirWarning = null;
    if (dir === "") {
      dirError = "Enter a folder path";
      return;
    }
    if (!isFullPath(dir)) {
      dirError = "Use a full path, starting with / or ~/";
      return;
    }
    if (extraDirs.includes(dir) || (rows ?? []).some((r) => r.dir === dir)) {
      dirError = "Already listed";
      return;
    }
    const before = extraDirs;
    const known = new Set((rows ?? []).map((r) => r.dir));
    const err = await trySave({ agentsClaudeDirs: [...before, dir] });
    if (err) {
      dirError = err;
      return;
    }
    newDir = "";
    // Without fresh rows nothing tells a duplicate apart: keep the saved folder.
    if (!(await refresh())) return;
    // The core drops a folder that is the same as a listed one (e.g. ~/x and its full path).
    const added = (rows ?? []).find((r) => !known.has(r.dir));
    if (rows && !added) {
      dirError = "Same folder as one already listed";
      const undo = await trySave({ agentsClaudeDirs: before });
      if (undo) dirError = undo;
      return;
    }
    if (added && !added.hasProjects) dirWarning = "No Claude Code sessions found there yet";
  }

  async function removeDir(dir: string) {
    dirError = null;
    dirWarning = null;
    const err = await trySave({ agentsClaudeDirs: extraDirs.filter((d) => d !== dir) });
    if (err) dirError = err;
    await refresh();
  }

  async function openPreview(row: HooksDirStatus) {
    hooksError = null;
    try {
      preview = await agentHooksPreview(row.dir);
      previewRow = row;
    } catch (e) {
      hooksError = msg(e);
    }
  }

  async function confirmInstall() {
    const dir = previewRow?.dir;
    if (dir === undefined) return;
    busy = true;
    try {
      await installAgentHooks(dir);
      preview = null;
      previewRow = null;
      hooksError = null;
    } catch (e) {
      preview = null;
      previewRow = null;
      hooksError = `Couldn't install: ${msg(e)}`;
    } finally {
      busy = false;
    }
    await refresh();
  }

  async function remove(dir: string) {
    busy = true;
    hooksError = null;
    try {
      await removeAgentHooks(dir);
    } catch (e) {
      hooksError = `Couldn't remove: ${msg(e)}`;
    } finally {
      busy = false;
    }
    await refresh();
  }
</script>
{#if show("list")}
<div class="field">
  <span class="k">Keep finished and waiting agents in the list</span>
  <span class="d">Working agents always stay.</span>
  <span class="v radio">
    {#each [
      { key: "agentsShowCacheWarm", on: showWarm, label: "While the prompt cache is warm" },
      { key: "agentsShowOpen", on: showOpen, label: "While still open in a terminal or editor" },
      { key: "agentsShowDesktop", on: showDesktop, label: "While active in Claude Desktop (not archived)" },
    ] as opt (opt.key)}
      <label>
        <input
          type="checkbox"
          checked={opt.on}
          onchange={async (e) => {
            const input = e.currentTarget;
            error = await trySave({ [opt.key]: input.checked });
            if (error) input.checked = opt.on;
          }} />
        {opt.label}
      </label>
    {/each}
  </span>
</div>
<label class="field">
  <span class="k">Show cache timer</span>
  <span class="d">Flame and minutes left until the prompt cache goes cold, on rows and in the panel.</span>
  <span class="v">
    <input
      type="checkbox"
      class="switch"
      aria-label="Show cache timer"
      checked={showTimer}
      onchange={async (e) => {
        const input = e.currentTarget;
        error = await trySave({ agentsShowCacheTimer: input.checked });
        if (error) input.checked = showTimer;
      }} />
  </span>
</label>
{/if}
{#if show("notifications")}
<label class="field">
  <span class="k">An agent asks a question</span>
  <span class="d">Each time an agent needs your attention or permission.</span>
  <span class="v">
    <input
      type="checkbox"
      class="switch"
      aria-label="Notify when an agent asks a question"
      checked={notifyWaiting}
      onchange={async (e) => {
        const input = e.currentTarget;
        error = await trySave({ agentsNotifyWaiting: input.checked });
        if (error) input.checked = notifyWaiting;
      }} />
  </span>
</label>
<label class="field">
  <span class="k">A waiting agent's cache has 10 minutes left</span>
  <span class="d">Once per wait, only for sessions with a 1-hour cache.</span>
  <span class="v">
    <input
      type="checkbox"
      class="switch"
      aria-label="Notify when cache is about to expire"
      checked={notifyCache}
      onchange={async (e) => {
        const input = e.currentTarget;
        error = await trySave({ agentsNotifyCacheExpiring: input.checked });
        if (error) input.checked = notifyCache;
      }} />
  </span>
</label>
{/if}
{#if error}<div class="err" role="alert">{error}</div>{/if}
{#if show("claude")}
<div class="block">
  <span class="k">Claude Code folders</span>
  <span class="d">Sessions of every folder show up. Add the folders other Claude Code setups use (their CLAUDE_CONFIG_DIR).</span>
  <ul class="dirs" aria-label="Claude Code folders">
    {#if rows?.[0]}
      <li><span class="mono path">{rows[0].dir}</span><span class="tag">default</span></li>
    {/if}
    {#each extraDirs as dir (dir)}
      <li>
        <span class="mono path">{dir}</span>
        <button class="btn" aria-label={`Remove folder ${dir}`} onclick={() => removeDir(dir)}>Remove</button>
      </li>
    {/each}
  </ul>
  <form class="add" onsubmit={(e) => { e.preventDefault(); void addDir(); }}>
    <input type="text" class="mono" aria-label="Claude Code folder" placeholder="~/.claude-work" bind:value={newDir} />
    <button class="btn" type="submit">Add</button>
  </form>
  {#if dirError}<div class="err" role="alert">{dirError}</div>{/if}
  {#if dirWarning}<div class="warn-line" role="status">{dirWarning}</div>{/if}
</div>

<div class="block">
  <span class="k">Claude Code hooks</span>
  <span class="d">Exact "needs permission" state. Adds hooks to each folder's settings.json.</span>
  {#each rows ?? [] as row (row.dir)}
    <div class="hooks-row" role="group" aria-label={`Hooks in ${row.dir}`}>
      <span class="mono path">{row.dir}</span>
      <span class="hooks">
        <span class="status" class:warn={row.status === "unreadable" || row.status === "outdated"}>{statusText[row.status]}</span>
        {#if row.status === "notInstalled" || row.status === "outdated"}
          <button class="btn" bind:this={openerBtns[row.dir]} disabled={busy} onclick={() => openPreview(row)}>{row.status === "outdated" ? "Update…" : "Install…"}</button>
        {/if}
        {#if row.status === "installed" || row.status === "outdated"}
          <button class="btn" disabled={busy} onclick={() => remove(row.dir)}>Remove</button>
        {/if}
      </span>
    </div>
  {/each}
</div>
{#if hooksError}<div class="err" role="alert">{hooksError}</div>{/if}
{/if}

{#if preview !== null && previewRow}
  <div class="backdrop">
    <div class="dialog" bind:this={dialogEl} role="dialog" aria-modal="true" aria-label="Install Claude Code hooks">
      <div class="k">Add these hooks to <span class="mono">{previewRow.settingsPath}</span>?</div>
      <pre>{preview.settings}</pre>
      <div class="k">And this section to <span class="mono">{previewRow.claudeMdPath}</span>?</div>
      <pre>{preview.claudeMd}</pre>
      <div class="actions">
        <button class="btn" bind:this={cancelBtn} onclick={closePreview}>Cancel</button>
        <button class="btn primary" bind:this={installBtn} disabled={busy} onclick={confirmInstall}>Install</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .field { display: grid; grid-template-columns: 1fr auto; gap: 4px 14px; align-items: center; padding: 10px 0; }
  .k { font-weight: 500; font-size: 12.5px; color: var(--text); }
  .d { grid-column: 1; font-size: 11.5px; color: var(--muted); }
  .v { grid-column: 2; grid-row: 1 / span 2; }
  .radio { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--text); }
  .hooks { display: flex; align-items: center; gap: 8px; }
  .block { display: flex; flex-direction: column; gap: 6px; padding: 10px 0; }
  .dirs { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .dirs li, .hooks-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 26px; }
  .path { font-size: 11.5px; color: var(--text); overflow-wrap: anywhere; }
  .tag { font-size: 11px; color: var(--muted); }
  .add { display: flex; gap: 8px; }
  .add input { flex: 1; min-width: 0; font-size: 11.5px; }
  .warn-line { font-size: 11.5px; color: var(--muted); }
  .status { font-size: 11.5px; color: var(--muted); }
  .status.warn { color: var(--red); }
  .err { font-size: 11.5px; color: var(--red); padding-bottom: 6px; }
  .mono { font-family: var(--mono, monospace); }
  .backdrop { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.4); display: grid; place-items: center; z-index: 10; }
  .dialog { background: var(--window); border: 1px solid var(--border); border-radius: 8px; padding: 16px; width: min(560px, 90vw); display: flex; flex-direction: column; gap: 10px; }
  pre { margin: 0; max-height: 50vh; overflow: auto; padding: 8px; font-size: 11px; background: var(--bg, rgba(127, 127, 127, 0.12)); border-radius: 6px; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
