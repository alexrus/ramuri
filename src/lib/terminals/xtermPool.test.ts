// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TerminalList } from "../generated/TerminalList";
import { RESYNC, fakeFactory, flush, frame, term } from "./testFakes";

const h = vi.hoisted(() => ({
  channels: new Map<string, { onmessage: (m: ArrayBuffer) => void }>(),
  buffers: new Map<string, ArrayBuffer>(),
  emit: null as null | ((list: unknown) => void),
  list: null as unknown,
  channelSeq: 0,
}));
const unregisterCallback = vi.hoisted(() => vi.fn());
const ipc = vi.hoisted(() => ({
  on: vi.fn(async (_name: string, cb: (p: unknown) => void) => {
    h.emit = cb;
    return () => {};
  }),
  listTerminals: vi.fn(async () => h.list),
  attachTerminalOutput: vi.fn(async (id: string, ch: { onmessage: (m: ArrayBuffer) => void }) => {
    h.channels.set(id, ch);
    return 0;
  }),
  getTerminalBuffer: vi.fn(async (id: string) => h.buffers.get(id) ?? new ArrayBuffer(8)),
  ackTerminalOutput: vi.fn(async (_id: string, _o: number) => {}),
  writeTerminal: vi.fn(async (_id: string, _d: string) => {}),
  writeTerminalBinary: vi.fn(async (_id: string, _d: number[]) => {}),
  clearTerminal: vi.fn(async (_id: string) => {}),
  resizeTerminal: vi.fn(async (_id: string, _c: number, _r: number) => {}),
  openTerminalLink: vi.fn(async (_url: string) => {}),
}));
vi.mock("../ipc", () => ipc);
vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    id = 70 + ++h.channelSeq;
    onmessage: (m: ArrayBuffer) => void = () => {};
    // Like the real Channel: cleanupCallback releases the registration by id.
    cleanupCallback() {
      (window as unknown as { __TAURI_INTERNALS__: { unregisterCallback: (id: number) => void } }).__TAURI_INTERNALS__.unregisterCallback(this.id);
    }
  },
}));

import { initTerminals } from "../stores/terminals.svelte";
import { initTerminalPool } from "./xtermPool";

let rev = 0;
const list = (...ids: string[]): TerminalList => ({ rev: ++rev, lastId: 100, terminals: ids.map((id) => term({ id })) });

let stop: (() => void) | null = null;

