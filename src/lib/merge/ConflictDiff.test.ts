// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  snaps: {} as Record<number, any>,
  subs: new Set<() => void>(),
}));
const ipc = vi.hoisted(() => ({ getConflictFile: vi.fn() }));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: (id: number) => h.snaps[id] },
  onSnapshotsChanged: (fn: () => void) => {
    h.subs.add(fn);
    return () => h.subs.delete(fn);
  },
}));

import ConflictDiff from "./ConflictDiff.svelte";
import { resetLineWrapOverride, toggleLineWrap } from "../stores/lineWrap.svelte";

const fire = () => h.subs.forEach((f) => f());
const tick = () => new Promise((r) => setTimeout(r, 20));

afterEach(() => {
  cleanup();
  h.subs.clear();
  h.snaps = {};
  vi.clearAllMocks();
  resetLineWrapOverride();
});

describe("ConflictDiff line wrap", () => {
  it("wraps when lineWrap is on", async () => {
    h.snaps = { 1: { version: 1 } };
    ipc.getConflictFile.mockResolvedValue({ lines: [{ region: "ours", text: "x", truncated: false }], tooLarge: false });
    const { container } = render(ConflictDiff, { repoId: 1, file: { path: "a.txt" } as any });
    await waitFor(() => expect(container.querySelector(".lines")).not.toBeNull());
    expect(container.querySelector(".lines")!.classList.contains("wrap")).toBe(true);
    toggleLineWrap();
    await tick();
    expect(container.querySelector(".lines")!.classList.contains("wrap")).toBe(false);
  });
});

describe("ConflictDiff", () => {
  it("refetches only when its repo's snapshot version changes", async () => {
    h.snaps = { 1: { version: 1 }, 2: { version: 1 } };
    ipc.getConflictFile.mockResolvedValue({ lines: [], tooLarge: false });
    render(ConflictDiff, { repoId: 1, file: { path: "a.txt" } as any });
    await waitFor(() => expect(ipc.getConflictFile).toHaveBeenCalledTimes(1));

    h.snaps[2] = { version: 2 };
    fire();
    await tick();
    expect(ipc.getConflictFile).toHaveBeenCalledTimes(1);

    h.snaps[1] = { version: 2 };
    fire();
    await waitFor(() => expect(ipc.getConflictFile).toHaveBeenCalledTimes(2));
  });
});
