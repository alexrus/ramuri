<script lang="ts">
  import { onMount } from "svelte";
  import type { ContainerDetails } from "../generated/ContainerDetails";
  import type { ContainerKey } from "../generated/ContainerKey";
  import type { ContainerStats } from "../generated/ContainerStats";
  import type { RepoId } from "../generated/RepoId";
  import { containerDetails, containerStats } from "../ipc";
  import { containerByKey, onContainersChanged } from "../stores/containers.svelte";
  import { openLinkIfHttp } from "../terminals/xtermPool";

  /**
   * Inspect tab of one container. `revealed` (env values shown) is owned by
   * the panel, so it holds while switching tabs and resets when the panel goes.
   */
  let { repoId, key, revealed = $bindable(false) }: { repoId: RepoId; key: ContainerKey; revealed?: boolean } = $props();

  const STATS_MS = 2000;
  const MASK = "••••••••";

  let details = $state<ContainerDetails | null>(null);
  let stats = $state<ContainerStats | null>(null);
  let failed = $state<string | null>(null);
  let alive = true;
  /** Bumped per details request; an older reply is dropped. */
  let seq = 0;

  async function loadDetails() {
    const my = ++seq;
    try {
      const d = await containerDetails(repoId, key);
      if (!alive || my !== seq) return;
      details = d;
      failed = null;
    } catch (e) {
      if (!alive || my !== seq) return;
      console.error("container_details failed", e);
      failed = String(e);
    }
  }

  async function loadStats() {
    try {
      const s = await containerStats(repoId, key);
      if (alive) stats = s;
    } catch (e) {
      // Stopped containers have no stats; keep the last values off screen.
      if (alive) stats = null;
      console.debug("container_stats failed", e);
    }
  }

  /** What a refresh of the details depends on: the container's id and state. */
  function stamp(): string {
    const c = containerByKey(repoId, key);
    return c ? `${c.id}|${c.state}|${c.health ?? ""}` : "";
  }

  onMount(() => {
    let last = stamp();
    void loadDetails();
    void loadStats();
    const timer = setInterval(() => void loadStats(), STATS_MS);
    const unsubscribe = onContainersChanged(() => {
      const now = stamp();
      if (now === last) return;
      last = now;
      if (now !== "") void loadDetails();
    });
    return () => {
      alive = false;
      clearInterval(timer);
      unsubscribe();
    };
  });

  function copy(text: string) {
    void navigator.clipboard?.writeText(text).catch((e) => console.error("clipboard write failed", e));
  }

  function openPort(port: number) {
    openLinkIfHttp(`http://localhost:${port}`);
  }

  const healthTone = (s: string) => (s === "healthy" ? "green" : s === "unhealthy" ? "red" : s === "starting" ? "yellow" : "");
</script>

