import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
  handler: null as null | ((l: any) => void),
  list: { rev: 0, agents: [] } as any,
  status: [] as any,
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

import { clockRunning, stopClock } from "../ui/clock.svelte";
import {
  agentById,
  allAgents,
  defaultClaudeDir,
  defaultCodexDir,
  hooksHintTools,
  hooksStatus,
  initAgents,
  onAgentsChanged,
  refreshHooksStatus,
} from "./agents.svelte";

const ag = (sessionId: string) => ({ sessionId }) as any;
const row = (dir: string, status: string) => ({ dir, configPath: `${dir}/settings.json`, status, hasSessions: true, tool: "claude" }) as any;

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
    h.status = [row("/h/.claude", "outdated")];
    await refreshHooksStatus();
    expect(hooksStatus.value).toEqual([row("/h/.claude", "outdated")]);
  });

  it("default_codex_dir_is_the_first_codex_row", async () => {
    h.status = [row("/h/.claude", "installed"), { ...row("/h/.codex", "installed"), tool: "codex" }];
    await refreshHooksStatus();
    expect(defaultClaudeDir()).toBe("/h/.claude");
    expect(defaultCodexDir()).toBe("/h/.codex");
    h.status = [row("/h/.claude", "installed")];
    await refreshHooksStatus();
    expect(defaultCodexDir()).toBeNull();
  });

  it("default_claude_dir_is_the_first_row", async () => {
    h.status = [row("/h/.claude", "installed"), row("/h/two", "notInstalled")];
    await refreshHooksStatus();
    expect(defaultClaudeDir()).toBe("/h/.claude");
    h.status = [];
    await refreshHooksStatus();
    expect(defaultClaudeDir()).toBeNull();
  });

  it("hint_tools_name_dirs_lacking_hooks", () => {
    expect(hooksHintTools(null)).toBeNull();
    expect(hooksHintTools([])).toBeNull();
    expect(hooksHintTools([row("/a", "installed")])).toBeNull();
    expect(hooksHintTools([row("/a", "installed"), row("/b", "notInstalled")])).toBe("Claude Code");
    expect(hooksHintTools([row("/a", "outdated"), row("/b", "notInstalled")])).toBe("Claude Code");
  });

  it("hint_ignores_codex_home_without_sessions", () => {
    const codex = (status: string, hasSessions: boolean) =>
      ({ ...row("/h/.codex", status), configPath: "/h/.codex/config.toml", tool: "codex", hasSessions }) as any;
    expect(hooksHintTools([row("/h/.claude", "installed"), codex("notInstalled", false)])).toBeNull();
    expect(hooksHintTools([row("/h/.claude", "installed"), codex("notInstalled", true)])).toBe("Codex");
    expect(hooksHintTools([row("/h/.claude", "installed"), codex("outdated", true)])).toBe("Codex");
    expect(hooksHintTools([row("/h/.claude", "notInstalled"), codex("notInstalled", false)])).toBe("Claude Code");
    expect(hooksHintTools([row("/h/.claude", "notInstalled"), codex("notInstalled", true)])).toBe("Claude Code and Codex");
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
