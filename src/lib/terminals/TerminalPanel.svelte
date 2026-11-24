<script module lang="ts">
  import { homeDir } from "@tauri-apps/api/path";

  // Read once per window: the home folder does not change while the app runs.
  let homePromise: Promise<string | null> | null = null;
  function loadHome(): Promise<string | null> {
    homePromise ??= homeDir().catch((e) => {
      console.error("homeDir failed", e);
      return null;
    });
    return homePromise;
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import { interruptTerminal, markTerminalSeen, setShownTerminal } from "../ipc";
  import { selection } from "../stores/selection.svelte";
  import { terminalById } from "../stores/terminals.svelte";
  import { requestCloseTerminal } from "./actions";
  import { terminalHeaderView } from "./header";
  import { shownTerminal } from "./shown";
  import { terminalPool } from "./xtermPool";

  /** One panel per terminal: the parent re-creates it when the id changes. */
  let { repoId, terminalId }: { repoId: RepoId; terminalId: string } = $props();

  let home = $state<string | null>(null);
  let body: HTMLDivElement;
  // Plain flag: the instance is moved into `body` once, when the pool has it.
  let mounted = false;

  const t = $derived(terminalById(terminalId));
  const repo = $derived(selection.repos.find((r) => r.id === repoId));
  const view = $derived(t ? terminalHeaderView(t, repo?.name ?? "", home, repo?.root ?? "") : null);

  // The pool creates the instance when the store lists the terminal, which may
  // trail the selection of a just-opened one, and the pool itself may start
  // after the panel: retry on both.
  function tryMount() {
    if (!t || mounted || !body) return;
    mounted = terminalPool.mount(terminalId, body);
    if (mounted) terminalPool.focus(terminalId);
  }
  $effect(tryMount);

  function report() {
    const shown = shownTerminal(selection.value, document.visibilityState === "visible", document.hasFocus());
    void setShownTerminal(shown).catch((e) => console.error("set_shown_terminal failed", e));
    if (shown !== null) void markTerminalSeen(shown).catch((e) => console.error("mark_terminal_seen failed", e));
  }

  onMount(() => {
    void loadHome().then((h) => (home = h));
    const observer =
      typeof ResizeObserver === "function"
        ? new ResizeObserver(() => {
            if (mounted) terminalPool.fit(terminalId);
          })
        : null;
    observer?.observe(body);
    const unsubscribe = terminalPool.subscribe(tryMount);
    report();
    document.addEventListener("visibilitychange", report);
    window.addEventListener("focus", report);
    window.addEventListener("blur", report);
    return () => {
      observer?.disconnect();
      unsubscribe();
      document.removeEventListener("visibilitychange", report);
      window.removeEventListener("focus", report);
      window.removeEventListener("blur", report);
      if (mounted) terminalPool.unmount(terminalId);
      // Another terminal's panel reports itself; anything else shows no terminal.
      if (selection.value.kind !== "terminal") {
        void setShownTerminal(null).catch((e) => console.error("set_shown_terminal failed", e));
      }
    };
  });

  function onClose() {
    if (t) requestCloseTerminal(t);
  }

  function onInterrupt() {
    void interruptTerminal(terminalId).catch((e) => console.error("interrupt_terminal failed", e));
    terminalPool.focus(terminalId);
  }

  function onClear() {
    terminalPool.clear(terminalId);
    terminalPool.focus(terminalId);
  }
</script>

<div class="panel">
  <header>
    <svg class="i muted" viewBox="0 0 24 24" aria-hidden="true"><path d="m4 17 6-6-6-6" /><path d="M12 19h8" /></svg>
    {#if view}
      <span class="title" title={view.title}>{view.title}</span>
      <span class="status {view.tone}"><span class="dot"></span><span>{view.status}</span></span>
      <span class="cwd" title={view.cwd}>{view.cwd}</span>
      <div class="spacer"></div>
      <button class="btn" disabled={!view.canInterrupt} title="Send Ctrl-C to the foreground process" onclick={onInterrupt}>Interrupt</button>
      <button class="btn" disabled={!view.canClear} title="Clear the scrollback" onclick={onClear}>Clear</button>
      <button class="btn" onclick={onClose}>
        <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M18 6 6 18" /><path d="m6 6 12 12" /></svg>Close
      </button>
    {/if}
  </header>
  <div class="body" data-testid="terminal-body" bind:this={body}></div>
</div>

<style>
  .panel { display: flex; flex-direction: column; height: 100%; min-width: 0; }
  header {
    display: flex; align-items: center; gap: 10px; padding: 8px 12px; min-height: 44px;
    border-bottom: 1px solid var(--border); flex: none; min-width: 0;
  }
  .title { color: var(--text); font-weight: 600; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .status { font-size: 11px; display: inline-flex; align-items: center; gap: 5px; color: var(--muted); white-space: nowrap; flex: none; }
  .status .dot { width: 6px; height: 6px; border-radius: 50%; background: var(--faint); }
  .status.running .dot { background: var(--green); }
  .status.exited { color: var(--red); }
  .status.exited .dot { background: var(--red); }
  .cwd {
    font-family: "SF Mono", ui-monospace, Menlo, monospace; font-size: 11.5px; color: var(--muted);
    min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .spacer { flex: 1; }
  .btn {
    font: inherit; font-size: 12px; padding: 3px 9px; border-radius: 6px; flex: none;
    border: 1px solid var(--border-strong); background: var(--card); color: var(--text);
    cursor: pointer; display: inline-flex; align-items: center; gap: 4px;
  }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.45; cursor: default; }
  .i {
    width: 14px; height: 14px; flex: none; fill: none; stroke: currentColor; stroke-width: 2;
    stroke-linecap: round; stroke-linejoin: round;
  }
  .i.muted { color: var(--muted); }
  .body { flex: 1; min-height: 0; padding: 8px 4px 4px 12px; background: var(--window); overflow: hidden; }
</style>
