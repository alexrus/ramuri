// Test helpers shared by the pool and panel tests (not shipped: only tests import it).
import type { TerminalInfo } from "../generated/TerminalInfo";
import type { XtermFactory, XtermOptions, XtermTerminal } from "./xtermPool";

/** Stand-in for an xterm.js `Terminal`: records what the pool does to it. */
export class FakeTerm implements XtermTerminal {
  log: string[] = [];
  written: Uint8Array[] = [];
  options: XtermTerminal["options"] = {};
  cols = 80;
  rows = 24;
  element: HTMLElement | undefined;
  selection = false;
  keyHandler: ((e: KeyboardEvent) => boolean) | null = null;
  dataCb: ((d: string) => void) | null = null;
  binaryCb: ((d: string) => void) | null = null;
  disposed = false;

  open(parent: HTMLElement) {
    this.element = document.createElement("div");
    this.element.className = "fake-xterm";
    parent.appendChild(this.element);
  }
  /**
   * `true`: writes wait in `pending` until `pump()` parses them, like xterm's
   * write queue (which `reset()` does not drop).
   */
  manual = false;
  pending: { bytes: Uint8Array; cb?: () => void }[] = [];

  write(data: Uint8Array | string, cb?: () => void) {
    const bytes = typeof data === "string" ? new TextEncoder().encode(data) : data;
    if (this.manual) {
      this.pending.push({ bytes, cb });
      return;
    }
    this.parse(bytes);
    queueMicrotask(() => cb?.());
  }
  /** Parses every pending write in order, running callbacks (which may write more). */
  pump() {
    while (this.pending.length > 0) {
      const { bytes, cb } = this.pending.shift()!;
      this.parse(bytes);
      cb?.();
    }
  }
  private parse(bytes: Uint8Array) {
    if (bytes.length === 0) return;
    this.written.push(bytes);
    this.log.push(`write:${new TextDecoder().decode(bytes)}`);
  }
  reset() {
    this.log.push("reset");
  }
  clear() {
    this.log.push("clear");
  }
  focus() {
    this.log.push("focus");
  }
  selectAll() {
    this.log.push("selectAll");
  }
  hasSelection() {
    return this.selection;
  }
  dispose() {
    this.disposed = true;
  }
  attachCustomKeyEventHandler(fn: (e: KeyboardEvent) => boolean) {
    this.keyHandler = fn;
  }
  onData(cb: (d: string) => void) {
    this.dataCb = cb;
    return { dispose: () => (this.dataCb = null) };
  }
  onBinary(cb: (d: string) => void) {
    this.binaryCb = cb;
    return { dispose: () => (this.binaryCb = null) };
  }
  /** Everything written so far, as text. */
  text(): string {
    return this.written.map((b) => new TextDecoder().decode(b)).join("");
  }
}

export interface FakeHandle {
  id: string;
  term: FakeTerm;
  opts: XtermOptions;
  fits: number;
}

/** A factory creating `FakeTerm`s, with every created handle in `made`. */
export function fakeFactory(): { factory: XtermFactory; made: FakeHandle[]; byId: (id: string) => FakeHandle } {
  const made: FakeHandle[] = [];
  const factory: XtermFactory = (opts) => {
    const h: FakeHandle = { id: opts.id, term: new FakeTerm(), opts, fits: 0 };
    h.term.options.theme = opts.theme;
    made.push(h);
    return {
      term: h.term,
      fit: () => {
        h.fits++;
      },
    };
  };
  const byId = (id: string) => {
    const h = made.find((m) => m.id === id);
    if (!h) throw new Error(`no fake terminal ${id}`);
    return h;
  };
  return { factory, made, byId };
}

/** An 8-byte little-endian offset header followed by `text`'s bytes. */
export function frame(offset: number | bigint, text: string): ArrayBuffer {
  const bytes = new TextEncoder().encode(text);
  const buf = new ArrayBuffer(8 + bytes.length);
  new DataView(buf).setBigUint64(0, BigInt(offset), true);
  new Uint8Array(buf, 8).set(bytes);
  return buf;
}

export const RESYNC = (): ArrayBuffer => frame(0xffff_ffff_ffff_ffffn, "");

export const term = (over: Partial<TerminalInfo> = {}): TerminalInfo => ({
  id: "7",
  repoId: 1,
  shellName: "zsh",
  foreground: null,
  running: false,
  exitMarker: null,
  createdAt: "1",
  dead: null,
  cwd: null,
  shellPid: 100,
  ...over,
});

/** Lets queued promise callbacks and microtasks run. */
export async function flush(times = 5): Promise<void> {
  for (let i = 0; i < times; i++) await new Promise((r) => setTimeout(r, 0));
}