beforeEach(async () => {
  vi.clearAllMocks();
  (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = { unregisterCallback };
  h.channels.clear();
  h.buffers.clear();
  h.list = list();
  await initTerminals();
});
afterEach(() => {
  vi.restoreAllMocks();
  stop?.();
  stop = null;
  document.documentElement.removeAttribute("data-theme");
});

async function start(...ids: string[]) {
  const fakes = fakeFactory();
  stop = initTerminalPool(fakes.factory);
  h.emit!(list(...ids));
  await flush();
  return fakes;
}

describe("xtermPool", () => {
  it("creates_one_instance_per_terminal_and_loads_its_buffer", async () => {
    h.buffers.set("1", frame(0, "$ "));
    const { made, byId } = await start("1", "2");
    expect(made.map((m) => m.id)).toEqual(["1", "2"]);
    expect(byId("1").term.text()).toBe("$ ");
    expect(ipc.ackTerminalOutput).toHaveBeenCalledWith("1", 2);
    // Options from the brief.
    expect(byId("1").opts.id).toBe("1");
  });

  it("hidden_terminal_keeps_receiving", async () => {
    h.buffers.set("2", frame(0, "$ "));
    const { byId } = await start("1", "2");
    h.channels.get("2")!.onmessage(frame(2, "abc"));
    await flush();
    expect(byId("2").term.text()).toBe("$ abc");
    expect(ipc.ackTerminalOutput).toHaveBeenLastCalledWith("2", 5);
    // Overlap with the buffer is trimmed.
    h.channels.get("2")!.onmessage(frame(4, "cde"));
    await flush();
    expect(byId("2").term.text()).toBe("$ abcde");
    expect(ipc.ackTerminalOutput).toHaveBeenLastCalledWith("2", 7);
  });

  it("frames_before_the_buffer_wait_for_it", async () => {
    let release!: (b: ArrayBuffer) => void;
    ipc.getTerminalBuffer.mockImplementationOnce(() => new Promise((r) => (release = r)));
    const fakes = fakeFactory();
    stop = initTerminalPool(fakes.factory);
    h.emit!(list("3"));
    await flush();
    h.channels.get("3")!.onmessage(frame(2, "xy"));
    await flush();
    expect(fakes.byId("3").term.text()).toBe("");
    release(frame(0, "$ x"));
    await flush();
    expect(fakes.byId("3").term.text()).toBe("$ xy");
  });

  it("resync_rebuilds_from_buffer", async () => {
    h.buffers.set("1", frame(0, "old"));
    const { byId } = await start("1");
    h.buffers.set("1", frame(50, "XYZ"));
    // A resync may also come before any frame; here it follows the first load.
    h.channels.get("1")!.onmessage(RESYNC());
    await flush();
    const log = byId("1").term.log;
    expect(log.slice(-2)).toEqual(["reset", "write:XYZ"]);
    expect(ipc.ackTerminalOutput).toHaveBeenLastCalledWith("1", 53);
    h.channels.get("1")!.onmessage(frame(50, "XYZW"));
    await flush();
    expect(byId("1").term.log.at(-1)).toBe("write:W");
  });

  it("resync_waits_for_pending_writes", async () => {
    h.buffers.set("1", frame(0, "$ "));
    const { byId } = await start("1");
    const t = byId("1").term;
    t.manual = true;
    // xterm still holds "abc" when the resync comes.
    h.channels.get("1")!.onmessage(frame(2, "abc"));
    h.buffers.set("1", frame(5, "XYZ"));
    h.channels.get("1")!.onmessage(RESYNC());
    await flush();
    // Arrives while the rebuild waits behind the backlog: queued, then trimmed.
    h.channels.get("1")!.onmessage(frame(5, "XYZW"));
    t.pump();
    await flush();
    t.pump();
    expect(t.log.slice(-4)).toEqual(["write:abc", "reset", "write:XYZ", "write:W"]);
    expect(ipc.ackTerminalOutput).toHaveBeenLastCalledWith("1", 9);
  });

  it("load acks its end even when not above the last ack", async () => {
    h.buffers.set("1", frame(0, "x".repeat(100)));
    await start("1");
    expect(ipc.ackTerminalOutput).toHaveBeenLastCalledWith("1", 100);
    ipc.ackTerminalOutput.mockClear();
    // The core waits for this ack before sending frames again.
    h.buffers.set("1", frame(97, "abc"));
    h.channels.get("1")!.onmessage(RESYNC());
    await flush();
    expect(ipc.ackTerminalOutput).toHaveBeenCalledWith("1", 100);
  });

  it("failed_buffer_on_resync_keeps_the_screen", async () => {
    h.buffers.set("1", frame(0, "$ "));
    const { byId } = await start("1");
    ipc.getTerminalBuffer.mockRejectedValueOnce(new Error("gone"));
    vi.spyOn(console, "error").mockImplementation(() => {});
    const t = byId("1").term;
    const before = t.log.length;
    h.channels.get("1")!.onmessage(RESYNC());
    await flush();
    // The core sends no frames until the resync is acked: the UI skips to its end.
    expect(ipc.ackTerminalOutput).toHaveBeenLastCalledWith("1", Number.MAX_SAFE_INTEGER);
    h.channels.get("1")!.onmessage(frame(2, "ok"));
    await flush();
    expect(t.log.slice(before)).toEqual(["write:ok"]);
    expect(t.text()).toBe("$ ok");
    // The skip is not recorded as acked: the frame's own ack still goes out.
    expect(ipc.ackTerminalOutput).toHaveBeenLastCalledWith("1", 4);
  });

  it("removed_terminals_are_disposed", async () => {
    const { byId } = await start("1", "2");
    h.emit!(list("2"));
    await flush();
    expect(byId("1").term.disposed).toBe(true);
    expect(byId("2").term.disposed).toBe(false);
  });

  it("input_goes_to_the_pty", async () => {
    const { byId } = await start("1");
    byId("1").term.dataCb!("ls\r");
    byId("1").term.binaryCb!("\x1b[M a");
    expect(ipc.writeTerminal).toHaveBeenCalledWith("1", "ls\r");
    expect(ipc.writeTerminalBinary).toHaveBeenCalledWith("1", [27, 91, 77, 32, 97]);
  });

  it("input_to_a_dead_terminal_is_dropped", async () => {
    const { byId } = await start("1");
    h.emit!({ rev: ++rev, lastId: 100, terminals: [term({ id: "1", dead: 0 })] });
    await flush();
    byId("1").term.dataCb!("ls\r");
    byId("1").term.binaryCb!("\x1b[M a");
    expect(ipc.writeTerminal).not.toHaveBeenCalled();
    expect(ipc.writeTerminalBinary).not.toHaveBeenCalled();
  });

  it("disposing_an_entry_frees_its_channel_callback", async () => {
    await start("1", "2");
    const id = (h.channels.get("1") as unknown as { id: number }).id;
    h.emit!(list("2"));
    await flush();
    expect(unregisterCallback).toHaveBeenCalledTimes(1);
    expect(unregisterCallback).toHaveBeenCalledWith(id);
  });

  it("links_only_http", async () => {
    const { byId } = await start("1");
    const onLink = byId("1").opts.onLink;
    onLink("https://x");
    onLink("http://y/z");
    onLink("file:///x");
    onLink("javascript:alert(1)");
    expect(ipc.openTerminalLink.mock.calls).toEqual([["https://x"], ["http://y/z"]]);
  });

  it("theme_change_recolors", async () => {
    const { made } = await start("1", "2");
    const before = made.map((m) => m.term.options.theme);
    expect(before[0]).toHaveProperty("brightWhite");
    document.documentElement.setAttribute("data-theme", "dark");
    await flush();
    made.forEach((m, i) => {
      expect(m.term.options.theme).toBeDefined();
      expect(m.term.options.theme).not.toBe(before[i]);
    });
  });
});
