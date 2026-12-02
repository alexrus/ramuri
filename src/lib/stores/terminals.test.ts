import { describe, expect, it, vi } from "vitest";

const handlers = new Map<string, (e: { payload: unknown }) => void>();
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, h: (e: { payload: unknown }) => void) => {
    handlers.set(name, h);
    return () => handlers.delete(name);
  }),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string) => (cmd === "list_terminals" ? { rev: 0, lastId: 0, terminals: [] } : null)),
}));

const term = (id: string) => ({
  id, repoId: 1, shellName: "zsh", foreground: null, running: false,
  exitMarker: null, createdAt: "1", dead: null, cwd: null,
});

describe("terminalGone", () => {
  it("is true only for an issued id that is not listed", async () => {
    const { initTerminals, terminalGone } = await import("./terminals.svelte");
    await initTerminals();
    handlers.get("terminals-changed")!({ payload: { rev: 2, lastId: 5, terminals: [term("4")] } });
    expect(terminalGone("5")).toBe(true);
    expect(terminalGone("4")).toBe(false);
    expect(terminalGone("6")).toBe(false);
  });
});
