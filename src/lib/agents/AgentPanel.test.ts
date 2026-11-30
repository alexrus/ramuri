// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { AgentInfo } from "../generated/AgentInfo";
import type { AgentDetail } from "../generated/AgentDetail";
import type { TerminalInfo } from "../generated/TerminalInfo";

const h = vi.hoisted(() => ({
  agent: null as AgentInfo | null,
  agents: {} as Record<string, AgentInfo>,
  terminals: [] as TerminalInfo[],
  hooks: "installed" as string | null,
  defaultDir: "/h/.claude" as string | null,
  showCache: true,
  changed: new Set<() => void>(),
}));
const ipc = vi.hoisted(() => ({
  agentDetail: vi.fn(async (): Promise<AgentDetail | null> => null),
  hideAgent: vi.fn(async () => {}),
  resumeAgent: vi.fn(async () => "T9"),
}));
const sel = vi.hoisted(() => ({ select: vi.fn(async () => {}) }));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/agents.svelte", () => ({
  agentById: (id: string) => h.agents[id] ?? h.agent,
  hooksStatus: { get value() { return h.hooks; } },
  defaultClaudeDir: () => h.defaultDir,
  onAgentsChanged: (fn: () => void) => {
    h.changed.add(fn);
    return () => h.changed.delete(fn);
  },
}));
vi.mock("../stores/terminals.svelte", () => ({ allTerminals: () => h.terminals }));
vi.mock("../stores/settings.svelte", () => ({
  settings: { get value() { return { agentsShowCacheTimer: h.showCache }; } },
}));
vi.mock("../stores/selection.svelte", () => ({
  select: sel.select,
  selection: {
    get repos() {
      return [{ id: 1, root: "/w/shop", name: "shop", identity: null, parent: null }];
    },
  },
}));

import AgentPanel from "./AgentPanel.svelte";
import { clock } from "./clock.svelte";

const NOW = new Date("2026-11-28T12:00:00Z");
const agent = (over: Partial<AgentInfo> = {}): AgentInfo => ({
  sessionId: "s1",
  repoId: 1,
  cwd: "/w/shop",
  title: "Fix login bug",
  state: "done",
  wait: null,
  mayNeedYou: false,
  hooksActive: true,
  closed: false,
  stale: false,
  entrypoint: "cli",
  gitBranch: "feat/x",
  stateSince: "2026-11-28T11:50:00Z",
  cacheExpiresAt: "2026-11-28T12:48:00Z",
  cacheTtlSecs: 3600,
  lastEntryAt: "2026-11-28T11:59:00Z",
  hidden: false,
  backgroundAgents: 0,
  waitingForBackground: false,
  claudeDir: "/h/.claude",
  ...over,
});
const detail = (over: Partial<AgentDetail> = {}): AgentDetail => ({
  sessionId: "s1",
  prompt: "please fix it",
  promptAt: "2026-11-28T11:40:00Z",
  activity: [],
  lastMessage: "All fixed.",
  filesChanged: [{ path: "src/a.ts", added: 3, removed: 1 }],
  ...over,
});
const term = (over: Partial<TerminalInfo> = {}) =>
  ({ id: "T1", repoId: 1, cwd: "/w/shop", foreground: { label: "claude" }, ...over }) as unknown as TerminalInfo;

async function mount(d: AgentDetail | null = detail()) {
  ipc.agentDetail.mockResolvedValue(d);
  render(AgentPanel, { repoId: 1, sessionId: "s1" });
  await vi.waitFor(() => expect(ipc.agentDetail).toHaveBeenCalled());
  await new Promise((r) => setTimeout(r, 0));
}
const openMenu = () => fireEvent.click(screen.getByLabelText("More actions"));

beforeEach(() => {
  clock.now = NOW;
  h.agent = agent();
  h.agents = {};
  h.terminals = [];
  h.hooks = "installed";
  h.defaultDir = "/h/.claude";
  h.showCache = true;
  vi.clearAllMocks();
});
afterEach(cleanup);

