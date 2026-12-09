<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { AgentDetail } from "../generated/AgentDetail";
  import type { AgentInfo } from "../generated/AgentInfo";
  import type { RepoId } from "../generated/RepoId";
  import { agentDetail, focusAgent, hideAgent, resumeAgent } from "../ipc";
  import { agentById, defaultClaudeDir, defaultCodexDir, onAgentsChanged } from "../stores/agents.svelte";
  import { selection, select } from "../stores/selection.svelte";
  import { settings } from "../stores/settings.svelte";
  import { allTerminals } from "../stores/terminals.svelte";
  import { closeOnOutside } from "../docker/panelMenu";
  import { clock } from "../ui/clock.svelte";
  import SubagentCards from "./SubagentCards.svelte";
  import {
    backgroundLabel, cacheLabel, contextLevel, durationLabel, formatTokens, goTarget, isWaiting, modelLabel, stateLabel, whereLabel,
  } from "./logic";
  import { sessionDetails } from "./sessionDetails.svelte";

  /** One panel per session: the parent re-creates it when the session changes. */
  let { repoId, sessionId }: { repoId: RepoId; sessionId: string } = $props();

  const ACTIVITY_SHOWN = 20;

  let detail = $state<AgentDetail | null>(null);
  const agent = $derived(agentById(sessionId));
  const cardName = $derived(selection.repos.find((r) => r.id === repoId)?.name ?? "");
  const agentRepoName = $derived(selection.repos.find((r) => r.id === agent?.repoId)?.name ?? null);
  const done = $derived(agent?.state === "done");
  const waiting = $derived(agent ? isWaiting(agent) : false);
  /** Per session: a session started before Install sends no hook events. */
  const hooksOn = $derived(agent?.hooksActive ?? false);
  const showCache = $derived(settings.value?.agentsShowCacheTimer ?? true);
  // Codex has no prompt-cache timer: its sessions carry no TTL.
  const cache = $derived(agent && agent.cacheTtlSecs !== null && (done || waiting) && showCache ? cacheLabel(agent.cacheExpiresAt, clock.now) : null);
  const target = $derived(agent ? goTarget(agent, detail?.host ?? null, allTerminals()) : null);
  const where = $derived(agent ? whereLabel(agent, target, detail?.host ?? null) : null);
  const background = $derived(agent ? backgroundLabel(agent) : null);
  const branch = $derived(agent?.gitBranch ?? null);
  const ctx = $derived(
    agent && agent.contextTokens !== null && agent.contextWindow !== null
      ? {
          used: agent.contextTokens,
          window: agent.contextWindow,
          // Claude Code's explicit auto-compact window when set, else the model window.
          limit: agent.autoCompactAt,
          ...contextLevel(agent.contextTokens, agent.autoCompactAt ?? agent.contextWindow),
        }
      : null,
  );
  const hasInfo = $derived(!!agent && (agent.model !== null || ctx !== null || agent.permissionMode !== null));
  const stats = $derived(detail?.stats ?? null);
  /** `≥ ` before values that are lower bounds (only a tail of the transcript was read). */
  const atLeast = $derived(stats?.partial ? "≥ " : "");

  let menuOpen = $state(false);
  let error = $state<string | null>(null);

  const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

  /** Only the newest request may write; unmount invalidates all of them. */
  let seq = 0;
  async function load(key: string) {
    const mine = ++seq;
    // Set before awaiting so same-key events during a slow load do not start another one.
    lastKey = key;
    try {
      const d = await agentDetail(sessionId);
      if (mine !== seq) return;
      detail = d;
      error = null;
    } catch (e) {
      if (mine !== seq) return;
      lastKey = ""; // the next event retries
      console.error("agent_detail failed", e);
      error = `Could not load agent detail: ${msg(e)}`;
    }
  }

  /** Cheap key of what the detail depends on; other sessions' changes leave it alone. */
  const infoKey = (a: typeof agent) =>
    a ? JSON.stringify([a.state, a.stateSince, a.wait, a.cacheExpiresAt, a.closed, a.lastEntryAt, a.subagentsChangedAt]) : "";
  let lastKey = "";

  const LOAD_GAP_MS = 1000;
  let lastLoadAt = 0;
  let trailing: ReturnType<typeof setTimeout> | null = null;

  /** Loads at most once per LOAD_GAP_MS; a change inside the gap is kept as one trailing load. `force` reloads an unchanged key. */
  function maybeLoad(force = false) {
    // Forgetting the key makes this load (or the trailing one) run even when nothing changed.
    if (force) lastKey = "";
    const k = infoKey(agentById(sessionId));
    // A failed load resets lastKey, so the next event retries.
    if (k === lastKey) return;
    const wait = lastLoadAt + LOAD_GAP_MS - Date.now();
    if (wait <= 0) {
      lastLoadAt = Date.now();
      void load(k);
    } else if (trailing === null) {
      trailing = setTimeout(() => {
        trailing = null;
        maybeLoad();
      }, wait);
    }
  }

  /** A live card turns stopped only through a reload: reload on each shared clock tick while one is live. */
  const liveSubagents = $derived(
    (detail?.subagents ?? []).some((s) => s.state === "running" || s.state === "needsPermission"),
  );
  let lastTick = clock.now;
  $effect(() => {
    const tick = clock.now;
    if (tick === lastTick) return;
    lastTick = tick;
    if (untrack(() => liveSubagents)) untrack(() => maybeLoad(true));
  });

  onMount(() => {
    lastLoadAt = Date.now();
    void load(infoKey(agentById(sessionId)));
    const off = onAgentsChanged(() => maybeLoad());
    const stopClosing = closeOnOutside(() => (menuOpen = false));
    return () => {
      seq++;
      off();
      stopClosing();
      if (trailing !== null) clearTimeout(trailing);
    };
  });

  const time = (iso: string | null) => {
    if (!iso) return "";
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? "" : d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  };

  function copy(text: string) {
    error = null;
    void navigator.clipboard?.writeText(text).catch((e) => {
      console.error("clipboard write failed", e);
      error = `Could not copy: ${msg(e)}`;
    });
  }

  function openBranch() {
    if (!agent) return;
    error = null;
    void select({ kind: "branch", repoId: agent.repoId, name: branch ?? "HEAD" });
  }

  async function goToSession(t: NonNullable<typeof target>) {
    error = null;
    if (t.kind === "ramuri") {
      void select({ kind: "terminal", repoId: t.repoId, terminalId: t.terminalId });
      return;
    }
    try {
      await focusAgent(sessionId);
    } catch (e) {
      console.error("focus_agent failed", e);
      error = msg(e);
    }
  }

  async function resume() {
    error = null;
    try {
      const id = await resumeAgent(sessionId);
      await select({ kind: "terminal", repoId: agent?.repoId ?? repoId, terminalId: id });
    } catch (e) {
      console.error("resume_agent failed", e);
      error = `Could not resume: ${msg(e)}`;
    }
  }

  async function hide() {
    error = null;
    try {
      await hideAgent(sessionId);
      await select({ kind: "repo", repoId });
    } catch (e) {
      console.error("hide_agent failed", e);
      error = `Could not hide: ${msg(e)}`;
    }
  }

  const q = (v: string) => `'${v.replaceAll("'", "'\\''")}'`;
  // Same rule as the core's resume: a session of another Claude Code folder (or any, while the
  // default one is unknown) runs with that folder as CLAUDE_CONFIG_DIR.
  const resumeCommand = (a: AgentInfo) => {
    if (a.tool === "codex") {
      const codexEnv = a.homeDir === defaultCodexDir() ? "" : `CODEX_HOME=${q(a.homeDir)} `;
      return `cd ${q(a.cwd)} && ${codexEnv}codex resume ${q(a.sessionId)}`;
    }
    const env = a.homeDir === defaultClaudeDir() ? "" : `CLAUDE_CONFIG_DIR=${q(a.homeDir)} `;
    return `cd ${q(a.cwd)} && ${env}claude --resume ${q(a.sessionId)}`;
  };

  const visibleActivity = $derived((detail?.activity ?? []).slice(-ACTIVITY_SHOWN));
