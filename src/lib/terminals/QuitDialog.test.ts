// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import type { RepoInfo } from "../generated/RepoInfo";
import type { RunningProcess } from "../generated/RunningProcess";
import type { TerminalInfo } from "../generated/TerminalInfo";
import type { Selection } from "../stores/selection-logic";

const ipc = vi.hoisted(() => ({
  openTerminal: vi.fn(async (_id: number) => "42"),
  closeTerminal: vi.fn(async (_id: string) => {}),
  confirmQuit: vi.fn(async () => {}),
  hideMainWindow: vi.fn(async () => {}),
}));
const store = vi.hoisted(() => ({
  sel: { kind: "none" } as Selection,
  repos: [] as RepoInfo[],
  terminals: [] as TerminalInfo[],
}));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/selection.svelte", () => ({
  select: vi.fn(async () => {}),
  selection: {
    get value() {
      return store.sel;
    },
    get repos() {
      return store.repos;
    },
  },
}));
vi.mock("../stores/activity.svelte", () => ({ activity: { get: () => undefined } }));
vi.mock("../stores/terminals.svelte", () => ({
  terminalById: (id: string) => store.terminals.find((t) => t.id === id),
}));

import { onMenuClose } from "./actions";
import { quitRequest } from "./quitRequest.svelte";
import QuitDialog from "./QuitDialog.svelte";
import CloseTerminalDialog from "./CloseTerminalDialog.svelte";
import { term } from "./testFakes";

const repo = (id: number, name: string): RepoInfo => ({ id, root: `/r/${name}`, name, identity: null });
const proc = (repoId: number, terminalId: string, label: string): RunningProcess => ({
  repoId,
  terminalId,
  label,
});

beforeEach(() => {
  vi.clearAllMocks();
  store.sel = { kind: "none" };
  store.repos = [repo(1, "web"), repo(2, "api")];
  store.terminals = [];
  quitRequest.clear();
});
afterEach(() => cleanup());

describe("QuitDialog", () => {
  it("quit_dialog_lists_processes_per_repo", async () => {
    render(QuitDialog);
    quitRequest.open([proc(1, "1", "npm run dev"), proc(1, "2", "tail -f log"), proc(2, "3", "cargo watch")]);

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Quit BranchKite?")).toBeTruthy();
    expect(within(dialog).getByText("These will be stopped:")).toBeTruthy();
    const groups = within(dialog).getAllByRole("group");
    expect(groups).toHaveLength(2);
    expect(within(groups[0]).getByText("web")).toBeTruthy();
    expect(within(groups[0]).getAllByRole("listitem").map((li) => li.textContent?.trim())).toEqual([
      "npm run dev",
      "tail -f log",
    ]);
    expect(within(groups[1]).getByText("api")).toBeTruthy();
    expect(within(groups[1]).getAllByRole("listitem").map((li) => li.textContent?.trim())).toEqual([
      "cargo watch",
    ]);
  });

  it("quit_cancel_keeps_terminals", async () => {
    render(QuitDialog);
    quitRequest.open([proc(1, "1", "npm run dev")]);

    await fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.confirmQuit).not.toHaveBeenCalled();
    expect(ipc.closeTerminal).not.toHaveBeenCalled();
  });

  it("quit_confirm_invokes_confirm_quit", async () => {
    render(QuitDialog);
    quitRequest.open([proc(1, "1", "npm run dev")]);

    await fireEvent.click(await screen.findByRole("button", { name: "Quit" }));

    expect(ipc.confirmQuit).toHaveBeenCalledTimes(1);
    expect(ipc.closeTerminal).not.toHaveBeenCalled();
  });
});

describe("onMenuClose", () => {
  it("menu_close_hides_window_without_terminal", () => {
    store.sel = { kind: "branch", repoId: 1, name: "main" };
    onMenuClose();
    expect(ipc.hideMainWindow).toHaveBeenCalledTimes(1);
    expect(ipc.closeTerminal).not.toHaveBeenCalled();
  });

  it("menu_close_on_running_terminal_asks", async () => {
    store.terminals = [term({ id: "7", running: true, foreground: { pid: 3, label: "npm run dev" } })];
    store.sel = { kind: "terminal", repoId: 1, terminalId: "7" };
    render(CloseTerminalDialog);

    onMenuClose();

    expect(await screen.findByText("Stop npm run dev?")).toBeTruthy();
    expect(ipc.closeTerminal).not.toHaveBeenCalled();
    expect(ipc.hideMainWindow).not.toHaveBeenCalled();
  });
});
