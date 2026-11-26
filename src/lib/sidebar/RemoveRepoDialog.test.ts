// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/svelte";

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
vi.mock("../ipc", () => ({ removeRepo: vi.fn(async () => {}) }));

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
    render(RemoveRepoDialog, { repo, onClose: () => {}, onError: () => {} });
    const lines = Array.from(screen.getByRole("dialog").querySelectorAll("p")).map((p) => p.textContent);
    expect(lines).toEqual([
      "It is removed from Ramuri only. Files on disk are untouched.",
      "npm run dev is running and will be stopped.",
      "npm test is running and will be stopped.",
    ]);
  });
});
