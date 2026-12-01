// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  repos: [] as any[],
  running: {} as Record<number, { id: string; shellName: string; foreground: { pid: number; label: string } | null }[]>,
}));
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get repos() {
      return h.repos;
    },
  },
}));
vi.mock("../stores/terminals.svelte", () => ({
  runningTerminals: (id: number) => h.running[id] ?? [],
}));
const ipc = vi.hoisted(() => ({ removeRepo: vi.fn(async (_id: number) => {}) }));
vi.mock("../ipc", () => ipc);

import RemoveRepoDialog from "./RemoveRepoDialog.svelte";

afterEach(() => cleanup());

describe("RemoveRepoDialog", () => {
  it("remove_repo_dialog_counts_child_terminals", () => {
    const repo = { id: 1, root: "/r/shop", name: "shop", identity: null, parent: null };
    h.repos = [repo, { id: 2, root: "/w/a", name: "a", identity: null, parent: 1 }, { id: 3, root: "/w/z", name: "z", identity: null, parent: 9 }];
    h.running = {
      1: [{ id: "t1", shellName: "zsh", foreground: { pid: 1, label: "npm run dev" } }],
      2: [{ id: "t2", shellName: "zsh", foreground: { pid: 2, label: "npm test" } }],
      3: [{ id: "t3", shellName: "zsh", foreground: { pid: 3, label: "other" } }],
    };
    render(RemoveRepoDialog, { repo, onClose: () => {} });
    const lines = Array.from(screen.getByRole("dialog").querySelectorAll("p")).map((p) => p.textContent);
    expect(lines).toEqual([
      "It is removed from Ramuri only. Files on disk are untouched.",
      "npm run dev is running and will be stopped.",
      "npm test is running and will be stopped.",
    ]);
  });

  const repo = { id: 1, root: "/r/shop", name: "shop", identity: null, parent: null };

  it("remove_stays_open_until_resolved", async () => {
    h.repos = [repo];
    h.running = {};
    let resolve!: () => void;
    ipc.removeRepo.mockImplementationOnce(() => new Promise<void>((r) => (resolve = r)));
    const onClose = vi.fn();
    render(RemoveRepoDialog, { repo, onClose });
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(onClose).not.toHaveBeenCalled();
    expect((screen.getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
    resolve();
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
  });

  it("remove_failure_shows_error_and_stays_open", async () => {
    h.repos = [repo];
    h.running = {};
    ipc.removeRepo.mockRejectedValueOnce({ kind: "other", message: "locked", stderr: "", remote: null });
    const onClose = vi.fn();
    render(RemoveRepoDialog, { repo, onClose });
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect((await screen.findByRole("alert")).textContent).toBe("locked");
    expect(onClose).not.toHaveBeenCalled();
    const cancel = screen.getByRole("button", { name: "Cancel" }) as HTMLButtonElement;
    expect(cancel.disabled).toBe(false);
    await fireEvent.click(cancel);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("remove_failure_error_is_inside_the_panel", async () => {
    h.repos = [repo];
    h.running = {};
    ipc.removeRepo.mockRejectedValueOnce({ kind: "other", message: "locked", stderr: "", remote: null });
    render(RemoveRepoDialog, { repo, onClose: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    const alert = await screen.findByRole("alert");
    expect(alert.closest(".dialog")).not.toBeNull();
  });
});