describe("AgentPanel", () => {
  it("permission shows the command and no Allow/Deny/reply/Interrupt", async () => {
    h.agent = agent({ state: "needsPermission", wait: { kind: "permission", tool: "Bash", input: "rm -rf dist" } });
    await mount(detail());
    expect(screen.getByText("Wants to run a command")).toBeTruthy();
    expect(screen.getByText("rm -rf dist")).toBeTruthy();
    expect(screen.getByText("Answer it where the agent runs")).toBeTruthy();
    expect(screen.queryByText(/^Allow/)).toBeNull();
    expect(screen.queryByText(/^Deny/)).toBeNull();
    expect(screen.queryByText(/Interrupt/)).toBeNull();
    expect(document.querySelector("textarea, input")).toBeNull();
  });

  it("question options are plain chips, not buttons", async () => {
    h.agent = agent({ state: "asksQuestion", wait: { kind: "question", question: "Which db?", options: ["pg", "sqlite"] } });
    await mount(detail());
    expect(screen.getByText("Which db?")).toBeTruthy();
    expect(screen.getByText("pg").closest("button")).toBeNull();
    expect(screen.getByText("sqlite")).toBeTruthy();
  });

  it("done shows last message, files changed and Review changes", async () => {
    await mount(detail());
    expect(screen.getByText("All fixed.")).toBeTruthy();
    expect(screen.getByText("src/a.ts")).toBeTruthy();
    await fireEvent.click(screen.getByText("Review changes"));
    expect(sel.select).toHaveBeenCalledWith({ kind: "branch", repoId: 1, name: "feat/x" });
  });

  it("Show terminal hidden without a unique terminal, selects it otherwise", async () => {
    await mount();
    expect(screen.queryByText("Show terminal")).toBeNull();
    cleanup();
    h.terminals = [term()];
    await mount();
    await fireEvent.click(screen.getByText("Show terminal"));
    expect(sel.select).toHaveBeenCalledWith({ kind: "terminal", repoId: 1, terminalId: "T1" });
  });

  it("Resume only in the menu for done, and selects the new terminal", async () => {
    await mount();
    expect(screen.queryByText("Resume in a Ramuri terminal")).toBeNull();
    await openMenu();
    await fireEvent.click(screen.getByText("Resume in a Ramuri terminal"));
    await vi.waitFor(() => expect(sel.select).toHaveBeenCalledWith({ kind: "terminal", repoId: 1, terminalId: "T9" }));
    expect(ipc.resumeAgent).toHaveBeenCalledWith("s1");
  });

  it("working for background subagents says it waits for them", async () => {
    h.agent = agent({ state: "working", waitingForBackground: true, backgroundAgents: 1 });
    await mount(detail());
    expect(screen.getByText("working · 10m")).toBeTruthy();
    expect(screen.getByText("waiting for 1 background subagent")).toBeTruthy();
  });

  it("working on its own turn shows no background text", async () => {
    h.agent = agent({ state: "working", waitingForBackground: false, backgroundAgents: 1 });
    await mount(detail());
    expect(screen.queryByText(/background subagent/)).toBeNull();
  });

  it("menu for working agent: no Resume, no Hide, no full transcript", async () => {
    h.agent = agent({ state: "working" });
    await mount(detail());
    await openMenu();
    expect(screen.queryByText("Resume in a Ramuri terminal")).toBeNull();
    expect(screen.queryByText("Hide from list")).toBeNull();
    expect(screen.queryByText(/transcript/)).toBeNull();
    expect(screen.getByText("Copy resume command")).toBeTruthy();
    expect(screen.getByText("Open branch view")).toBeTruthy();
  });

  it("copy resume command prefixes cd", async () => {
    const writeText = vi.fn(async () => {});
    Object.assign(navigator, { clipboard: { writeText } });
    await mount();
    await openMenu();
    await fireEvent.click(screen.getByText("Copy resume command"));
    expect(writeText).toHaveBeenCalledWith("cd '/w/shop' && claude --resume 's1'");
  });

  it.each(["asksQuestion", "needsPermission"] as const)("menu for %s agent offers Hide", async (state) => {
    h.agent = agent({ state });
    await mount(detail());
    await openMenu();
    await fireEvent.click(screen.getByText("Hide from list"));
    await vi.waitFor(() => expect(ipc.hideAgent).toHaveBeenCalledWith("s1"));
  });

  it("Hide hides then selects the card repo", async () => {
    await mount();
    await openMenu();
    await fireEvent.click(screen.getByText("Hide from list"));
    await vi.waitFor(() => expect(sel.select).toHaveBeenCalledWith({ kind: "repo", repoId: 1 }));
    expect(ipc.hideAgent).toHaveBeenCalledWith("s1");
  });

  it("cache line shown for done and waiting, hidden when setting off or working", async () => {
    await mount();
    expect(screen.getByText(/cache warm · 48m left/)).toBeTruthy();
    expect(screen.getByText("1h TTL")).toBeTruthy();
    cleanup();
    h.agent = agent({ state: "needsPermission", wait: { kind: "permission", tool: "Bash", input: "ls" } });
    await mount();
    expect(screen.getByText(/cache warm/)).toBeTruthy();
    cleanup();
    h.agent = agent({ state: "working" });
    await mount();
    expect(screen.queryByText(/cache/)).toBeNull();
    cleanup();
    h.agent = agent();
    h.showCache = false;
    await mount();
    expect(screen.queryByText(/cache/)).toBeNull();
  });

  it("cold cache shows cold and no bar", async () => {
    h.agent = agent({ cacheExpiresAt: "2026-11-28T11:00:00Z" });
    await mount();
    expect(screen.getByText("cold")).toBeTruthy();
    expect(document.querySelector(".cachebar")).toBeNull();
  });

  it("closed shows session closed", async () => {
    h.agent = agent({ closed: true });
    await mount();
    expect(screen.getByText("session closed")).toBeTruthy();
  });

  it("pending tool without hooks reads running, or waiting for permission", async () => {
    h.hooks = "notInstalled";
    h.agent = agent({ state: "working", hooksActive: false });
    await mount(detail({ activity: [{ at: "2026-11-28T11:59:00Z", kind: "tool", text: "Bash ls", pending: true }] }));
    expect(screen.getByText("running, or waiting for permission")).toBeTruthy();
  });

  it("hooks installed but not active for the session still reads running, or waiting for permission", async () => {
    h.hooks = "installed";
    h.agent = agent({ state: "working", hooksActive: false });
    await mount(detail({ activity: [{ at: "2026-11-28T11:59:00Z", kind: "tool", text: "Bash ls", pending: true }] }));
    expect(screen.getByText("running, or waiting for permission")).toBeTruthy();
  });

  it("hooks active for the session drop the running, or waiting for permission note", async () => {
    h.hooks = "installed";
    h.agent = agent({ state: "working", hooksActive: true });
    await mount(detail({ activity: [{ at: "2026-11-28T11:59:00Z", kind: "tool", text: "Bash ls", pending: true }] }));
    expect(screen.getByText("Bash ls")).toBeTruthy();
    expect(screen.queryByText("running, or waiting for permission")).toBeNull();
  });

  it("non-Bash permission names the tool", async () => {
    h.agent = agent({ state: "needsPermission", wait: { kind: "permission", tool: "Edit", input: "src/a.ts" } });
    await mount(detail());
    expect(screen.getByText("Wants to use Edit")).toBeTruthy();
    expect(screen.queryByText("Wants to run a command")).toBeNull();
  });

  it("Show terminal and Resume select the worktree child's terminal row", async () => {
    h.agent = agent({ repoId: 2, cwd: "/w/shop-wt" });
    h.terminals = [term({ repoId: 2, cwd: "/w/shop-wt" } as Partial<TerminalInfo>)];
    await mount();
    await fireEvent.click(screen.getByText("Show terminal"));
    expect(sel.select).toHaveBeenCalledWith({ kind: "terminal", repoId: 2, terminalId: "T1" });
    sel.select.mockClear();
    await openMenu();
    await fireEvent.click(screen.getByText("Resume in a Ramuri terminal"));
    await vi.waitFor(() => expect(sel.select).toHaveBeenCalledWith({ kind: "terminal", repoId: 2, terminalId: "T9" }));
  });

  it("out-of-order detail responses: newer wins", async () => {
    const resolvers: ((d: AgentDetail) => void)[] = [];
    ipc.agentDetail.mockImplementation(() => new Promise<AgentDetail | null>((r) => resolvers.push(r)));
    render(AgentPanel, { repoId: 1, sessionId: "s1" });
    await vi.waitFor(() => expect(resolvers.length).toBe(1));
    h.agent = agent({ stateSince: "2026-11-28T11:55:00Z" });
    h.changed.forEach((f) => f());
    await vi.waitFor(() => expect(resolvers.length).toBe(2));
    resolvers[1](detail({ prompt: "newer prompt" }));
    await new Promise((r) => setTimeout(r, 0));
    resolvers[0](detail({ prompt: "older prompt" }));
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.getByText("newer prompt")).toBeTruthy();
    expect(screen.queryByText("older prompt")).toBeNull();
  });

  it("change to another session does not refetch", async () => {
    await mount();
    ipc.agentDetail.mockClear();
    h.agents = { s2: agent({ sessionId: "s2", state: "working" }) };
    h.changed.forEach((f) => f());
    await new Promise((r) => setTimeout(r, 0));
    expect(ipc.agentDetail).not.toHaveBeenCalled();
    h.agent = agent({ state: "working" });
    h.changed.forEach((f) => f());
    await vi.waitFor(() => expect(ipc.agentDetail).toHaveBeenCalledTimes(1));
  });

  it("resume failure shows an error line", async () => {
    ipc.resumeAgent.mockRejectedValueOnce(new Error("no terminal"));
    await mount();
    await openMenu();
    await fireEvent.click(screen.getByText("Resume in a Ramuri terminal"));
    await vi.waitFor(() => expect(screen.getByRole("alert").textContent).toContain("no terminal"));
  });

  it("detail load failure shows an error line", async () => {
    ipc.agentDetail.mockRejectedValueOnce(new Error("boom"));
    render(AgentPanel, { repoId: 1, sessionId: "s1" });
    await vi.waitFor(() => expect(screen.getByRole("alert").textContent).toContain("boom"));
  });

  it("vanished agent shows unavailable message", async () => {
    h.agent = null;
    await mount(null);
    expect(screen.getByText("This agent is no longer available.")).toBeTruthy();
  });

  it("null detail shows no stale sections", async () => {
    await mount(detail());
    expect(screen.getByText("All fixed.")).toBeTruthy();
    ipc.agentDetail.mockResolvedValue(null);
    h.agent = agent({ state: "working" });
    h.changed.forEach((f) => f());
    await vi.waitFor(() => expect(screen.queryByText("please fix it")).toBeNull());
  });

  it("waiting header uses orange and the hand icon", async () => {
    h.agent = agent({ state: "needsPermission", wait: { kind: "permission", tool: "Bash", input: "ls" } });
    await mount();
    expect(document.querySelector(".hico.wait path[d^='M18 11V6']")).toBeTruthy();
  });

  it("copy resume command sets CLAUDE_CONFIG_DIR for a non-default dir", async () => {
    const writeText = vi.fn(async () => {});
    Object.assign(navigator, { clipboard: { writeText } });
    h.agent = agent({ claudeDir: "/h/claude two" });
    await mount();
    await openMenu();
    await fireEvent.click(screen.getByText("Copy resume command"));
    expect(writeText).toHaveBeenCalledWith("cd '/w/shop' && CLAUDE_CONFIG_DIR='/h/claude two' claude --resume 's1'");
  });

  it("copy resume command sets CLAUDE_CONFIG_DIR while the default dir is unknown", async () => {
    const writeText = vi.fn(async () => {});
    Object.assign(navigator, { clipboard: { writeText } });
    h.defaultDir = null;
    await mount();
    await openMenu();
    await fireEvent.click(screen.getByText("Copy resume command"));
    expect(writeText).toHaveBeenCalledWith("cd '/w/shop' && CLAUDE_CONFIG_DIR='/h/.claude' claude --resume 's1'");
  });

  it("copy command single-quotes cwd and id", async () => {
    const writeText = vi.fn(async () => {});
    Object.assign(navigator, { clipboard: { writeText } });
    h.agent = agent({ cwd: "/w/my proj/it's" });
    await mount();
    await openMenu();
    await fireEvent.click(screen.getByText("Copy resume command"));
    expect(writeText).toHaveBeenCalledWith("cd '/w/my proj/it'\\''s' && claude --resume 's1'");
  });

  it("same state, newer lastEntryAt refetches detail", async () => {
    h.agent = agent({ state: "working" });
    await mount(detail());
    ipc.agentDetail.mockClear();
    h.agent = agent({ state: "working", lastEntryAt: "2026-11-28T11:59:30Z" });
    h.changed.forEach((f) => f());
    await vi.waitFor(() => expect(ipc.agentDetail).toHaveBeenCalledTimes(1));
  });

  it("failed load retries on the next event even if info is unchanged", async () => {
    ipc.agentDetail.mockRejectedValueOnce(new Error("boom"));
    render(AgentPanel, { repoId: 1, sessionId: "s1" });
    await vi.waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    ipc.agentDetail.mockResolvedValue(detail());
    h.changed.forEach((f) => f());
    await vi.waitFor(() => expect(screen.getByText("please fix it")).toBeTruthy());
  });

  it("starting another action clears the error", async () => {
    ipc.resumeAgent.mockRejectedValueOnce(new Error("no terminal"));
    await mount();
    await openMenu();
    await fireEvent.click(screen.getByText("Resume in a Ramuri terminal"));
    await vi.waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    await openMenu();
    await fireEvent.click(screen.getByText("Open branch view"));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("same-key events while a load is pending trigger no second fetch", async () => {
    let resolve: (d: AgentDetail) => void = () => {};
    ipc.agentDetail.mockImplementation(() => new Promise<AgentDetail | null>((r) => (resolve = r)));
    render(AgentPanel, { repoId: 1, sessionId: "s1" });
    await vi.waitFor(() => expect(ipc.agentDetail).toHaveBeenCalledTimes(1));
    h.changed.forEach((f) => f());
    h.changed.forEach((f) => f());
    await new Promise((r) => setTimeout(r, 0));
    expect(ipc.agentDetail).toHaveBeenCalledTimes(1);
    resolve(detail());
  });

  it("Show terminal and Review changes clear the error", async () => {
    h.terminals = [term()];
    ipc.resumeAgent.mockRejectedValue(new Error("no terminal"));
    await mount();
    for (const label of ["Show terminal", "Review changes"]) {
      await openMenu();
      await fireEvent.click(screen.getByText("Resume in a Ramuri terminal"));
      await vi.waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
      await fireEvent.click(screen.getByText(label));
      expect(screen.queryByRole("alert")).toBeNull();
    }
  });
});
