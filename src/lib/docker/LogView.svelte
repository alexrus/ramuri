<script module lang="ts">
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import { SearchAddon, type ISearchOptions } from "@xterm/addon-search";
  import "@xterm/xterm/css/xterm.css";
  import type { LogRange } from "../generated/LogRange";
  import { rootCss, xtermTheme } from "../terminals/xtermTheme";

  /** A read-only xterm.js instance for logs (not pooled), with the fit and search addons. */
  function logXterm() {
    const term = new Terminal({
      scrollback: 10_000,
      fontFamily: 'ui-monospace, "SF Mono", Menlo, monospace',
      fontSize: 12,
      disableStdin: true,
      cursorBlink: false,
      cursorInactiveStyle: "none",
      // Docker log lines end in a bare `\n`.
      convertEol: true,
      // Search decorations are a proposed API.
      allowProposedApi: true,
      theme: xtermTheme(rootCss),
    });
    const fit = new FitAddon();
    const search = new SearchAddon();
    term.loadAddon(fit);
    term.loadAddon(search);
    return { term, fit, search };
  }

  /** Match highlight colors from the theme (xterm wants `#RRGGBB`). */
  function searchOptions(): ISearchOptions {
    const yellow = rootCss("--yellow") || "#b07800";
    const blue = rootCss("--blue") || "#0a64d8";
    return {
      incremental: true,
      decorations: {
        matchBackground: yellow,
        matchOverviewRuler: yellow,
        activeMatchBackground: blue,
        activeMatchColorOverviewRuler: blue,
      },
    };
  }

  const RANGES: LogRange[] = ["tail", "since10m", "all"];
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { Channel } from "@tauri-apps/api/core";
  import type { LogStreamId } from "../generated/LogStreamId";
  import type { LogTarget } from "../generated/LogTarget";
  import { attachContainerLogs, detachContainerLogs } from "../ipc";
  import { parseFrame } from "../terminals/frames";

  /** Streams `target`'s logs while mounted; the parent re-creates it for another target. */
  let { target }: { target: LogTarget } = $props();

  let range = $state<LogRange>("tail");
  let timestamps = $state(true);
  let follow = $state(true);
  let query = $state("");
  let results = $state<{ resultIndex: number; resultCount: number } | null>(null);
  let body: HTMLDivElement;

  const xt = logXterm();
  let streamId: LogStreamId | null = null;
  /** Bumped by every (re)attach and on unmount; frames and replies of an older stream are dropped. */
  let gen = 0;

  const rangeLabel = (r: LogRange) =>
    r === "tail" ? `Last ${target.kind === "group" ? 200 : 1000} lines` : r === "since10m" ? "Since 10 min" : "Since start";

  const count = $derived.by(() => {
    if (!results || query === "") return "";
    if (results.resultCount === 0) return "No matches";
    if (results.resultCount < 0) return "1000+ matches";
    return results.resultIndex >= 0 ? `${results.resultIndex + 1} of ${results.resultCount}` : `${results.resultCount} matches`;
  });

  function detach(id: LogStreamId) {
    void detachContainerLogs(id).catch((e) => console.error("detach_container_logs failed", e));
  }

  function onFrame(msg: ArrayBuffer) {
    let f;
    try {
      f = parseFrame(msg);
    } catch (e) {
      console.error("bad log frame", e);
      return;
    }
    if (f === "resync" || f.bytes.length === 0) return;
    xt.term.write(f.bytes, () => {
      if (follow) xt.term.scrollToBottom();
    });
  }

  /** (Re)starts the stream with the current range and timestamps; the view starts empty. */
  async function attach() {
    const my = ++gen;
    if (streamId !== null) detach(streamId);
    streamId = null;
    xt.term.reset();
    const channel = new Channel<ArrayBuffer>();
    channel.onmessage = (msg) => {
      if (my === gen) onFrame(msg);
    };
    let id: LogStreamId;
    try {
      id = await attachContainerLogs(target, range, timestamps, channel);
    } catch (e) {
      console.error("attach_container_logs failed", e);
      if (my === gen) xt.term.write(`\x1b[31mCould not stream logs: ${String(e)}\x1b[0m\r\n`);
      return;
    }
    if (my === gen) streamId = id;
    else detach(id);
  }

  function find(backwards = false) {
    if (query === "") return;
    if (backwards) xt.search.findPrevious(query, searchOptions());
    else xt.search.findNext(query, searchOptions());
  }

  function onQuery() {
    if (query === "") {
      xt.search.clearDecorations();
      results = null;
    } else {
      find();
    }
  }

  function onSearchKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      find(e.shiftKey);
    } else if (e.key === "Escape" && query !== "") {
      e.preventDefault();
      query = "";
      onQuery();
    }
  }

  function onFollow() {
    if (follow) xt.term.scrollToBottom();
  }

  function onClear() {
    xt.term.clear();
  }

  onMount(() => {
    xt.term.open(body);
    xt.fit.fit();
    const subs = [
      xt.search.onDidChangeResults((r) => (results = r)),
      // Scrolling up (the viewport leaves the bottom) turns Follow off.
      xt.term.onScroll(() => {
        const b = xt.term.buffer.active;
        if (b.viewportY < b.baseY) follow = false;
      }),
    ];
    const onWheel = (e: WheelEvent) => {
      if (e.deltaY < 0) follow = false;
    };
    body.addEventListener("wheel", onWheel, { passive: true });
    const observer =
      typeof ResizeObserver === "function"
        ? new ResizeObserver(() => {
            if (body.clientWidth > 0 && body.clientHeight > 0) xt.fit.fit();
          })
        : null;
    observer?.observe(body);
    const recolor = () => (xt.term.options.theme = xtermTheme(rootCss));
    const themeObserver = new MutationObserver(recolor);
    themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    const scheme = typeof window.matchMedia === "function" ? window.matchMedia("(prefers-color-scheme: dark)") : null;
    scheme?.addEventListener("change", recolor);

    void attach();
    return () => {
      gen++;
      if (streamId !== null) detach(streamId);
      streamId = null;
      subs.forEach((s) => s.dispose());
      body.removeEventListener("wheel", onWheel);
      observer?.disconnect();
      themeObserver.disconnect();
      scheme?.removeEventListener("change", recolor);
      xt.term.dispose();
    };
  });
