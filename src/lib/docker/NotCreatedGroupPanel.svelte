<script lang="ts">
  import { onMount } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import { groupAction, openInEditor } from "../ipc";
  import { groupBy } from "../stores/containers.svelte";
  import { selection } from "../stores/selection.svelte";
  import ActionOutput from "./ActionOutput.svelte";
  import { composeFileRel } from "./composeFile";
  import { actionLog, attempt, dockerOps, groupScope, runAction } from "./dockerOps.svelte";
  import { DOCKER_PATH } from "./dockerIcon";
  import OpToast from "./OpToast.svelte";
  import { closeOnOutside } from "./panelMenu";
  import { configErrorSummary } from "./rowView";

  /** Panel for a compose project found on disk that never ran; the parent re-creates it when the project changes. */
  let { repoId, project }: { repoId: RepoId; project: string } = $props();

  const repo = $derived(selection.repos.find((r) => r.id === repoId));
  const group = $derived(groupBy(repoId, project));
  const scope = $derived(groupScope(repoId, project));
  const busy = $derived(dockerOps.running(scope));
  /** Config files relative to the repo root; `null` for one outside it. */
  const files = $derived(
    (group?.configFiles ?? []).map((path) => ({ path, rel: repo ? composeFileRel(repo.root, path) : null })),
  );
  const firstRel = $derived(files[0]?.rel ?? null);

  let menuOpen = $state(false);
  const output = $derived(actionLog(scope));
  let errorOpen = $state(true);

  onMount(() => {
    const stopClosing = closeOnOutside(() => (menuOpen = false));
    return () => {
      stopClosing();
      dockerOps.dismiss(scope);
    };
  });

  function up() {
    return runAction(scope, "up", output, true, (channel) => groupAction(repoId, project, "up", channel));
  }

  function openFile() {
    menuOpen = false;
    if (firstRel) void attempt(scope, "open_in_editor", () => openInEditor(repoId, firstRel));
  }
</script>

<div class="panel">
  <header>
    <div class="hico">
      <svg class="i docker" data-icon="docker" viewBox="0 0 24 24" aria-hidden="true"><path d={DOCKER_PATH} /></svg>
    </div>
    <div class="titles">
      <div class="crumb"><b>{project}</b></div>
      <div class="substat">
        {#if group?.configError}
          <span class="pill yellow" title={configErrorSummary(group.configError)}>Invalid compose</span>
        {:else}
          <span class="pill">Not created</span>
        {/if}
        {#if files.length > 0}<span class="mono">{files.map((f) => f.rel ?? f.path).join(", ")}</span>{/if}
      </div>
    </div>
    <div class="acts">
      <button class="btn primary" disabled={busy !== null} aria-busy={busy === "up" ? "true" : undefined} onclick={() => void up()}>
        {#if busy === "up"}
          <svg class="i spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.22-8.56" /></svg>
        {:else}
          <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4v16l13-8Z" /></svg>
        {/if}
        Up
      </button>
      <button
        class="btn"
        title="More"
        aria-label="More actions"
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        disabled={busy !== null}
        onclick={(e) => {
          e.stopPropagation();
          menuOpen = !menuOpen;
        }}
      >
        <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="12" r="1" /><circle cx="12" cy="12" r="1" /><circle cx="19" cy="12" r="1" /></svg>
      </button>
    </div>
    {#if menuOpen}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div class="menu" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()}>
        <button
          role="menuitem"
          class="item"
          aria-disabled={firstRel ? undefined : "true"}
          title={firstRel ? "" : "Compose file is outside the repository"}
          onclick={() => firstRel && openFile()}
        >
          <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M15 3h6v6" /><path d="M10 14 21 3" /><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" /></svg>
          Open compose file
        </button>
      </div>
    {/if}
  </header>
  {#if output.shown}<ActionOutput lines={output.lines} bind:open={output.open} />{/if}
  <OpToast {scope} />

  <div class="body">
    {#if group?.configError}
      <ActionOutput lines={group.configError.replace(/\s+$/, "").split(/\r?\n/)} bind:open={errorOpen} />
    {:else}
      <div class="box">
        <div class="box-h">Services</div>
        {#each group?.declaredServices ?? [] as s (s)}
          <div class="svc nm">{s}</div>
        {/each}
      </div>
      <p class="muted">Not started yet. Up creates and starts the containers.</p>
    {/if}
  </div>
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
  }
  header {
    position: relative;
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border);
    min-height: 58px;
    box-sizing: border-box;
    min-width: 0;
  }
  .hico {
    width: 30px;
    height: 30px;
    border-radius: 7px;
    display: grid;
    place-items: center;
    background: var(--badge);
    color: var(--faint);
    opacity: 0.7;
    flex: none;
  }
  .hico .i {
    width: 17px;
    height: 17px;
  }
  .hico .docker {
    fill: currentColor;
    stroke: none;
  }
  .titles {
    min-width: 0;
  }
  .crumb {
    color: var(--muted);
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .crumb b {
    color: var(--text);
    font-size: 15px;
  }
  .substat {
    font-size: 12px;
    color: var(--muted);
    display: flex;
    gap: 10px;
    align-items: center;
    margin-top: 1px;
    white-space: nowrap;
    overflow: hidden;
  }
  .mono,
  .nm {
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
  }
  .mono {
    font-size: 11.5px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .pill {
    font-size: 11px;
    padding: 1px 7px;
    border-radius: 10px;
    font-weight: 600;
    background: var(--badge);
    color: var(--muted);
  }
  .pill.yellow {
    background: color-mix(in srgb, var(--yellow) 15%, transparent);
    color: var(--yellow);
  }
  .acts {
    margin-left: auto;
    display: flex;
    gap: 6px;
    align-items: center;
    flex: none;
  }
  .btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font: inherit;
    font-size: 12px;
    padding: 4px 10px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--card);
    color: var(--text);
    cursor: pointer;
  }
  .btn:hover:not(:disabled) {
    background: var(--card-hover);
  }
  .btn.primary {
    color: var(--green);
  }
  .btn:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .btn[aria-busy="true"] {
    opacity: 1;
  }
  .menu {
    position: absolute;
    right: 16px;
    top: 52px;
    background: var(--card);
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.18);
    padding: 4px;
    min-width: 200px;
    z-index: 5;
    display: flex;
    flex-direction: column;
  }
  .item {
    all: unset;
    padding: 6px 10px;
    border-radius: 5px;
    display: flex;
    gap: 8px;
    align-items: center;
    cursor: pointer;
    font-size: 12.5px;
    color: var(--text);
  }
  .item:hover:not([aria-disabled="true"]) {
    background: var(--selected);
  }
  .item[aria-disabled="true"] {
    opacity: 0.45;
    cursor: default;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 12px 16px;
  }
  .box {
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--card);
  }
  .box-h {
    padding: 8px 14px;
    border-bottom: 1px solid var(--border);
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .svc {
    padding: 7px 14px;
    border-bottom: 1px solid var(--border);
    font-size: 12.5px;
    font-weight: 600;
  }
  .svc:last-child {
    border-bottom: 0;
  }
  .muted {
    color: var(--muted);
    font-size: 12px;
  }
  .i {
    width: 14px;
    height: 14px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .spin {
    animation: dk-spin 1.2s linear infinite;
  }
  @keyframes dk-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
