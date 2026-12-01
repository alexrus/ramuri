// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  running: [] as any[],
  removeRepo: vi.fn(async (_id: number) => {}),
  closeTerminals: vi.fn(async (_id: number) => {}),
}));

vi.mock("../ipc", () => ({ removeRepo: h.removeRepo, closeTerminals: h.closeTerminals }));
vi.mock("../stores/terminals.svelte", () => ({ runningTerminals: () => h.running }));
vi.mock("../stores/selection.svelte", () => ({
  selection: { get repos() { return [{ id: 1, root: "/w/core", name: "core", identity: null, parent: null }]; } },
}));

import RemoveSection from "./RemoveSection.svelte";
import CardStates from "../sidebar/CardStates.svelte";

beforeEach(() => {
  h.running = [];
  h.removeRepo.mockClear();
  h.closeTerminals.mockClear();
});
afterEach(cleanup);

const open = () => fireEvent.click(screen.getByRole("button", { name: "Remove repository…" }));
const confirm = () => fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Remove" }));
import { within } from "@testing-library/svelte";

describe("remove section", () => {
  it("remove_without_terminals_calls_remove_repo", async () => {
    render(RemoveSection, { repoId: 1 });
    await open();
    expect(within(screen.getByRole("dialog")).getByText(/Files on disk are untouched/)).toBeTruthy();
    await confirm();
    await waitFor(() => expect(h.removeRepo).toHaveBeenCalledTimes(1));
    expect(h.removeRepo).toHaveBeenCalledWith(1);
    expect(h.closeTerminals).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("remove_lists_running_terminals", async () => {
    h.running = [{ id: "a", shellName: "zsh", foreground: { pid: 9, label: "npm run dev" } }];
    render(RemoveSection, { repoId: 1 });
    await open();
    expect(screen.getByRole("dialog").textContent).toContain("npm run dev is running and will be stopped.");
  });

  it("remove_cancel_does_nothing", async () => {
    render(RemoveSection, { repoId: 1 });
    await open();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(h.removeRepo).not.toHaveBeenCalled();
  });

  it("remove_failure_shown_in_dialog", async () => {
    h.removeRepo.mockRejectedValueOnce({ kind: "other", message: "boom", stderr: "", remote: null });
    render(RemoveSection, { repoId: 1 });
    await open();
    await confirm();
    expect((await screen.findByRole("alert")).textContent).toBe("boom");
  });

  it("card_states_remove_still_works", async () => {
    render(CardStates, {
      repo: { id: 1, root: "/w/core", name: "core", identity: null, parent: null },
      status: { kind: "error", errorKind: "folderMissing", message: "" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await confirm();
    await waitFor(() => expect(h.removeRepo).toHaveBeenCalledWith(1));
  });
});
