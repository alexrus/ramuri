import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
  handler: null as null | ((l: any) => void),
  list: { rev: 0, agents: [] } as any,
  status: "installed" as any,
}));
vi.mock("../ipc", () => ({
  on: async (_e: string, fn: (l: any) => void) => {
    h.handler = fn;
    return () => {};
  },
  listAgents: async () => h.list,
  agentHooksStatus: async () => h.status,
}));

import { agentById, allAgents, hooksStatus, initAgents, onAgentsChanged, refreshHooksStatus } from "./agents.svelte";

const ag = (sessionId: string) => ({ sessionId }) as any;

describe("agents store", () => {
  beforeEach(async () => {
    h.list = { rev: 5, agents: [ag("a"), ag("b")] };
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
    h.handler!({ rev: 4, agents: [] });
    expect(allAgents()).toHaveLength(2);
    expect(seen).not.toHaveBeenCalled();
    h.handler!({ rev: 6, agents: [ag("c")] });
    expect(allAgents().map((a) => a.sessionId)).toEqual(["c"]);
    expect(seen).toHaveBeenCalledTimes(1);
  });

  it("refreshHooksStatus_updates_state", async () => {
    h.status = "outdated";
    await refreshHooksStatus();
    expect(hooksStatus.value).toBe("outdated");
  });
});
