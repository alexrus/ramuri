import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
  handler: null as null | ((l: any) => void),
  list: { rev: 0, agents: [] } as any,
  status: "installed" as any,
  fail: false,
  listeners: 0,
}));
vi.mock("../ipc", () => ({
  on: async (_e: string, fn: (l: any) => void) => {
    h.handler = fn;
    h.listeners++;
    return () => {
      h.listeners--;
    };
  },
  listAgents: async () => {
    if (h.fail) throw new Error("boom");
    return h.list;
  },
  agentHooksStatus: async () => h.status,
}));

import { clockRunning, stopClock } from "../agents/clock.svelte";
import { agentById, allAgents, hooksStatus, initAgents, onAgentsChanged, refreshHooksStatus } from "./agents.svelte";

const ag = (sessionId: string) => ({ sessionId }) as any;

let base = 0;

describe("agents store", () => {
  afterEach(() => stopClock());
  beforeEach(async () => {
    h.fail = false;
    base += 100;
    h.list = { rev: base, agents: [ag("a"), ag("b")] };
    await initAgents();
  });

  it("init_loads_and_looks_up", () => {
    expect(allAgents().map((a) => a.sessionId)).toEqual(["a", "b"]);
    expect(agentById("b")?.sessionId).toBe("b");
    expect(agentById("zz")).toBeNull();
  });

  it("newer_rev_wins_stale_ignored", () => {
    const seen = vi.fn();
    onAgentsChanged(seen);
    h.handler!({ rev: base - 1, agents: [] });
    expect(allAgents()).toHaveLength(2);
    expect(seen).not.toHaveBeenCalled();
    h.handler!({ rev: base + 1, agents: [ag("c")] });
    expect(allAgents().map((a) => a.sessionId)).toEqual(["c"]);
    expect(seen).toHaveBeenCalledTimes(1);
  });

  it("refreshHooksStatus_updates_state", async () => {
    h.status = "outdated";
    await refreshHooksStatus();
    expect(hooksStatus.value).toBe("outdated");
  });

  it("init_twice_applies_once", async () => {
    await initAgents();
    expect(h.listeners).toBe(1);
    const seen = vi.fn();
    onAgentsChanged(seen);
    h.handler!({ rev: base + 9, agents: [] });
    expect(seen).toHaveBeenCalledTimes(1);
  });

  it("init_survives_list_failure", async () => {
    h.fail = true;
    base += 100;
    const err = vi.spyOn(console, "error").mockImplementation(() => {});
    await expect(initAgents()).resolves.toBeUndefined();
    h.handler!({ rev: base + 20, agents: [ag("z")] });
    expect(allAgents().map((a) => a.sessionId)).toEqual(["z"]);
    err.mockRestore();
  });

  it("init_starts_clock", () => {
    expect(clockRunning()).toBe(true);
    stopClock();
    expect(clockRunning()).toBe(false);
  });
});
