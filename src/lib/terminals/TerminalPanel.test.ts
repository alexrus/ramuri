// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { TerminalInfo } from "../generated/TerminalInfo";
import { fakeFactory, flush, term } from "./testFakes";

const h = vi.hoisted(() => ({
  emit: null as null | ((list: unknown) => void),
  sel: { kind: "terminal", repoId: 1, terminalId: "7" } as any,
}));
const ipc = vi.hoisted(() => ({
  on: vi.fn(async (_name: string, cb: (p: unknown) => void) => {
    h.emit = cb;
    return () => {};
  }),
  listTerminals: vi.fn(async () => ({ rev: 0, terminals: [] })),
  attachTerminalOutput: vi.fn(async () => 0),
  getTerminalBuffer: vi.fn(async () => new ArrayBuffer(8)),
  ackTerminalOutput: vi.fn(async () => {}),
  writeTerminal: vi.fn(async () => {}),
  writeTerminalBinary: vi.fn(async () => {}),
  clearTerminal: vi.fn(async (_id: string) => {}),
  resizeTerminal: vi.fn(async () => {}),
  interruptTerminal: vi.fn(async (_id: string) => {}),
  openTerminalLink: vi.fn(async () => {}),
  setShownTerminal: vi.fn(async (_id: string | null) => {}),
  markTerminalSeen: vi.fn(async (_id: string) => {}),
}));
const actions = vi.hoisted(() => ({ requestCloseTerminal: vi.fn() }));
vi.mock("../ipc", () => ipc);
vi.mock("./actions", () => actions);
vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    onmessage: (m: ArrayBuffer) => void = () => {};
  },
}));
vi.mock("@tauri-apps/api/path", () => ({ homeDir: async () => "/Users/demo" }));
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get value() {
      return h.sel;
    },
    get repos() {
      return [{ id: 1, root: "/Users/demo/Work/acme-web", name: "acme-web", identity: null, parent: null }];
    },
  },
}));

import { initTerminals } from "../stores/terminals.svelte";
import { initTerminalPool } from "./xtermPool";
import TerminalPanel from "./TerminalPanel.svelte";

let rev = 0;
let stop: (() => void) | null = null;
let fakes: ReturnType<typeof fakeFactory>;

async function show(t: TerminalInfo) {
  h.emit!({ rev: ++rev, terminals: [t] });
  await flush();
  render(TerminalPanel, { repoId: t.repoId, terminalId: t.id });
  await flush();
}

const meta = (key: string) => new KeyboardEvent("keydown", { key, metaKey: true });

beforeEach(async () => {
  vi.clearAllMocks();
  await initTerminals();
  fakes = fakeFactory();
  stop = initTerminalPool(fakes.factory);
});
afterEach(() => {
  cleanup();
  stop?.();
  stop = null;
});

describe("TerminalPanel", () => {
  it("shows_header_and_mounts_the_instance", async () => {
    await show(term({ running: true, foreground: { pid: 48213, label: "npm run dev" }, cwd: "/Users/demo/w/x" }));
    expect(screen.getByText("acme-web / npm run dev")).toBeTruthy();
    expect(screen.getByText("running · pid 48213")).toBeTruthy();
    expect(screen.getByText("~/w/x")).toBeTruthy();
    const body = screen.getByTestId("terminal-body");
    expect(body.contains(fakes.byId("7").term.element!)).toBe(true);
    expect(fakes.byId("7").term.log).toContain("focus");
  });

  it("mounts_once_the_pool_starts_after_the_panel", async () => {
    stop?.();
    h.emit!({ rev: ++rev, terminals: [term()] });
    await flush();
    render(TerminalPanel, { repoId: 1, terminalId: "7" });
    await flush();
    const late = fakeFactory();
    stop = initTerminalPool(late.factory);
    await flush();
    expect(screen.getByTestId("terminal-body").contains(late.byId("7").term.element!)).toBe(true);
  });

  it("interrupt_disabled_when_idle_or_dead", async () => {
    await show(term());
    expect((screen.getByRole("button", { name: "Interrupt" }) as HTMLButtonElement).disabled).toBe(true);
    cleanup();
    await show(term({ foreground: { pid: 3, label: "sleep 9" }, dead: 1 }));
    expect((screen.getByRole("button", { name: "Interrupt" }) as HTMLButtonElement).disabled).toBe(true);
    cleanup();
    await show(term({ foreground: { pid: 3, label: "sleep 9" }, running: true }));
    const btn = screen.getByRole("button", { name: "Interrupt" }) as HTMLButtonElement;
    expect(btn.disabled).toBe(false);
    await fireEvent.click(btn);
    expect(ipc.interruptTerminal).toHaveBeenCalledWith("7");
  });

  it("clear_disabled_when_dead", async () => {
    await show(term({ dead: 2 }));
    expect((screen.getByRole("button", { name: "Clear" }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText("exited 2")).toBeTruthy();
    cleanup();
    await show(term());
    const btn = screen.getByRole("button", { name: "Clear" }) as HTMLButtonElement;
    expect(btn.disabled).toBe(false);
    await fireEvent.click(btn);
    expect(fakes.byId("7").term.log).toContain("clear");
    expect(ipc.clearTerminal).toHaveBeenCalledWith("7");
  });

  it("close_goes_through_request_close", async () => {
    const t = term({ running: true, foreground: { pid: 3, label: "sleep 9" } });
    await show(t);
    await fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(actions.requestCloseTerminal).toHaveBeenCalledWith(t);
  });

  it("cmd_k_clears", async () => {
    await show(term());
    const handler = fakes.byId("7").term.keyHandler!;
    expect(handler(meta("k"))).toBe(false);
    expect(fakes.byId("7").term.log).toContain("clear");
    expect(ipc.clearTerminal).toHaveBeenCalledWith("7");
  });

  it("cmd_c_without_selection_sends_nothing", async () => {
    await show(term());
    const handler = fakes.byId("7").term.keyHandler!;
    expect(handler(meta("c"))).toBe(false);
    expect(ipc.writeTerminal).not.toHaveBeenCalled();
    expect(handler(meta("a"))).toBe(false);
    expect(fakes.byId("7").term.log).toContain("selectAll");
    expect(handler(new KeyboardEvent("keydown", { key: "c", ctrlKey: true }))).toBe(true);
  });

  it("reports_shown_terminal_and_marks_seen", async () => {
    vi.spyOn(document, "hasFocus").mockReturnValue(true);
    await show(term());
    expect(ipc.setShownTerminal).toHaveBeenLastCalledWith("7");
    expect(ipc.markTerminalSeen).toHaveBeenCalledWith("7");
    vi.spyOn(document, "hasFocus").mockReturnValue(false);
    window.dispatchEvent(new Event("blur"));
    expect(ipc.setShownTerminal).toHaveBeenLastCalledWith(null);
    h.sel = { kind: "repo", repoId: 1 };
    cleanup();
    expect(ipc.setShownTerminal).toHaveBeenLastCalledWith(null);
    h.sel = { kind: "terminal", repoId: 1, terminalId: "7" };
  });
});
