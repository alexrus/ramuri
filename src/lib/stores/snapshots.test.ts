import { beforeEach, describe, expect, it, vi } from "vitest";
import type { RepoSnapshot } from "../generated/RepoSnapshot";

const handlers = new Map<string, (e: { payload: unknown }) => void>();
let resolveGet: (v: RepoSnapshot[]) => void = () => {};

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, h: (e: { payload: unknown }) => void) => {
    handlers.set(name, h);
    return () => handlers.delete(name);
  }),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn((cmd: string) => {
    if (cmd === "get_snapshots") return new Promise((r) => (resolveGet = r));
    return Promise.resolve(null);
  }),
}));

const snap = (version: number): RepoSnapshot => ({
  repoId: 1,
  version,
  status: { kind: "fresh" },
  scanning: false,
  data: null,
  scannedAt: null,
});

describe("snapshots store", () => {
  beforeEach(() => handlers.clear());

  it("startup_race_event_wins", async () => {
    const { snapshots, initSnapshots } = await import("./snapshots.svelte");
    const init = initSnapshots();
    // listener must be registered before get_snapshots is awaited
    await vi.waitFor(() => expect(handlers.has("repo-snapshot")).toBe(true));
    await vi.waitFor(() => expect(resolveGet).toBeTypeOf("function"));
    handlers.get("repo-snapshot")!({ payload: snap(5) });
    resolveGet([snap(3)]);
    await init;
    expect(snapshots.map.get(1)?.version).toBe(5);
  });
});