</script>

<div class="panel">
  <header>
    {#if agent}
      <div class="hico {waiting ? 'wait' : agent.state}">
        <svg class="i" class:spin={agent.state === "working"} viewBox="0 0 24 24" aria-hidden="true">
          {#if agent.state === "working"}
            <path d="M21 12a9 9 0 1 1-6.22-8.56" />
          {:else if agent.state === "needsPermission"}
            <path d="M18 11V6a2 2 0 0 0-4 0v1" /><path d="M14 10V4a2 2 0 0 0-4 0v2" /><path d="M10 10.5V6a2 2 0 0 0-4 0v8" /><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15" />
          {:else if agent.state === "asksQuestion"}
            <circle cx="12" cy="12" r="9" /><path d="M9.1 9a3 3 0 0 1 5.8 1c0 2-3 3-3 3" /><path d="M12 17h.01" />
          {:else}
            <circle cx="12" cy="12" r="9" /><path d="m8.5 12 2.5 2.5 4.5-5" />
          {/if}
        </svg>
      </div>
      <div class="titles">
        <div class="top">
          <div class="crumb">{cardName} / Agents / <b>{agent.title}</b></div>
          <span class="pill {waiting ? 'wait' : agent.state}">{stateLabel(agent, clock.now)}</span>
        </div>
        <div class="substat">
          {#if agent.model}<span class="chip" title={agent.model}>{modelLabel(agent.model)}</span>{/if}
          {#if ctx}<span class="chip {ctx.level}" title={ctx.limit !== null ? "context used, of the auto-compact window" : "context used, of the model window"}>ctx {ctx.percent}%</span>{/if}
          {#if agent.permissionMode}<span class="chip" title="permission mode">{agent.permissionMode}</span>{/if}
          {#if cache !== null}
            <!-- Same flame as the sidebar row. -->
            <span class="cache" class:cold={cache === "cold"} title={cache === "cold" ? "prompt cache expired" : `prompt cache warm · ${cache} left`}
              ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.07-2.14-.22-4.05 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.15.43-2.29 1-3a2.5 2.5 0 0 0 2.5 2.5z" /></svg>{cache}</span
            >
          {/if}
          {#if background}<span>{background}</span>{/if}
          {#if agentRepoName && agent.repoId !== repoId}<span>{agentRepoName}</span>{/if}
          {#if branch}<span class="mono">{branch}</span>{/if}
          {#if agent.closed}<span class="faint">session closed</span>{/if}
          {#if hasInfo}
            <button class="tog" aria-expanded={sessionDetails.open} onclick={() => (sessionDetails.open = !sessionDetails.open)}
              >details {sessionDetails.open ? "▴" : "▾"}</button
            >
          {/if}
        </div>
      </div>
      <div class="where">
        <span class="r">{agent.tool === "codex" ? "Codex" : "Claude Code"}</span>
        {#if where}<span class="r">{where}</span>{/if}
      </div>
      <div class="acts">
        {#if target}
          <button class="btn" onclick={() => void goToSession(target)}>{target.label}</button>
        {/if}
        {#if done}
          <button class="btn" onclick={openBranch}>Review changes</button>
        {/if}
        <button
          class="btn"
          title="More"
          aria-label="More actions"
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          onclick={(e) => {
            e.stopPropagation();
            menuOpen = !menuOpen;
          }}
        >
          <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="12" r="1" /><circle cx="12" cy="12" r="1" /><circle cx="19" cy="12" r="1" /></svg>
        </button>
      </div>
      {#if hasInfo && sessionDetails.open}
        <div class="det">
          {#if agent.model}
            <div><div class="k">Model</div><div>{modelLabel(agent.model)} <span class="mono faint">{agent.model}</span></div></div>
          {/if}
          {#if ctx}
            <div>
              <div class="k">Context</div>
              <div>{formatTokens(ctx.used)} / {formatTokens(ctx.limit ?? ctx.window)} · {ctx.percent}%</div>
              <div class="bar {ctx.level}"><i style="width: {Math.min(ctx.percent, 100)}%"></i></div>
              <div class="faint">{ctx.limit !== null ? `auto-compact at ${formatTokens(ctx.limit)} · ` : ""}window {formatTokens(ctx.window)}</div>
            </div>
          {/if}
          {#if agent.permissionMode}
            <div><div class="k">Permission mode</div><div>{agent.permissionMode}</div></div>
          {/if}
          {#if stats}
            <div>
              <div class="k">Tokens</div>
              <div>in {atLeast}{formatTokens(stats.inputTokens)} · out {atLeast}{formatTokens(stats.outputTokens)}</div>
              <div class="faint">cache read {atLeast}{formatTokens(stats.cacheReadTokens)} · write {atLeast}{formatTokens(stats.cacheWriteTokens)}</div>
            </div>
            <div>
              <div class="k">Time</div>
              {#if stats.startedAt && agent.lastEntryAt}
                <div>
                  {#if !stats.partial}started {time(stats.startedAt)} · {/if}{atLeast}{durationLabel(stats.startedAt, agent.lastEntryAt)}
                </div>
              {/if}
              <div class="faint">{atLeast}{stats.turns} turns</div>
            </div>
          {/if}
          <div><div class="k">{agent.tool === "codex" ? "Codex home" : "Claude Code folder"}</div><div class="mono">{agent.homeDir}</div></div>
          <div class="wide">
            <div class="k">Session id</div>
            <div class="sid">
              <span class="mono faint">{agent.sessionId}</span>
              <button class="tog" title="Copy session id" onclick={() => copy(agent.sessionId)}>copy</button>
            </div>
          </div>
        </div>
      {/if}
      {#if menuOpen}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div class="menu" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()}>
          {#if done}
            <button role="menuitem" class="item" onclick={() => { menuOpen = false; void resume(); }}>Resume in a Ramuri terminal</button>
          {/if}
          <button
            role="menuitem"
            class="item"
            onclick={() => {
              menuOpen = false;
              copy(resumeCommand(agent));
            }}>Copy resume command</button
          >
          {#if done || waiting}
            <div class="sep" role="separator"></div>
            <button role="menuitem" class="item" onclick={() => { menuOpen = false; void hide(); }}>Hide from list</button>
          {/if}
        </div>
      {/if}
    {:else}
      <div class="crumb">{cardName} / Agents</div>
    {/if}
  </header>

  {#if error}<div class="err" role="alert">{error}</div>{/if}
  {#if !agent}
    <div class="body"><div class="faint">This agent is no longer available.</div></div>
  {:else}
    <div class="body">
      {#if agent.wait}
        <div class="box {agent.wait.kind}">
          {#if agent.wait.kind === "permission"}
            <div class="bh">{agent.wait.tool === "Bash" ? "Wants to run a command" : `Wants to use ${agent.wait.tool}`}</div>
            <div class="tool">{agent.wait.tool}</div>
            <pre>{agent.wait.input}</pre>
          {:else}
            <div class="bh">{agent.wait.question}</div>
            <div class="chips">
              {#each agent.wait.options as o (o)}<span class="chip">{o}</span>{/each}
            </div>
          {/if}
          {#if target}
            <div class="ask">
              <button class="btn" onclick={() => void goToSession(target)}>Open agent to answer</button>
            </div>
          {/if}
        </div>
      {/if}
      {#if detail && detail.subagents.length > 0}
        <SubagentCards subagents={detail.subagents} />
      {/if}

      {#if done && detail?.lastMessage}
        <section>
          <h4>Last message</h4>
          <div class="msg">{detail.lastMessage}</div>
        </section>
      {/if}
      {#if done && detail && detail.filesChanged.length > 0}
        <section>
          <h4>Files changed</h4>
          <ul class="files">
            {#each detail.filesChanged as f (f.path)}
              <li>
                <span class="mono path">{f.path}</span>
                <span class="add">+{f.added}</span>
                <span class="del">-{f.removed}</span>
              </li>
            {/each}
          </ul>
        </section>
      {/if}

      {#if detail?.prompt}
        <section>
          <h4>Prompt{#if time(detail.promptAt)}<span class="faint"> · {time(detail.promptAt)}</span>{/if}</h4>
          <div class="msg">{detail.prompt}</div>
        </section>
      {/if}

      {#if visibleActivity.length > 0}
        <section>
          <h4>Activity</h4>
          <ul class="acti">
            {#each visibleActivity as ev, i (i)}
              <li class="ev">
                <span class="faint at">{time(ev.at)}</span>
                {#if ev.pending}
                  <svg class="i spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.22-8.56" /></svg>
                {/if}
                <span class="txt">{ev.text}</span>
                {#if ev.pending && ev.kind === "tool" && !hooksOn}
                  <span class="faint">running, or waiting for permission</span>
                {/if}
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    </div>
  {/if}
</div>

<style>
  .panel { display: flex; flex-direction: column; height: 100%; min-width: 0; }
  header {
    position: relative;
    flex: none;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--border);
    min-height: 58px;
    box-sizing: border-box;
    min-width: 0;
  }
  .hico { width: 30px; height: 30px; border-radius: 7px; display: grid; place-items: center; background: var(--badge); color: var(--muted); flex: none; }
  .hico .i { width: 17px; height: 17px; }
  .hico.working { color: var(--blue, var(--green)); }
  .hico.wait { color: var(--orange); background: var(--orange-bg); }
  .hico.done { color: var(--green); }
  .titles { min-width: 0; flex: 1; }
  .top { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .crumb { color: var(--muted); font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .crumb b { color: var(--text); font-size: 15px; }
  .substat { font-size: 12px; color: var(--muted); display: flex; gap: 10px; align-items: center; margin-top: 1px; white-space: nowrap; overflow: hidden; }
  .mono { font-family: "SF Mono", ui-monospace, Menlo, monospace; font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; }
  .faint { color: var(--faint); }
  .chip { flex: none; font-size: 11px; padding: 0 7px; border-radius: 10px; background: var(--badge); color: var(--text); }
  .chip.warn { background: var(--orange-bg); color: var(--orange); }
  .chip.high { background: color-mix(in srgb, var(--red) 15%, transparent); color: var(--red); }
  .tog { flex: none; font: inherit; font-size: 12px; padding: 0; border: 0; background: none; color: var(--blue, var(--muted)); cursor: pointer; }
  .tog:hover { text-decoration: underline; }
  .det { flex-basis: 100%; margin: -2px 0 0 40px; padding: 8px 10px; border: 1px solid var(--border); border-radius: 6px; display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px 16px; font-size: 12px; }
  .det .k { font-size: 10.5px; text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted); margin-bottom: 1px; }
  .det .wide { grid-column: 1 / -1; }
  .det .sid { display: flex; gap: 8px; align-items: center; min-width: 0; }
  .bar { height: 5px; border-radius: 3px; background: var(--badge); overflow: hidden; margin-top: 3px; }
  .bar i { display: block; height: 100%; background: var(--green); }
  .bar.warn i { background: var(--orange); }
  .bar.high i { background: var(--red); }
  .pill { flex: none; font-size: 11px; padding: 1px 7px; border-radius: 10px; font-weight: 600; background: var(--badge); color: var(--muted); }
  .pill.working { background: color-mix(in srgb, var(--blue, var(--green)) 15%, transparent); color: var(--blue, var(--green)); }
  .pill.wait { background: var(--orange-bg); color: var(--orange); }
  .pill.done { background: color-mix(in srgb, var(--green) 15%, transparent); color: var(--green); }
  .cache { display: inline-flex; align-items: center; gap: 3px; color: var(--orange); }
  .cache .i { width: 12px; height: 12px; }
  .cache.cold { color: var(--faint); }
  .where { flex: none; display: flex; flex-direction: column; align-items: flex-start; font-size: 11.5px; line-height: 1.35; color: var(--muted); white-space: nowrap; border-left: 1px solid var(--border); padding-left: 10px; }
  .acts { display: flex; gap: 6px; align-items: center; flex: none; }
  .btn { display: inline-flex; align-items: center; gap: 5px; font: inherit; font-size: 12px; padding: 4px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover { background: var(--card-hover); }
  .menu { position: absolute; right: 16px; top: 52px; background: var(--card); border: 1px solid var(--border-strong); border-radius: 8px; box-shadow: 0 10px 30px rgba(0, 0, 0, 0.18); padding: 4px; min-width: 230px; z-index: 5; display: flex; flex-direction: column; }
  .item { all: unset; padding: 6px 10px; border-radius: 5px; display: flex; gap: 8px; align-items: center; cursor: pointer; font-size: 12.5px; color: var(--text); }
  .item:hover { background: var(--selected); }
  .sep { height: 1px; background: var(--border); margin: 4px 2px; }
  .body { flex: 1; min-height: 0; overflow: auto; padding: 14px 16px; display: flex; flex-direction: column; gap: 14px; }
  .box { border: 1px solid var(--border-strong); border-radius: 8px; padding: 10px 12px; background: var(--orange-bg); }
  .bh { font-weight: 600; font-size: 13px; }
  .tool { font-size: 12px; color: var(--muted); margin-top: 4px; }
  pre { margin: 6px 0 0; padding: 8px; border-radius: 6px; background: var(--badge); font-size: 12px; white-space: pre-wrap; word-break: break-all; }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 8px; }
  .chip { font-size: 12px; padding: 2px 10px; border-radius: 12px; border: 1px solid var(--border-strong); color: var(--muted); }
  .ask { margin-top: 8px; display: flex; align-items: center; gap: 10px; font-size: 12px; color: var(--muted); }
  .err { margin: 8px 16px 0; padding: 6px 10px; border-radius: 6px; font-size: 12px; color: var(--red); background: color-mix(in srgb, var(--red) 10%, transparent); }
  h4 { margin: 0 0 6px; font-size: 11px; text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted); }
  .msg { font-size: 13px; white-space: pre-wrap; }
  .files, .acti { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .files li { display: flex; gap: 8px; font-size: 12px; }
  .path { flex: 1; min-width: 0; }
  .add { color: var(--green); }
  .del { color: var(--red); }
  .ev { display: flex; gap: 8px; align-items: center; font-size: 12.5px; }
  .at { font-size: 11px; flex: none; }
  .txt { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .i { width: 14px; height: 14px; flex: none; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .spin { animation: ag-spin 1.2s linear infinite; }
  @keyframes ag-spin { to { transform: rotate(360deg); } }
</style>
