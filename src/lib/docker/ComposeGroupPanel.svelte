<script lang="ts">
  import { onMount } from "svelte";
  import type { ContainerAction } from "../generated/ContainerAction";
  import type { ContainerInfo } from "../generated/ContainerInfo";
  import type { GroupAction } from "../generated/GroupAction";
  import type { LogTarget } from "../generated/LogTarget";
  import type { RepoId } from "../generated/RepoId";
  import { containerAction, groupAction, openInEditor } from "../ipc";
  import { groupBy } from "../stores/containers.svelte";
  import { select, selection } from "../stores/selection.svelte";
  import { openLinkIfHttp } from "../terminals/xtermPool";
  import ActionOutput from "./ActionOutput.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { ActionLog, containerScope, dockerOps, groupScope } from "./dockerOps.svelte";
  import { headerButtons, since, type HeaderButton } from "./headerView";
  import LogView from "./LogView.svelte";
  import OpToast from "./OpToast.svelte";
  import { containerRowView } from "./rowView";

  /** One panel per compose project: the parent re-creates it when the project changes. */
  let { repoId, project }: { repoId: RepoId; project: string } = $props();

  type GroupButton = "start" | "restart" | "stop";
  type MenuId = "rebuildUp" | "pullUp" | "open" | "down" | "downVolumes";

  const GROUP_BUTTONS: GroupButton[] = ["start", "restart", "stop"];
  const GROUP_LABEL: Record<GroupButton, string> = { start: "Start all", restart: "Restart all", stop: "Stop all" };
  const ROW_LABEL: Record<HeaderButton, string> = { start: "Start", restart: "Restart", stop: "Stop", unpause: "Unpause" };
  const MENU_LABEL: Record<MenuId, string> = {
    rebuildUp: "Rebuild & up",
    pullUp: "Pull & up",
    open: "Open compose file",
    down: "Down (remove containers)…",
    downVolumes: "Down + remove volumes…",
  };
  const MENU_HINT: Partial<Record<MenuId, string>> = { rebuildUp: "up -d --build", pullUp: "pull + up -d" };
  /** Actions whose command output is worth showing as it runs. */
  const LONG: GroupAction[] = ["rebuildUp", "pullUp"];

  const repo = $derived(selection.repos.find((r) => r.id === repoId));
  const group = $derived(groupBy(repoId, project));
  const scope = $derived(groupScope(repoId, project));
  const busy = $derived(dockerOps.running(scope));
  const menuBusy = $derived(busy !== null && !GROUP_BUTTONS.includes(busy as GroupButton));
  /** Config files relative to the repo root; `null` for one outside it. */
  const files = $derived(
    (group?.configFiles ?? []).map((path) => ({ path, rel: repo ? relativeTo(repo.root, path) : null })),
  );
  const services = $derived([...new Set((group?.containers ?? []).map((c) => c.key.service))]);
  const items = $derived.by(() => {
    const missing = group?.configFilesMissing ? `Compose file not found: ${group.configFilesMissing}` : undefined;
    const list: { id: MenuId; disabled?: string }[] = [
      { id: "rebuildUp", disabled: missing },
      { id: "pullUp", disabled: missing },
    ];
    if (files[0]?.rel) list.push({ id: "open" });
    list.push({ id: "down", disabled: missing }, { id: "downVolumes", disabled: missing });
    return list;
  });

  let service = $state<string | null>(null);
  const logTarget = $derived<LogTarget>({ kind: "group", repo: repoId, project, service });

  let menuOpen = $state(false);
  let confirm = $state<"down" | "downVolumes" | null>(null);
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
      group?.containers.forEach((c) => dockerOps.dismiss(containerScope(repoId, c.key)));
    };
  });

  function relativeTo(root: string, path: string): string | null {
    const base = root.endsWith("/") ? root : `${root}/`;
    if (!path.startsWith(base)) return null;
    const rel = path.slice(base.length);
    return rel.split("/").includes("..") ? null : rel;
  }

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

  function sub(c: ContainerInfo): string {
    const health = c.health && c.health !== c.state ? c.health : "";
    return [c.image, since(c, now), health].filter((s) => s !== "").join(" · ");
  }

  async function act(action: GroupAction) {
    menuOpen = false;
    const long = LONG.includes(action);
    if (long) showOutput = true;
    const channel = long ? output.channel() : undefined;
    const err = await dockerOps.run(scope, action, () => groupAction(repoId, project, action, channel));
    if (err) {
      showOutput = true;
      output.append(`${err.detail}\n`);
    }
  }

  async function actRow(c: ContainerInfo, action: ContainerAction) {
    const err = await dockerOps.run(containerScope(repoId, c.key), action, () =>
      containerAction(repoId, c.key, action, undefined),
    );
    if (err) {
      showOutput = true;
      output.append(`${c.display}: ${err.detail}\n`);
    }
  }

  function openFile(rel: string) {
    void openInEditor(repoId, rel).catch((e) => {
      console.error("open_in_editor failed", e);
      dockerOps.fail(scope, e);
    });
  }

  function onMenu(item: { id: MenuId; disabled?: string }) {
    if (item.disabled) return;
    menuOpen = false;
    switch (item.id) {
      case "rebuildUp":
      case "pullUp":
        void act(item.id);
        break;
      case "open":
        if (files[0]?.rel) openFile(files[0].rel);
        break;
      case "down":
      case "downVolumes":
        confirm = item.id;
        break;
    }
  }

  function onConfirmed() {
    const action = confirm;
    confirm = null;
    if (action) void act(action);
  }
