import { Channel } from "@tauri-apps/api/core";
import { Terminal, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import "@xterm/xterm/css/xterm.css";
import {
  ackTerminalOutput,
  attachTerminalOutput,
  clearTerminal,
  getTerminalBuffer,
  openTerminalLink,
  resizeTerminal,
  writeTerminal,
  writeTerminalBinary,
} from "../ipc";
import { allTerminals, onTerminalsChanged, terminalById } from "../stores/terminals.svelte";
import { parseFrame, trimFrame, type Frame } from "./frames";
import { terminalKeyAction } from "./keys";
import { rootCss, xtermTheme } from "./xtermTheme";

/** The part of an xterm.js `Terminal` the pool uses (tests pass a fake). */
export interface XtermTerminal {
  readonly element: HTMLElement | undefined;
  readonly cols: number;
  readonly rows: number;
  options: { theme?: ITheme };
  open(parent: HTMLElement): void;
  write(data: Uint8Array | string, callback?: () => void): void;
  reset(): void;
  clear(): void;
  focus(): void;
  selectAll(): void;
  hasSelection(): boolean;
  dispose(): void;
  attachCustomKeyEventHandler(handler: (e: KeyboardEvent) => boolean): void;
  onData(listener: (data: string) => void): { dispose(): void };
  onBinary(listener: (data: string) => void): { dispose(): void };
}

export interface XtermOptions {
  id: string;
  theme: ITheme;
  /** Link activation; the pool opens only `http(s)` URLs. */
  onLink: (url: string) => void;
}

export interface XtermHandle {
  term: XtermTerminal;
  /** Resizes the terminal to its parent element (no-op while it has no size). */
  fit(): void;
}

export type XtermFactory = (opts: XtermOptions) => XtermHandle;

/** The real xterm.js terminal with the fit, web-links and Unicode 11 addons. */
export const realXterm: XtermFactory = ({ theme, onLink }) => {
  const term = new Terminal({
    cols: 80,
    rows: 24,
    scrollback: 10_000,
    fontFamily: 'ui-monospace, "SF Mono", Menlo, monospace',
    fontSize: 12,
    macOptionIsMeta: false,
    // `term.unicode` is a proposed API.
    allowProposedApi: true,
    theme,
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.loadAddon(new WebLinksAddon((_event, uri) => onLink(uri)));
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = "11";
  return { term, fit: () => fit.fit() };
};

/** Opens `url` in the default browser when it is `http(s)`; anything else is ignored. */
export function openLinkIfHttp(url: string): void {
  if (!/^https?:\/\//i.test(url)) return;
  void openTerminalLink(url).catch((e) => console.error("open_terminal_link failed", e));
}

interface Entry {
  id: string;
  term: XtermTerminal;
  fit: () => void;
  /** Wrapper the terminal is opened in; moves between the panel and the hidden container. */
  host: HTMLDivElement;
  channel: Channel<ArrayBuffer>;
  /** Stream offset just past the bytes the terminal holds. */
  heldEnd: number;
  /** Highest offset acked. */
  acked: number;
  /** A buffer (re)load is in flight: frames wait in `queue`. */
  loading: boolean;
  queue: Frame[];
  /** Bumped by every load; an older load's result is dropped. */
  gen: number;
  /** Size last sent with `resize_terminal`. */
  sent: { cols: number; rows: number } | null;
  subs: { dispose(): void }[];
  disposed: boolean;
}

interface Pool {
  factory: XtermFactory;
  container: HTMLElement;
  ownsContainer: boolean;
  entries: Map<string, Entry>;
}

let pool: Pool | null = null;
let cleanup: (() => void) | null = null;
/** Called after the pool's instances changed (a panel may be waiting for its one). */
const listeners = new Set<() => void>();

/** `force`: send even when not above the last ack (a reload's ack, which the core waits for). */
function ack(e: Entry, offset: number, force = false) {
  if (e.disposed || (!force && offset <= e.acked)) return;
  e.acked = Math.max(e.acked, offset);
  void ackTerminalOutput(e.id, offset).catch((err) => console.error("ack_terminal_output failed", err));
}

/**
 * Without a buffer to reload, tells the core to go on live from its end
 * (it clamps the offset; after a resync it sends nothing until an ack).
 * Not recorded in `e.acked`, so later frames' acks still go out.
 */
function skipToEnd(e: Entry) {
  if (e.disposed) return;
  void ackTerminalOutput(e.id, Number.MAX_SAFE_INTEGER).catch((err) =>
    console.error("ack_terminal_output failed", err),
  );
}

/** Writes `bytes`; once xterm has parsed them, acks `end`. */
function write(e: Entry, bytes: Uint8Array, end: number, force = false) {
  e.term.write(bytes, () => ack(e, end, force));
}

function push(e: Entry, f: Frame) {
  if (e.loading) {
    e.queue.push(f);
    return;
  }
  const end = f.offset + f.bytes.length;
  const fresh = trimFrame(e.heldEnd, f.offset, f.bytes);
  if (!fresh) {
    ack(e, end);
    return;
  }
  e.heldEnd = end;
  write(e, fresh, end);
}

/** Ends a (re)load: frames that arrived meanwhile go through `push`, trimmed to what is new. */
function finishLoad(e: Entry) {
  e.loading = false;
  const queued = e.queue;
  e.queue = [];
  queued.forEach((f) => push(e, f));
}

/**
 * Rebuilds the screen from `get_terminal_buffer`: reset, write the buffer,
 * then the frames that arrived meanwhile (trimmed to what is new).
 *
 * xterm's `reset()` does not drop writes still queued in xterm, so the reset
 * runs behind them (in the callback of an empty write); otherwise the backlog
 * would be parsed after the reset, on top of the rebuilt screen.
 */
async function load(e: Entry) {
  const gen = ++e.gen;
  // Frames queued before this (re)load precede the resync: the buffer replaces them.
  e.loading = true;
  e.queue = [];
  let buf: Frame | "resync" | null;
  try {
    buf = parseFrame(await getTerminalBuffer(e.id));
  } catch (err) {
    console.error("get_terminal_buffer failed", err);
    buf = null;
  }
  if (e.disposed || gen !== e.gen) return;
  if (buf === null || buf === "resync") {
    // No buffer: keep the current screen and go on with the live frames.
    skipToEnd(e);
    finishLoad(e);
    return;
  }
  const loaded = buf;
  e.term.write(new Uint8Array(0), () => {
    if (e.disposed || gen !== e.gen) return;
    e.term.reset();
    e.heldEnd = loaded.offset + loaded.bytes.length;
    // Always acked: after a resync the core sends no frames until this ack.
    if (loaded.bytes.length > 0) write(e, loaded.bytes, e.heldEnd, true);
    else ack(e, e.heldEnd, true);
    finishLoad(e);
  });
}

function onMessage(e: Entry, msg: ArrayBuffer) {
  if (e.disposed) return;
  let f: Frame | "resync";
  try {
    f = parseFrame(msg);
  } catch (err) {
    console.error("bad terminal frame", err);
    return;
  }
  if (f === "resync") void load(e);
  else push(e, f);
}

function clearEntry(e: Entry) {
  e.term.clear();
  void clearTerminal(e.id).catch((err) => console.error("clear_terminal failed", err));
}

function create(p: Pool, id: string): Entry {
  const { term, fit } = p.factory({ id, theme: xtermTheme(rootCss), onLink: openLinkIfHttp });
  const host = document.createElement("div");
  host.className = "xterm-host";
  host.style.width = "100%";
  host.style.height = "100%";
  p.container.appendChild(host);
  term.open(host);
  const e: Entry = {
    id,
    term,
    fit,
    host,
    channel: new Channel<ArrayBuffer>(),
    heldEnd: 0,
    acked: 0,
    loading: true,
    queue: [],
    gen: 0,
    sent: null,
    subs: [],
    disposed: false,
  };
  e.channel.onmessage = (msg) => onMessage(e, msg);
  e.subs.push(
    term.onData((data) => {
      if (terminalById(id)?.dead != null) return;
      void writeTerminal(id, data).catch((err) => console.error("write_terminal failed", err));
    }),
    term.onBinary((data) => {
      if (terminalById(id)?.dead != null) return;
      const bytes = Array.from(data, (c) => c.charCodeAt(0) & 0xff);
      void writeTerminalBinary(id, bytes).catch((err) => console.error("write_terminal_binary failed", err));
    }),
  );
  term.attachCustomKeyEventHandler((ev) => {
    const action = terminalKeyAction(ev, term.hasSelection());
    if (action === "pass") return true;
    if (ev.type === "keydown") {
      if (action === "clear") {
        ev.preventDefault();
        clearEntry(e);
      } else if (action === "selectAll") {
        ev.preventDefault();
        term.selectAll();
      }
    }
    // `copy` / `none`: xterm ignores the key; the browser and the menu keep it
    // (copy and paste arrive as DOM events xterm handles).
    return false;
  });
  void (async () => {
    try {
      await attachTerminalOutput(id, e.channel);
    } catch (err) {
      console.error("attach_terminal_output failed", err);
      return;
    }
    if (!e.disposed) await load(e);
  })();
  return e;
}

function dispose(e: Entry) {
  e.disposed = true;
  e.channel.onmessage = () => {};
  // Tauri's own cleanup of the callback registration is private in the 2.12 typings.
  (window as unknown as { __TAURI_INTERNALS__?: { unregisterCallback?: (id: number) => void } }).__TAURI_INTERNALS__?.unregisterCallback?.(e.channel.id);
  e.subs.forEach((s) => s.dispose());
  e.term.dispose();
  e.host.remove();
}

/** Creates instances for new terminals and disposes the ones that are gone. */
function sync(p: Pool) {
  const ids = new Set(allTerminals().map((t) => t.id));
  for (const [id, e] of p.entries) {
    if (!ids.has(id)) {
      dispose(e);
      p.entries.delete(id);
    }
  }
  for (const id of ids) if (!p.entries.has(id)) p.entries.set(id, create(p, id));
  listeners.forEach((fn) => fn());
}

function recolor(p: Pool) {
  const theme = xtermTheme(rootCss);
  p.entries.forEach((e) => (e.term.options.theme = theme));
}

/** Off-screen but laid out, so hidden terminals keep measuring and parsing. */
function hide(container: HTMLElement) {
  Object.assign(container.style, {
    position: "fixed",
    left: "-10000px",
    top: "0",
    width: "800px",
    height: "480px",
    overflow: "hidden",
    visibility: "hidden",
    pointerEvents: "none",
  });
  container.setAttribute("aria-hidden", "true");
}

/**
 * Starts the pool (call after `initTerminals`): one xterm.js instance per
 * terminal, created when the terminal appears and kept alive in `container`
 * while not shown. Returns a function that disposes everything.
 */
export function initTerminalPool(factory: XtermFactory = realXterm, container?: HTMLElement): () => void {
  if (pool) disposeTerminalPool();
  const owns = !container;
  const el = container ?? document.body.appendChild(document.createElement("div"));
  hide(el);
  const p: Pool = { factory, container: el, ownsContainer: owns, entries: new Map() };
  pool = p;

  const unsubscribe = onTerminalsChanged(() => sync(p));
  const observer = new MutationObserver(() => recolor(p));
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
  const scheme = typeof window.matchMedia === "function" ? window.matchMedia("(prefers-color-scheme: dark)") : null;
  const onScheme = () => recolor(p);
  scheme?.addEventListener("change", onScheme);
  sync(p);

  cleanup = () => {
    unsubscribe();
    observer.disconnect();
    scheme?.removeEventListener("change", onScheme);
    p.entries.forEach(dispose);
    p.entries.clear();
    if (p.ownsContainer) p.container.remove();
  };
  return disposeTerminalPool;
}

export function disposeTerminalPool(): void {
  cleanup?.();
  cleanup = null;
  pool = null;
}

function entry(id: string): Entry | undefined {
  return pool?.entries.get(id);
}

export const terminalPool = {
  /** `fn` runs whenever instances were created or disposed (also on pool start). */
  subscribe(fn: () => void): () => void {
    listeners.add(fn);
    return () => listeners.delete(fn);
  },
  has(id: string): boolean {
    return entry(id) !== undefined;
  },
  /** Moves the instance into `el` and fits it; `false` when the pool has no such terminal. */
  mount(id: string, el: HTMLElement): boolean {
    const e = entry(id);
    if (!e) return false;
    el.appendChild(e.host);
    this.fit(id);
    return true;
  },
  /**
   * Returns the instance to the hidden container, sized like the panel it
   * left so its `cols` / `rows` stay right.
   */
  unmount(id: string): void {
    const e = entry(id);
    if (!pool || !e || e.host.parentElement === pool.container) return;
    const w = e.host.clientWidth;
    const h = e.host.clientHeight;
    if (w > 0 && h > 0) {
      pool.container.style.width = `${w}px`;
      pool.container.style.height = `${h}px`;
    }
    pool.container.appendChild(e.host);
  },
  /** Fits the instance to its element; reports a changed size to the PTY. */
  fit(id: string): void {
    const e = entry(id);
    if (!e) return;
    e.fit();
    const { cols, rows } = e.term;
    if (e.sent && e.sent.cols === cols && e.sent.rows === rows) return;
    e.sent = { cols, rows };
    void resizeTerminal(id, cols, rows).catch((err) => console.error("resize_terminal failed", err));
  },
  focus(id: string): void {
    entry(id)?.term.focus();
  },
  /** xterm.js clear plus the core's buffer, so a reload does not bring it back. */
  clear(id: string): void {
    const e = entry(id);
    if (e) clearEntry(e);
  },
};
