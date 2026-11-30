// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { TerminalInfo } from "../generated/TerminalInfo";

const ipc = vi.hoisted(() => ({
  openTerminal: vi.fn(async (_id: number) => "42"),
  closeTerminal: vi.fn(async (_id: string) => {}),
}));
const select = vi.hoisted(() => vi.fn(async (_s: unknown) => {}));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/selection.svelte", () => ({ select: (s: unknown) => select(s) }));

import { newTerminalTarget, openTerminalFor, requestCloseTerminal } from "./actions";
import CloseTerminalDialog from "./CloseTerminalDialog.svelte";

const term = (over: Partial<TerminalInfo> = {}): TerminalInfo => ({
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

beforeEach(() => vi.clearAllMocks());
afterEach(() => cleanup());

describe("newTerminalTarget", () => {
  it("new_terminal_target_repo", () => {
    expect(newTerminalTarget({ kind: "repo", repoId: 3 })).toBe(3);
  });
  it("new_terminal_target_branch", () => {
    expect(newTerminalTarget({ kind: "branch", repoId: 4, name: "x" })).toBe(4);
  });
  it("new_terminal_target_terminal", () => {
    expect(newTerminalTarget({ kind: "terminal", repoId: 5, terminalId: "9" })).toBe(5);
  });
  it("new_terminal_target_none_or_inactive", () => {
    expect(newTerminalTarget({ kind: "none" })).toBeNull();
    expect(newTerminalTarget({ kind: "repo", repoId: 3 }, { kind: "inactive" })).toBeNull();
    expect(
      newTerminalTarget({ kind: "repo", repoId: 3 }, { kind: "active", reasons: ["manual"], until: null }),
    ).toBe(3);
  });
});

describe("openTerminalFor", () => {
  it("opens_then_selects_the_new_terminal", async () => {
    await openTerminalFor(9);
    expect(ipc.openTerminal).toHaveBeenCalledWith(9);
    expect(select).toHaveBeenCalledWith({ kind: "terminal", repoId: 9, terminalId: "42" });
  });
});

describe("requestCloseTerminal", () => {
  it("close_confirms_only_when_running", async () => {
    render(CloseTerminalDialog);
    requestCloseTerminal(term());
    expect(ipc.closeTerminal).toHaveBeenCalledWith("7");
    expect(screen.queryByRole("dialog")).toBeNull();

    ipc.closeTerminal.mockClear();
    const running = term({ running: true, foreground: { pid: 3, label: "npm run dev" } });
    requestCloseTerminal(running);
    expect(ipc.closeTerminal).not.toHaveBeenCalled();
    expect(await screen.findByText("Stop npm run dev?")).toBeTruthy();
    expect(screen.getByText("Closing the terminal ends it.")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(ipc.closeTerminal).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();

    requestCloseTerminal(running);
    await fireEvent.click(await screen.findByRole("button", { name: "Close" }));
    expect(ipc.closeTerminal).toHaveBeenCalledWith("7");
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("dead_terminal_closes_without_asking", () => {
    requestCloseTerminal(term({ running: true, dead: 1, foreground: { pid: 3, label: "x" } }));
    expect(ipc.closeTerminal).toHaveBeenCalledWith("7");
  });
});