</script>

<div class="panel">
  <header>
    <div class="hico {group?.tone ?? 'grey'}">
      <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
        ><path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z" /><path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65" /><path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65" /></svg
      >
    </div>
    <div class="titles">
      <div class="crumb">{repo?.name ?? ""} / <b>{project}</b></div>
      {#if group}
        <div class="substat">
          <span class="pill {group.tone}">{group.running} of {group.containers.length} running</span>
          {#if files.length > 0}<span class="mono">{files.map((f) => f.rel ?? f.path).join(", ")}</span>{/if}
        </div>
      {/if}
    </div>
    {#if group}
      <div class="acts">
        {#each GROUP_BUTTONS as b (b)}
          <button
            class="btn"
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
            {:else}
              <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="5" width="14" height="14" rx="2" /></svg>
            {/if}
            {GROUP_LABEL[b]}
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
            {#if item.id === "down"}<div class="sep" role="separator"></div>{/if}
            <button
              role="menuitem"
              class="item"
              class:danger={item.id === "down" || item.id === "downVolumes"}
              aria-disabled={item.disabled ? "true" : undefined}
              title={item.disabled ?? ""}
              onclick={() => onMenu(item)}
            >
              {#if item.id === "rebuildUp" || item.id === "pullUp"}
                <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M3 12a9 9 0 1 0 3-6.7L3 8" /><path d="M3 3v5h5" /></svg>
              {:else if item.id === "open"}
                <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M15 3h6v6" /><path d="M10 14 21 3" /><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" /></svg>
              {:else}
                <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M18 6 6 18" /><path d="m6 6 12 12" /></svg>
              {/if}
              {MENU_LABEL[item.id]}
              {#if MENU_HINT[item.id]}<span class="hint">{MENU_HINT[item.id]}</span>{/if}
            </button>
          {/each}
        </div>
      {/if}
    {/if}
  </header>
  {#if showOutput}<ActionOutput lines={output.lines} />{/if}
  <OpToast {scope} />
  {#each group?.containers ?? [] as c (c.id)}<OpToast scope={containerScope(repoId, c.key)} />{/each}

  {#if group}
    <div class="services">
      <div class="box">
        <div class="box-h">Services</div>
        {#each group.containers as c (c.id)}
          {@const view = containerRowView(c)}
          {@const p = pill(c)}
          {@const rowScope = containerScope(repoId, c.key)}
          {@const rowBusy = dockerOps.running(rowScope)}
          <div
            class="svc"
            role="button"
            tabindex="0"
            title={view.title}
            onclick={() => void select({ kind: "container", repoId, key: c.key })}
            onkeydown={(e) => {
              if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
              e.preventDefault();
              void select({ kind: "container", repoId, key: c.key });
            }}
          >
            <svg class="i ic {view.tone}" class:spin={view.icon === "spin"} viewBox="0 0 24 24" aria-hidden="true">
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
            <span class="nm">{c.display}</span>
            <span class="sub">{sub(c)}</span>
            <span class="sub">
              {#if c.firstPort !== null}
                {@const port = c.firstPort}
                <button
                  class="lnk"
                  onclick={(e) => {
                    e.stopPropagation();
                    openLinkIfHttp(`http://localhost:${port}`);
                  }}
                  onkeydown={(e) => e.stopPropagation()}>localhost:{port}</button
                >
              {:else}—{/if}
            </span>
            <span class="pill {p.tone}">{p.text}</span>
            <span class="mini-acts">
              {#each headerButtons(c) as b (b)}
                <button
                  class="mini"
                  class:halt={b === "stop"}
                  class:go={b === "start" || b === "unpause"}
                  title={ROW_LABEL[b]}
                  aria-label="{ROW_LABEL[b]} {c.display}"
                  disabled={busy !== null || rowBusy !== null}
                  aria-busy={rowBusy === b ? "true" : undefined}
                  onclick={(e) => {
                    e.stopPropagation();
                    void actRow(c, b);
                  }}
                  onkeydown={(e) => e.stopPropagation()}
                >
                  {#if rowBusy === b}
                    <svg class="i spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.22-8.56" /></svg>
                  {:else if b === "restart"}
                    <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M3 12a9 9 0 1 0 3-6.7L3 8" /><path d="M3 3v5h5" /></svg>
                  {:else if b === "stop"}
                    <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect x="5" y="5" width="14" height="14" rx="2" /></svg>
                  {:else}
                    <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M7 4v16l13-8Z" /></svg>
                  {/if}
                </button>
              {/each}
            </span>
          </div>
        {/each}
      </div>
    </div>
  {/if}

  <div class="logbar">
    <b>Combined logs</b>
    <select class="btn" aria-label="Service" value={service ?? ""} onchange={(e) => (service = e.currentTarget.value || null)}>
      <option value="">All services</option>
      {#each services as s (s)}<option value={s}>{s}</option>{/each}
    </select>
  </div>
  <div class="pane">
    {#key service}<LogView target={logTarget} />{/key}
  </div>
</div>

{#if confirm === "down"}
  <ConfirmDialog
    title="Down {project}?"
    body="Removes the containers of {project}. Volumes stay."
    confirmLabel="Down"
    onCancel={() => (confirm = null)}
    onConfirm={onConfirmed}
  />
{:else if confirm === "downVolumes"}
  <ConfirmDialog
    title="Down {project} and remove volumes?"
    body="Removes the containers and their volumes. Data in those volumes is lost."
    confirmLabel="Down and remove volumes"
    onCancel={() => (confirm = null)}
    onConfirm={onConfirmed}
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
    color: var(--faint);
    flex: none;
  }
  .hico .i {
    width: 17px;
    height: 17px;
  }
  .hico.green {
    color: var(--green);
  }
  .hico.yellow {
    color: var(--yellow);
  }
  .hico.red {
    color: var(--red);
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
    justify-self: start;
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
  .services {
    flex: none;
    max-height: 40%;
    overflow: auto;
    padding: 12px 16px 0;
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
    display: grid;
    grid-template-columns: 22px minmax(80px, 160px) 1fr minmax(0, 150px) 90px auto;
    gap: 10px;
    align-items: center;
    padding: 7px 14px;
    border-bottom: 1px solid var(--border);
    cursor: pointer;
    font-size: 12.5px;
  }
  .svc:last-child {
    border-bottom: 0;
  }
  .svc:hover {
    background: var(--card-hover);
  }
  .svc:focus-visible {
    outline: 2px solid var(--blue);
    outline-offset: -2px;
  }
  .nm {
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    color: var(--muted);
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ic {
    color: var(--muted);
  }
  .ic.running {
    color: var(--green);
  }
  .ic.warn,
  .ic.busy {
    color: var(--yellow);
  }
  .ic.error {
    color: var(--red);
  }
  .ic.stopped {
    color: var(--faint);
  }
  .lnk {
    all: unset;
    color: var(--blue);
    cursor: pointer;
  }
  .lnk:hover {
    text-decoration: underline;
  }
  .lnk:focus-visible {
    outline: 2px solid var(--blue);
  }
  .mini-acts {
    display: flex;
    gap: 4px;
    justify-content: flex-end;
  }
  .mini {
    display: grid;
    place-items: center;
    width: 24px;
    height: 22px;
    padding: 0;
    border-radius: 5px;
    border: 1px solid var(--border-strong);
    background: var(--card);
    color: var(--muted);
    cursor: pointer;
  }
  .mini:hover:not(:disabled) {
    background: var(--card-hover);
    color: var(--text);
  }
  .mini.halt {
    color: var(--red);
  }
  .mini.go {
    color: var(--green);
  }
  .mini:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .mini[aria-busy="true"] {
    opacity: 1;
  }
  .mini .i {
    width: 12px;
    height: 12px;
  }
  .logbar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px 16px 0;
  }
  .logbar b {
    color: var(--text);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    margin-right: auto;
  }
  .pane {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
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