<div class="scroll">
  {#if failed && !details}
    <div class="failed">{failed}</div>
  {/if}
  <div class="stats box">
    <div class="stat"><div class="l">CPU</div><div class="n">{stats ? `${stats.cpuPercent.toFixed(1)}%` : "—"}</div></div>
    <div class="stat">
      <div class="l">Memory</div>
      <div class="n">{stats?.memUsed ?? "—"}</div>
      {#if stats?.memLimit}<div class="sub">of {stats.memLimit} limit</div>{/if}
    </div>
    <div class="stat"><div class="l">Net I/O</div><div class="n small">{stats?.netIo ?? "—"}</div></div>
    <div class="stat"><div class="l">Restarts</div><div class="n">{details?.restartCount ?? "—"}</div></div>
  </div>
  {#if details}
    <div class="grid2">
      <div class="box">
        <div class="box-h">Ports</div>
        <div class="kv">
          {#each details.ports as p (`${p.container}:${p.hostPort}`)}
            <div class="k mono">{p.container}</div>
            <div class="v selectable"><button class="lnk" onclick={() => openPort(p.hostPort)}>localhost:{p.hostPort}</button></div>
            <div class="x"><button class="ib" title="Open in browser" aria-label="Open localhost:{p.hostPort}" onclick={() => openPort(p.hostPort)}><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M15 3h6v6" /><path d="M10 14 21 3" /><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" /></svg></button></div>
          {:else}
            <div class="none">No published ports</div>
          {/each}
        </div>
      </div>
      <div class="box">
        <div class="box-h">Container</div>
        <div class="kv">
          <div class="k">Image</div><div class="v selectable" title={details.image}>{details.image}</div><div></div>
          <div class="k">Command</div><div class="v selectable" title={details.command}>{details.command}</div><div></div>
          <div class="k">Health</div>
          {#if details.health}
            <div class="v {healthTone(details.health.status)}" title={details.health.lastOutput ?? ""}>
              {details.health.status} · {details.health.test} every {details.health.interval}
            </div>
          {:else}
            <div class="v muted">No healthcheck</div>
          {/if}
          <div></div>
          <div class="k">Restart policy</div><div class="v selectable">{details.restartPolicy}</div><div></div>
        </div>
      </div>
    </div>
    <div class="box">
      <div class="box-h">
        Environment <span class="spacer"></span>
        <button class="btn" onclick={() => (revealed = !revealed)}>
          <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12Z" /><circle cx="12" cy="12" r="3" /></svg>
          {revealed ? "Hide values" : "Reveal values"}
        </button>
      </div>
      <div class="kv">
        {#each details.env as [name, value], i (i)}
          <div class="k mono" title={name}>{name}</div>
          <div class="v selectable" title={revealed ? value : ""}>{revealed ? value : MASK}</div>
          <div class="x"><button class="ib" title="Copy value" aria-label="Copy {name}" onclick={() => copy(value)}><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><rect x="9" y="9" width="13" height="13" rx="2" /><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" /></svg></button></div>
        {:else}
          <div class="none">No variables</div>
        {/each}
      </div>
    </div>
    <div class="grid2">
      <div class="box">
        <div class="box-h">Mounts</div>
        <div class="kv">
          {#each details.mounts as m, i (i)}
            <div class="k mono" title={m.source}>{m.source}</div><div class="v selectable" title={m.target}>{m.target} ({m.kind})</div><div></div>
          {:else}
            <div class="none">No mounts</div>
          {/each}
        </div>
      </div>
      <div class="box">
        <div class="box-h">Networks</div>
        <div class="kv">
          {#each details.networks as n (n.name)}
            <div class="k mono" title={n.name}>{n.name}</div><div class="v selectable">{n.ip}</div><div></div>
          {:else}
            <div class="none">No networks</div>
          {/each}
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 14px 16px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .failed {
    color: var(--red);
    font-size: 12px;
  }
  .box {
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 9px;
    min-width: 0;
  }
  .box-h {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 14px;
    border-bottom: 1px solid var(--border);
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    font-weight: 600;
  }
  .spacer {
    flex: 1;
  }
  .kv {
    display: grid;
    grid-template-columns: minmax(80px, 150px) minmax(0, 1fr) auto;
    gap: 0 14px;
    padding: 4px 14px;
    font-size: 12.5px;
  }
  .kv > div {
    padding: 5px 0;
    border-bottom: 1px solid var(--border);
    min-width: 0;
  }
  .kv > div:nth-last-child(-n + 3) {
    border-bottom: 0;
  }
  .kv > .none {
    grid-column: 1 / -1;
    color: var(--muted);
    border-bottom: 0;
  }
  .k {
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mono,
  .v {
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 12px;
  }
  .v {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .v.green {
    color: var(--green);
  }
  .v.red {
    color: var(--red);
  }
  .v.yellow {
    color: var(--yellow);
  }
  .v.muted {
    color: var(--muted);
  }
  .x {
    color: var(--muted);
  }
  .lnk {
    all: unset;
    color: var(--blue);
    cursor: pointer;
  }
  .lnk:hover {
    text-decoration: underline;
  }
  .ib {
    all: unset;
    cursor: pointer;
    display: inline-flex;
    color: var(--muted);
  }
  .ib:hover {
    color: var(--text);
  }
  .grid2 {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 14px;
  }
  .stats {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
  .stat {
    padding: 10px 14px;
    min-width: 0;
  }
  .stat .n {
    font-size: 20px;
    font-weight: 650;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .stat .n.small {
    font-size: 16px;
  }
  .stat .l {
    font-size: 11px;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.06em;
  }
  .stat .sub {
    font-size: 11.5px;
    color: var(--muted);
  }
  .btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font: inherit;
    font-size: 12px;
    padding: 3px 9px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--card);
    color: var(--text);
    cursor: pointer;
    text-transform: none;
    letter-spacing: 0;
    font-weight: 400;
  }
  .btn:hover {
    background: var(--card-hover);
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
</style>
