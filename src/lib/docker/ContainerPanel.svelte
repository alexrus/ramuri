<script lang="ts">
  import { onMount } from "svelte";
  import type { ContainerAction } from "../generated/ContainerAction";
  import type { ContainerInfo } from "../generated/ContainerInfo";
  import type { ContainerKey } from "../generated/ContainerKey";
  import type { LogTarget } from "../generated/LogTarget";
  import type { RepoId } from "../generated/RepoId";
  import { containerAction, openContainerShell } from "../ipc";
  import { containerByKey, groupBy } from "../stores/containers.svelte";
  import { select, selection } from "../stores/selection.svelte";
  import ActionOutput from "./ActionOutput.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { ActionLog, containerScope, dockerOps } from "./dockerOps.svelte";
  import { execCommand, headerButtons, menuItems, since, type HeaderButton, type MenuItem } from "./headerView";
  import InspectView from "./InspectView.svelte";
  import LogView from "./LogView.svelte";
  import OpToast from "./OpToast.svelte";
  import { containerRowView } from "./rowView";

  /** One panel per container: the parent re-creates it when the key changes. */
  let { repoId, key }: { repoId: RepoId; key: ContainerKey } = $props();

  const BUTTON_LABEL: Record<HeaderButton, string> = { start: "Start", restart: "Restart", stop: "Stop", unpause: "Unpause" };
  const MENU_LABEL: Record<MenuItem["id"], string> = {
    pause: "Pause",
    recreate: "Recreate",
    rebuild: "Rebuild & recreate",
    shell: "Open shell in new terminal",
    copyId: "Copy container ID",
    copyExec: "Copy docker exec command",
    remove: "Remove container…",
  };
  const MENU_HINT: Partial<Record<MenuItem["id"], string>> = {
    recreate: "up --force-recreate",
    rebuild: "up --build",
  };
  /** Actions whose command output is worth showing as it runs. */
  const LONG: ContainerAction[] = ["recreate", "rebuild"];

  const repo = $derived(selection.repos.find((r) => r.id === repoId));
  const c = $derived(containerByKey(repoId, key));
  const group = $derived(groupBy(repoId, key.project));
  const scope = $derived(containerScope(repoId, key));
  const busy = $derived(dockerOps.running(scope));
  const view = $derived(c ? containerRowView(c) : null);
  const items = $derived(c && group ? menuItems(c, group) : []);
  const buttons = $derived(c ? headerButtons(c) : []);
  /** A menu action runs: the ⋯ button shows the spinner. */
  const menuBusy = $derived(busy !== null && !buttons.includes(busy as HeaderButton));
  const logTarget = $derived<LogTarget>({ kind: "container", repo: repoId, key });

  let tab = $state<"logs" | "inspect">("logs");
  let menuOpen = $state(false);
  let confirmRemove = $state(false);
  let revealed = $state(false);
  let showOutput = $state(false);
  const output = new ActionLog();
  let now = $state(Date.now());

  onMount(() => {
    const tick = setInterval(() => (now = Date.now()), 30_000);
    const closeMenu = () => (menuOpen = false);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && closeMenu();
    window.addEventListener("click", closeMenu);
    window.addEventListener("keydown", onKey);
    return () => {
      clearInterval(tick);
      window.removeEventListener("click", closeMenu);
      window.removeEventListener("keydown", onKey);
      dockerOps.dismiss(scope);
    };
  });

  function pill(ci: ContainerInfo): { text: string; tone: string } {
    switch (ci.state) {
      case "running":
        return { text: "running", tone: "green" };
      case "unhealthy":
      case "starting":
        return { text: ci.state, tone: "yellow" };
      case "paused":
      case "stopped":
        return { text: ci.state, tone: "grey" };
      case "error":
        return { text: ci.exitCode !== null ? `exited ${ci.exitCode}` : "exited", tone: "red" };
    }
  }

  async function act(action: ContainerAction) {
    menuOpen = false;
    const long = LONG.includes(action);
    if (long) showOutput = true;
    const channel = long ? output.channel() : undefined;
    const err = await dockerOps.run(scope, action, () => containerAction(repoId, key, action, channel));
    if (err) {
      showOutput = true;
      output.append(`${err.detail}\n`);
    }
  }

  async function openShell() {
    try {
      const terminalId = await openContainerShell(repoId, key);
      await select({ kind: "terminal", repoId, terminalId });
    } catch (e) {
      console.error("open_container_shell failed", e);
      dockerOps.fail(scope, e);
    }
  }

  function copy(text: string) {
    void navigator.clipboard?.writeText(text).catch((e) => console.error("clipboard write failed", e));
  }

  function onMenu(item: MenuItem) {
    if (item.disabled || !c) return;
    menuOpen = false;
    switch (item.id) {
      case "pause":
      case "recreate":
      case "rebuild":
        void act(item.id);
        break;
      case "shell":
        void openShell();
        break;
      case "copyId":
        copy(c.id);
        break;
      case "copyExec":
        copy(execCommand(c));
        break;
      case "remove":
        confirmRemove = true;
        break;
    }
  }

  function onRemoveConfirmed() {
    confirmRemove = false;
    void act("remove");
  }
