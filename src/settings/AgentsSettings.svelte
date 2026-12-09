<script lang="ts">
  import { onMount } from "svelte";
  import { settings } from "../lib/stores/settings.svelte";
  import { agentHooksPreview, agentHooksStatus, installAgentHooks, removeAgentHooks } from "../lib/ipc";
  import type { HooksDirStatus } from "../lib/generated/HooksDirStatus";
  import type { HooksPreview } from "../lib/generated/HooksPreview";
  import { trySave } from "./save";

  const showWarm = $derived(settings.value?.agentsShowCacheWarm ?? true);
  const showOpen = $derived(settings.value?.agentsShowOpen ?? true);
  const showDesktop = $derived(settings.value?.agentsShowDesktop ?? false);
  const showTimer = $derived(settings.value?.agentsShowCacheTimer ?? true);
  const notifyCache = $derived(settings.value?.agentsNotifyCacheExpiring ?? true);
  const notifyWaiting = $derived(settings.value?.agentsNotifyWaiting ?? false);
  type Tool = HooksDirStatus["tool"];
  const TOOL_NAME: Record<Tool, string> = { claude: "Claude Code", codex: "Codex" };
  const extraClaudeDirs = $derived<string[]>(settings.value?.agentsClaudeDirs ?? []);
  const extraCodexDirs = $derived<string[]>(settings.value?.agentsCodexDirs ?? []);
  const extraDirs = (tool: Tool): string[] => (tool === "codex" ? extraCodexDirs : extraClaudeDirs);
  const dirsKey = (tool: Tool) => (tool === "codex" ? "agentsCodexDirs" : "agentsClaudeDirs");
  const defaultRow = (tool: Tool) => rows?.find((r) => r.tool === tool);

  let error = $state<string | null>(null);
  let hooksError = $state<string | null>(null);
  /** One row per watched Claude Code folder, then per Codex home; each tool's default first. */
  let rows = $state<HooksDirStatus[] | null>(null);
  let preview = $state<HooksPreview | null>(null);
  /** The row whose Install… opened the dialog. */
  let previewRow = $state<HooksDirStatus | null>(null);
  let busy = $state(false);
  const openerBtns = $state<Record<string, HTMLButtonElement | undefined>>({});
  let newDir = $state<Record<Tool, string>>({ claude: "", codex: "" });
  /** Error and warning of the last add/remove; shown under the list of the tool they belong to. */
  let dirNote = $state<{ tool: Tool; error: string | null; warning: string | null } | null>(null);
  const setNote = (tool: Tool, error: string | null, warning: string | null = null) => (dirNote = { tool, error, warning });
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

  const statusText = (row: HooksDirStatus): string =>
    row.status === "unreadable"
      ? row.tool === "codex" ? "config.toml is not valid TOML" : "settings.json is not plain JSON"
      : { notInstalled: "Not installed", installed: "Installed", outdated: "Outdated" }[row.status];

  const msg = (e: unknown) => (e instanceof Error ? e.message : typeof e === "string" ? e : JSON.stringify(e));

  /** Re-reads the hooks rows; false (rows kept, error shown) when that failed. */
  async function refresh(): Promise<boolean> {
    try {
      rows = await agentHooksStatus();
      return true;
    } catch (e) {
      hooksError = msg(e);
      return false;
    }
  }
  onMount(refresh);

  const isFullPath = (d: string) => d.startsWith("/") || d === "~" || d.startsWith("~/");

  async function addDir(tool: Tool) {
    const dir = newDir[tool].trim();
    dirNote = null;
    if (dir === "") return setNote(tool, "Enter a folder path");
    if (!isFullPath(dir)) return setNote(tool, "Use a full path, starting with / or ~/");
    const mine = (rows ?? []).filter((r) => r.tool === tool);
    if (extraDirs(tool).includes(dir) || mine.some((r) => r.dir === dir)) return setNote(tool, "Already listed");
    const before = extraDirs(tool);
    const known = new Set(mine.map((r) => r.dir));
    const err = await trySave({ [dirsKey(tool)]: [...before, dir] });
    if (err) return setNote(tool, err);
    newDir[tool] = "";
    // Without fresh rows nothing tells a duplicate apart: keep the saved folder.
    if (!(await refresh())) return;
    // The core drops a folder that is the same as a listed one (e.g. ~/x and its full path).
    const added = (rows ?? []).find((r) => r.tool === tool && !known.has(r.dir));
    if (rows && !added) {
      const undo = await trySave({ [dirsKey(tool)]: before });
      setNote(tool, undo ?? "Same folder as one already listed");
      return;
    }
    if (added && !added.hasSessions) setNote(tool, null, `No ${TOOL_NAME[tool]} sessions found there yet`);
  }

  async function removeDir(tool: Tool, dir: string) {
    dirNote = null;
    const err = await trySave({ [dirsKey(tool)]: extraDirs(tool).filter((d) => d !== dir) });
    if (err) setNote(tool, err);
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

<div class="field">
  <span class="k">Show finished and waiting agents</span>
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
      aria-label="Show cache timer"
      checked={showTimer}
      onchange={async (e) => {
        const input = e.currentTarget;
        error = await trySave({ agentsShowCacheTimer: input.checked });
        if (error) input.checked = showTimer;
      }} />
  </span>
</label>

<label class="field">
  <span class="k">Notify when a waiting agent's cache has 10 minutes left</span>
  <span class="d">One macOS notification per wait, only for sessions with a 1-hour cache.</span>
  <span class="v">
    <input
      type="checkbox"
      aria-label="Notify when cache is about to expire"
      checked={notifyCache}
      onchange={async (e) => {
        const input = e.currentTarget;
        error = await trySave({ agentsNotifyCacheExpiring: input.checked });
        if (error) input.checked = notifyCache;
      }} />
  </span>
</label>

<label class="field">
  <span class="k">Notify me when an agent asks a question</span>
  <span class="d">One macOS notification each time an agent needs your attention or permission.</span>
  <span class="v">
    <input
      type="checkbox"
      aria-label="Notify when an agent asks a question"
      checked={notifyWaiting}
      onchange={async (e) => {
        const input = e.currentTarget;
        error = await trySave({ agentsNotifyWaiting: input.checked });
        if (error) input.checked = notifyWaiting;
      }} />
  </span>
</label>
{#if error}<div class="err" role="alert">{error}</div>{/if}

{#snippet dirsBlock(tool: Tool, title: string, desc: string, listLabel: string, inputLabel: string, addLabel: string, placeholder: string)}
  {@const def = defaultRow(tool)}
  <div class="block">
    <span class="k">{title}</span>
    <span class="d">{desc}</span>
    <ul class="dirs" aria-label={listLabel}>
      {#if def}
        <li>
          <span class="mono path">{def.dir}</span><span class="tag">default</span>
          {#if !def.hasSessions && tool === "codex"}<span class="warn-line">No Codex sessions found there yet</span>{/if}
        </li>
      {/if}
      {#each extraDirs(tool) as dir (dir)}
        <li>
          <span class="mono path">{dir}</span>
          <button class="btn" aria-label={`Remove folder ${dir}`} onclick={() => removeDir(tool, dir)}>Remove</button>
        </li>
      {/each}
    </ul>
    <form class="add" onsubmit={(e) => { e.preventDefault(); void addDir(tool); }}>
      <input type="text" class="mono" aria-label={inputLabel} {placeholder} bind:value={newDir[tool]} />
      <button class="btn" type="submit" aria-label={addLabel === "Add" ? undefined : addLabel}>Add</button>
    </form>
    {#if dirNote?.tool === tool && dirNote.error}<div class="err" role="alert">{dirNote.error}</div>{/if}
    {#if dirNote?.tool === tool && dirNote.warning}<div class="warn-line" role="status">{dirNote.warning}</div>{/if}
  </div>
{/snippet}

{@render dirsBlock("claude", "Claude Code folders", "Sessions of every folder show up. Add the folders other Claude Code setups use (their CLAUDE_CONFIG_DIR).", "Claude Code folders", "Claude Code folder", "Add", "~/.claude-work")}
{@render dirsBlock("codex", "Codex homes", "Sessions of every home show up. Add the homes other Codex setups use (their CODEX_HOME).", "Codex homes", "Codex home", "Add Codex home", "~/.codex-work")}

<div class="block">
  <span class="k">Agent hooks</span>
  <span class="d">Exact "needs permission" state. Adds hooks to each folder's settings.json (Claude Code) or home's config.toml (Codex).</span>
  {#each rows ?? [] as row (`${row.tool}:${row.dir}`)}
    <div class="hooks-row" role="group" aria-label={`Hooks in ${row.dir}`}>
      <span class="mono path">{row.dir}</span>
      <span class="hooks">
        <span class="tag">{TOOL_NAME[row.tool]}</span>
        <span class="status" class:warn={row.status === "unreadable" || row.status === "outdated"}>{statusText(row)}</span>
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

{#if preview !== null && previewRow}
  <div class="backdrop">
    <div class="dialog" bind:this={dialogEl} role="dialog" aria-modal="true" aria-label={`Install ${TOOL_NAME[previewRow.tool]} hooks`}>
      <div class="k">Add these hooks to <span class="mono">{previewRow.configPath}</span>?</div>
      <pre>{preview.config}</pre>
      <div class="k">And this section to <span class="mono">{previewRow.instructionsPath}</span>?</div>
      <pre>{preview.instructions}</pre>
      {#if previewRow.tool === "codex"}<div class="d">Codex may ask you once to trust the new hooks.</div>{/if}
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