</script>

<div class="logview">
  <div class="toolbar">
    <input
      type="text"
      class="search"
      placeholder="Search logs"
      aria-label="Search logs"
      bind:value={query}
      oninput={onQuery}
      onkeydown={onSearchKey}
    />
    <span class="count">{count}</span>
    <button class="btn icon" title="Previous match" aria-label="Previous match" disabled={query === ""} onclick={() => find(true)}>
      <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m18 15-6-6-6 6" /></svg>
    </button>
    <button class="btn icon" title="Next match" aria-label="Next match" disabled={query === ""} onclick={() => find()}>
      <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
    </button>
    <span class="spacer"></span>
    <label><input type="checkbox" bind:checked={follow} onchange={onFollow} /> Follow</label>
    <label><input type="checkbox" bind:checked={timestamps} onchange={() => void attach()} /> Timestamps</label>
    <select class="btn" aria-label="Range" bind:value={range} onchange={() => void attach()}>
      {#each RANGES as r (r)}<option value={r}>{rangeLabel(r)}</option>{/each}
    </select>
    <button class="btn" onclick={onClear}>Clear</button>
  </div>
  <div class="logs"><div class="body" data-testid="log-body" bind:this={body}></div></div>
</div>

<style>
  .logview {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    min-width: 0;
  }
  .toolbar {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 10px 16px 8px;
    color: var(--muted);
    font-size: 12px;
    flex: none;
    min-width: 0;
  }
  .search {
    font: inherit;
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--card);
    color: var(--text);
    width: 220px;
    min-width: 80px;
  }
  .count {
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  label {
    display: inline-flex;
    gap: 5px;
    align-items: center;
    white-space: nowrap;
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
    flex: none;
  }
  .btn.icon {
    padding: 4px 5px;
  }
  .btn:hover:not(:disabled) {
    background: var(--card-hover);
  }
  .btn:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .logs {
    flex: 1;
    min-height: 0;
    margin: 0 16px 16px;
    padding: 8px 4px 4px 12px;
    background: var(--window);
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
  }
  .body {
    width: 100%;
    height: 100%;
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