</script>

<div class="panel">
  <header>
    {#if c && view}
      {@const p = pill(c)}
      <div class="hico {view.tone}">
        <svg class="i" class:spin={view.icon === "spin"} viewBox="0 0 24 24" aria-hidden="true">
          {#if view.icon === "box"}
            <path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z" /><path d="m3.3 7 8.7 5 8.7-5" /><path d="M12 22V12" />
          {:else if view.icon === "boxX"}
            <circle cx="12" cy="12" r="9" /><path d="m15 9-6 6" /><path d="m9 9 6 6" />
          {:else if view.icon === "warn"}
            <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3" /><path d="M12 9v4" /><path d="M12 17h.01" />
          {:else if view.icon === "spin"}
            <path d="M21 12a9 9 0 1 1-6.22-8.56" />
          {:else}
            <rect x="6" y="5" width="4" height="14" rx="1" /><rect x="14" y="5" width="4" height="14" rx="1" />
          {/if}
        </svg>
      </div>
      <div class="titles">
        <div class="crumb">{repo?.name ?? ""} / {key.project} / <b>{c.display}</b></div>
        <div class="substat">
          <span class="pill {p.tone}">{p.text}</span>
          {#if c.health && c.health !== c.state}<span>{c.health}</span>{/if}
          {#if since(c, now)}<span>{since(c, now)}</span>{/if}
          <span class="mono">{c.name}</span>
        </div>
      </div>
      <div class="acts">
        {#each buttons as b (b)}
          <button
            class="btn"
            class:primary={b === "start"}
            class:danger={b === "stop"}
            disabled={busy !== null}
            aria-busy={busy === b ? "true" : undefined}
            onclick={() => void act(b)}
          >
            {#if busy === b}
              <svg class="i spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.22-8.56" /></svg>
            {:else if b === "start"}
              <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4v16l13-8Z" /></svg>
            {:else if b === "restart"}
              <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M3 12a9 9 0 1 0 3-6.7L3 8" /><path d="M3 3v5h5" /></svg>
            {:else if b === "stop"}
              <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="5" width="14" height="14" rx="2" /></svg>
            {:else}
              <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4v16l13-8Z" /></svg>
            {/if}
            {BUTTON_LABEL[b]}
          </button>
        {/each}
        <button
          class="btn"
          title="More"
          aria-label="More actions"
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          aria-busy={menuBusy ? "true" : undefined}
          disabled={busy !== null}
          onclick={(e) => {
            e.stopPropagation();
            menuOpen = !menuOpen;
          }}
        >
          {#if menuBusy}
            <svg class="i spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.22-8.56" /></svg>
          {:else}
            <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="12" r="1" /><circle cx="12" cy="12" r="1" /><circle cx="19" cy="12" r="1" /></svg>
          {/if}
        </button>
      </div>
      {#if menuOpen}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div class="menu" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()}>
          {#each items as item (item.id)}
            {#if item.id === "shell" || item.id === "remove"}<div class="sep" role="separator"></div>{/if}
            <button
              role="menuitem"
              class="item"
              class:danger={item.id === "remove"}
              aria-disabled={item.disabled ? "true" : undefined}
              title={item.disabled ?? ""}
              onclick={() => onMenu(item)}
            >
              {#if item.id === "pause"}
                <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect x="6" y="5" width="4" height="14" rx="1" /><rect x="14" y="5" width="4" height="14" rx="1" /></svg>
              {:else if item.id === "recreate" || item.id === "rebuild"}
                <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M3 12a9 9 0 1 0 3-6.7L3 8" /><path d="M3 3v5h5" /></svg>
              {:else if item.id === "shell"}
                <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m4 17 6-6-6-6" /><path d="M12 19h8" /></svg>
              {:else if item.id === "remove"}
                <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M18 6 6 18" /><path d="m6 6 12 12" /></svg>
              {:else}
                <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect x="9" y="9" width="13" height="13" rx="2" /><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" /></svg>
              {/if}
              {MENU_LABEL[item.id]}
              {#if MENU_HINT[item.id]}<span class="hint">{MENU_HINT[item.id]}</span>{/if}
            </button>
          {/each}
        </div>
      {/if}
    {:else}
      <div class="crumb">{repo?.name ?? ""} / {key.project} / <b>{key.service}{key.number > 1 ? `-${key.number}` : ""}</b></div>
    {/if}
  </header>
  {#if showOutput}<ActionOutput lines={output.lines} />{/if}
  <OpToast {scope} />
  <div class="tabbar" role="tablist">
    <button role="tab" aria-selected={tab === "logs"} class:on={tab === "logs"} onclick={() => (tab = "logs")}>Logs</button>
    <button role="tab" aria-selected={tab === "inspect"} class:on={tab === "inspect"} onclick={() => (tab = "inspect")}>Inspect</button>
  </div>
  <!-- Logs stay mounted while Inspect is shown, so the stream and the view survive a tab switch. -->
  <div class="pane" class:hidden={tab !== "logs"} role="tabpanel"><LogView target={logTarget} /></div>
  {#if tab === "inspect"}
    <div class="pane" role="tabpanel"><InspectView {repoId} {key} bind:revealed /></div>
  {/if}
</div>

{#if confirmRemove && c}
  <ConfirmDialog
    title="Remove {c.display}?"
    body="The container is deleted. Its image and volumes stay."
    confirmLabel="Remove"
    onCancel={() => (confirmRemove = false)}
    onConfirm={onRemoveConfirmed}
  />
{/if}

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
    color: var(--muted);
    flex: none;
  }
  .hico .i {
    width: 17px;
    height: 17px;
  }
  .hico.running {
    color: var(--green);
  }
  .hico.warn,
  .hico.busy {
    color: var(--yellow);
  }
  .hico.error {
    color: var(--red);
  }
  .hico.stopped {
    color: var(--faint);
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
  .mono {
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 11.5px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .pill {
    font-size: 11px;
    padding: 1px 7px;
    border-radius: 10px;
    font-weight: 600;
  }
  .pill.green {
    background: color-mix(in srgb, var(--green) 15%, transparent);
    color: var(--green);
  }
  .pill.red {
    background: color-mix(in srgb, var(--red) 15%, transparent);
    color: var(--red);
  }
  .pill.grey {
    background: var(--badge);
    color: var(--muted);
  }
  .pill.yellow {
    background: color-mix(in srgb, var(--yellow) 18%, transparent);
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
  .btn.danger {
    color: var(--red);
  }
  .btn.primary {
    background: var(--blue);
    border-color: var(--blue);
    color: #fff;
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
    min-width: 230px;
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
  .item.danger {
    color: var(--red);
  }
  .sep {
    height: 1px;
    background: var(--border);
    margin: 4px 2px;
  }
  .hint {
    margin-left: auto;
    padding-left: 12px;
    color: var(--faint);
    font-size: 11px;
  }
  .tabbar {
    display: flex;
    gap: 2px;
    background: var(--badge);
    padding: 2px;
    border-radius: 7px;
    margin: 10px 16px 0;
    align-self: flex-start;
    flex: none;
  }
  .tabbar button {
    border: 0;
    background: transparent;
    color: var(--muted);
    font: inherit;
    font-size: 12.5px;
    padding: 4px 12px;
    border-radius: 5px;
    cursor: pointer;
  }
  .tabbar button.on {
    background: var(--card);
    color: var(--text);
    box-shadow: 0 1px 2px rgba(0, 0, 0, 0.12);
  }
  .pane {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .pane.hidden {
    display: none;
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
