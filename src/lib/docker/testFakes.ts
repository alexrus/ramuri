// Test helpers for the docker views (not shipped: only tests import it).
// Use with `vi.mock("@xterm/xterm", async () => (await import("./testFakes")).xtermModule)` (same for the addons).

/** Stand-in for an xterm.js `Terminal` used by `LogView`. */
export class FakeLogTerm {
  static made: FakeLogTerm[] = [];
  log: string[] = [];
  written: string[] = [];
  element: HTMLElement | undefined;
  disposed = false;
  addons: unknown[] = [];
  buffer = { active: { viewportY: 0, baseY: 0 } };
  options: Record<string, unknown>;
  private scrollCbs: ((y: number) => void)[] = [];

  constructor(options: Record<string, unknown> = {}) {
    this.options = { ...options };
    FakeLogTerm.made.push(this);
  }
  loadAddon(addon: unknown) {
    this.addons.push(addon);
  }
  open(parent: HTMLElement) {
    this.element = document.createElement("div");
    this.element.className = "fake-xterm";
    parent.appendChild(this.element);
  }
  write(data: Uint8Array | string, cb?: () => void) {
    const text = typeof data === "string" ? data : new TextDecoder().decode(data);
    this.written.push(text);
    this.log.push(`write:${text}`);
    queueMicrotask(() => cb?.());
  }
  reset() {
    this.log.push("reset");
  }
  clear() {
    this.log.push("clear");
  }
  scrollToBottom() {
    this.log.push("scrollToBottom");
  }
  dispose() {
    this.disposed = true;
  }
  onScroll(cb: (y: number) => void) {
    this.scrollCbs.push(cb);
    return { dispose: () => (this.scrollCbs = this.scrollCbs.filter((c) => c !== cb)) };
  }
  /** Simulates the viewport moving to `viewportY` with `baseY` lines of scrollback. */
  scroll(viewportY: number, baseY: number) {
    this.buffer.active = { viewportY, baseY };
    this.scrollCbs.forEach((cb) => cb(viewportY));
  }
  text(): string {
    return this.written.join("");
  }
}

export class FakeFitAddon {
  fits = 0;
  fit() {
    this.fits++;
  }
}

export class FakeSearchAddon {
  static made: FakeSearchAddon[] = [];
  calls: string[] = [];
  private cbs: ((r: { resultIndex: number; resultCount: number }) => void)[] = [];
  constructor() {
    FakeSearchAddon.made.push(this);
  }
  findNext(term: string) {
    this.calls.push(`next:${term}`);
    return true;
  }
  findPrevious(term: string) {
    this.calls.push(`prev:${term}`);
    return true;
  }
  clearDecorations() {
    this.calls.push("clear");
  }
  onDidChangeResults(cb: (r: { resultIndex: number; resultCount: number }) => void) {
    this.cbs.push(cb);
    return { dispose: () => (this.cbs = this.cbs.filter((c) => c !== cb)) };
  }
  results(resultIndex: number, resultCount: number) {
    this.cbs.forEach((cb) => cb({ resultIndex, resultCount }));
  }
}

export const xtermModule = { Terminal: FakeLogTerm };
export const fitModule = { FitAddon: FakeFitAddon };
export const searchModule = { SearchAddon: FakeSearchAddon };

/** Fake Tauri `Channel`: every instance is kept so tests can push frames. */
export class FakeChannel {
  static made: FakeChannel[] = [];
  onmessage: (m: ArrayBuffer) => void = () => {};
  constructor() {
    FakeChannel.made.push(this);
  }
}

export function resetFakes() {
  FakeLogTerm.made = [];
  FakeSearchAddon.made = [];
  FakeChannel.made = [];
}
