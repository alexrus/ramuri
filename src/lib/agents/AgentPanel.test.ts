// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import type { AgentInfo } from "../generated/AgentInfo";
import type { AgentDetail } from "../generated/AgentDetail";
import type { AgentEvent } from "../generated/AgentEvent";
import type { SubagentInfo } from "../generated/SubagentInfo";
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
  focusAgent: vi.fn(async (_id: string) => {}),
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
      return [
        { id: 1, root: "/w/shop", name: "shop", identity: null, parent: null },
        { id: 2, root: "/w/shop-wt", name: "shop-wt", identity: null, parent: 1 },
      ];
    },
  },
}));

import AgentPanel from "./AgentPanel.svelte";
import { clock } from "../ui/clock.svelte";
import { sessionDetails } from "./sessionDetails.svelte";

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
  open: false,
  stale: false,
  entrypoint: "cli",
  gitBranch: "feat/x",
  stateSince: "2026-11-28T11:50:00Z",
  cacheExpiresAt: "2026-11-28T12:48:00Z",
  cacheTtlSecs: 3600,
  lastEntryAt: "2026-11-28T11:59:00Z",
  hidden: false,
  backgroundAgents: 0,
  backgroundCommands: 0,
  waitingForBackground: false,
  claudeDir: "/h/.claude",
  subagentsChangedAt: null,
  model: null,
  permissionMode: null,
  contextTokens: null,
  contextWindow: null,
  autoCompactAt: null,
  ...over,
});
const detail = (over: Partial<AgentDetail> = {}): AgentDetail => ({
  sessionId: "s1",
  firstPrompt: "please fix it",
  firstPromptAt: "2026-11-28T11:40:00Z",
  prompt: "please fix it",
  promptAt: "2026-11-28T11:40:00Z",
  activity: [],
  activityDropped: false,
  lastMessage: "All fixed.",
  filesChanged: [{ path: "src/a.ts", added: 3, removed: 1 }],
  subagents: [],
  host: null,
  stats: null,
  ...over,
});
const ev = (at: string, o: Partial<AgentEvent>): AgentEvent => ({
  at: `2026-11-28T${at}:00Z`,
  kind: "tool",
  text: "",
  pending: false,
  tool: null,
  target: null,
  ...o,
});
const turn = [
  ev("11:41", { kind: "text", text: "Looking at totals" }),
  ev("11:42", { tool: "Read", target: "/w/shop/src/a.ts", text: "Read /w/shop/src/a.ts" }),
  ev("11:50", { kind: "text", text: "Running the tests" }),
  ev("11:51", { tool: "Bash", target: "npm test", text: "Running npm test", pending: true }),
];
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
  sessionDetails.open = false;
  vi.clearAllMocks();
});
afterEach(cleanup);

describe("AgentPanel", () => {
  it("permission shows the command and no Allow/Deny/reply/Interrupt", async () => {
    h.agent = agent({ state: "needsPermission", wait: { kind: "permission", tool: "Bash", input: "rm -rf dist" } });
    await mount(detail());
    expect(screen.getByText("Wants to run a command")).toBeTruthy();
    expect(screen.getByText("rm -rf dist")).toBeTruthy();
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

  it("external host shows its button and focuses the session", async () => {
    await mount(detail({ host: { pid: 1, sid: 2, place: { kind: "claudeDesktop", localId: "local_a" } } }));
    await fireEvent.click(screen.getByText("Open in Claude"));
    expect(ipc.focusAgent).toHaveBeenCalledWith("s1");
  });

  it("waiting box has Open agent to answer, same target as the header button", async () => {
    h.agent = agent({ state: "asksQuestion", wait: { kind: "question", question: "Which db?", options: ["pg"] } });
    await mount(detail({ host: { pid: 1, sid: 2, place: { kind: "terminalApp", tty: "/dev/ttys001" } } }));
    await fireEvent.click(screen.getByRole("button", { name: "Open agent to answer" }));
    expect(ipc.focusAgent).toHaveBeenCalledWith("s1");
  });

  it("waiting box has no open button without a target", async () => {
    h.agent = agent({ state: "needsPermission", wait: { kind: "permission", tool: "Bash", input: "ls" } });
    await mount(detail());
    expect(screen.queryByRole("button", { name: "Open agent to answer" })).toBeNull();
  });

  it("focusAgent error shows in the error slot", async () => {
    ipc.focusAgent.mockRejectedValueOnce(new Error("Session is no longer running"));
    await mount(detail({ host: { pid: 1, sid: 2, place: { kind: "vsCode" } } }));
    await fireEvent.click(screen.getByText("Open VS Code"));
    await vi.waitFor(() => expect(screen.getByRole("alert").textContent).toContain("Session is no longer running"));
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
    expect(screen.queryByText("Open branch view")).toBeNull();
  });

  it("menu never offers Open branch view", async () => {
    await mount();
    await openMenu();
    expect(screen.queryByText("Open branch view")).toBeNull();
    expect(screen.getByText("Hide from list")).toBeTruthy();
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

  it("state pill sits on the top row after the title", async () => {
    await mount();
    const pill = document.querySelector(".top .pill");
    expect(pill?.textContent).toBe("done · 10m ago");
    expect(document.querySelector(".substat .pill")).toBeNull();
  });

  it("cache is a flame + time for done and waiting, hidden when setting off or working", async () => {
    await mount();
    const c = screen.getByTitle("prompt cache warm · 48m left");
    expect(c.textContent).toBe("48m");
    expect(c.querySelector("svg")).toBeTruthy();
    expect(c.closest(".substat")).toBeTruthy();
    expect(screen.queryByText(/cache warm/)).toBeNull();
    expect(screen.queryByText(/TTL/)).toBeNull();
    expect(document.querySelector(".cachebar")).toBeNull();
    cleanup();
    h.agent = agent({ state: "needsPermission", wait: { kind: "permission", tool: "Bash", input: "ls" } });
    await mount();
    expect(screen.getByTitle("prompt cache warm · 48m left")).toBeTruthy();
    cleanup();
    h.agent = agent({ state: "working" });
    await mount();
    expect(document.querySelector(".cache")).toBeNull();
    cleanup();
    h.agent = agent();
    h.showCache = false;
    await mount();
    expect(document.querySelector(".cache")).toBeNull();
  });

  it("under a minute shows <1m", async () => {
    h.agent = agent({ cacheExpiresAt: "2026-11-28T12:00:30Z" });
    await mount();
    expect(screen.getByTitle("prompt cache warm · <1m left").textContent).toBe("<1m");
  });

  it("cold cache shows a faint flame with cold", async () => {
    h.agent = agent({ cacheExpiresAt: "2026-11-28T11:00:00Z" });
    await mount();
    const c = screen.getByTitle("prompt cache expired");
    expect(c.textContent).toBe("cold");
    expect(c.classList.contains("cold")).toBe(true);
  });

  it("Claude Code and the place sit in the right block, not on row 2", async () => {
    await mount(detail({ host: { pid: 1, sid: 2, place: { kind: "terminalApp", tty: "/dev/ttys001" } } }));
    const lines = [...document.querySelectorAll(".where .r")].map((e) => e.textContent?.trim());
    expect(lines).toEqual(["Claude Code", "Terminal.app"]);
    expect(document.querySelector(".where svg")).toBeNull();
    const sub = document.querySelector(".substat")!.textContent!;
    expect(sub).not.toContain("Claude Code");
    expect(sub).not.toContain("Terminal.app");
    // the block comes right before the buttons
    expect(document.querySelector(".where")!.nextElementSibling?.classList.contains("acts")).toBe(true);
  });

  it("closed session keeps the where block and says session closed on row 2", async () => {
    h.agent = agent({ closed: true });
    await mount();
    expect(screen.queryByText("Show in Terminal")).toBeNull();
    expect([...document.querySelectorAll(".where .r")].map((e) => e.textContent?.trim())).toEqual(["Claude Code", "terminal"]);
    expect(document.querySelector(".substat")!.textContent).toContain("session closed");
  });

  it("another repo's name stays on row 2", async () => {
    h.agent = agent({ repoId: 2, cwd: "/w/shop-wt" });
    await mount();
    expect(document.querySelector(".substat")!.textContent).toContain("shop-wt");
    expect(document.querySelector(".where")!.textContent).not.toContain("shop-wt");
  });

  it("closed shows session closed", async () => {
    h.agent = agent({ closed: true });
    await mount();
    expect(screen.getByText("session closed")).toBeTruthy();
  });

  it("pending tool without hooks reads running, or waiting for permission", async () => {
    h.hooks = "notInstalled";
    h.agent = agent({ state: "working", hooksActive: false });
    await mount(detail({ activity: [{ at: "2026-11-28T11:59:00Z", kind: "tool", text: "Bash ls", pending: true, tool: "Bash", target: "ls" }] }));
    expect(screen.getByText("running, or waiting for permission")).toBeTruthy();
  });

  it("hooks installed but not active for the session still reads running, or waiting for permission", async () => {
    h.hooks = "installed";
    h.agent = agent({ state: "working", hooksActive: false });
    await mount(detail({ activity: [{ at: "2026-11-28T11:59:00Z", kind: "tool", text: "Bash ls", pending: true, tool: "Bash", target: "ls" }] }));
    expect(screen.getByText("running, or waiting for permission")).toBeTruthy();
  });

  it("hooks active for the session drop the running, or waiting for permission note", async () => {
    h.hooks = "installed";
    h.agent = agent({ state: "working", hooksActive: true });
    await mount(detail({ activity: [{ at: "2026-11-28T11:59:00Z", kind: "tool", text: "Bash ls", pending: true, tool: "Bash", target: "ls" }] }));
    expect(within(document.querySelector(".now") as HTMLElement).getByText("ls")).toBeTruthy();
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
    await vi.waitFor(() => expect(resolvers.length).toBe(2), { timeout: 2500 });
    resolvers[1](detail({ firstPrompt: "newer prompt" }));
    await new Promise((r) => setTimeout(r, 0));
    resolvers[0](detail({ firstPrompt: "older prompt" }));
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
    await vi.waitFor(() => expect(ipc.agentDetail).toHaveBeenCalledTimes(1), { timeout: 2500 });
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
    await vi.waitFor(() => expect(screen.queryByText("please fix it")).toBeNull(), { timeout: 2500 });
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
    await vi.waitFor(() => expect(ipc.agentDetail).toHaveBeenCalledTimes(1), { timeout: 2500 });
  });

  it("failed load retries on the next event even if info is unchanged", async () => {
    ipc.agentDetail.mockRejectedValueOnce(new Error("boom"));
    render(AgentPanel, { repoId: 1, sessionId: "s1" });
    await vi.waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    ipc.agentDetail.mockResolvedValue(detail());
    h.changed.forEach((f) => f());
    await vi.waitFor(() => expect(screen.getByText("please fix it")).toBeTruthy(), { timeout: 2500 });
  });


  it("starting another action clears the error", async () => {
    ipc.resumeAgent.mockRejectedValueOnce(new Error("no terminal"));
    await mount();
    await openMenu();
    await fireEvent.click(screen.getByText("Resume in a Ramuri terminal"));
    await vi.waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    await openMenu();
    await fireEvent.click(screen.getByText("Copy resume command"));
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

  const sub = (o: Partial<SubagentInfo> = {}): SubagentInfo => ({
    agentId: "abcdef1234", description: null, agentType: null, model: null, background: null,
    state: "running", startedAt: "2026-11-28T11:56:00Z", finishedAt: null, steps: 3, lastStepAt: "2026-11-28T11:59:50Z",
    current: null, recent: [], stepTimes: [], ...o,
  });

  /** The card of a subagent; its lane label carries the same name. */
  const card = (name: string) =>
    screen.queryAllByText(name).map((e) => e.closest(".sa")).find((c) => c !== null) ?? null;

  it("renders subagent cards by state", async () => {
    await mount(detail({
      subagents: [
        sub({ agentId: "r1", description: "Explore auth", agentType: "Explore", background: true }),
        sub({ agentId: "d1", description: "Done one", state: "done", finishedAt: "2026-11-28T11:58:00Z" }),
        sub({ agentId: "f1", description: "Failed one", state: "failed", finishedAt: "2026-11-28T11:58:00Z" }),
        sub({ agentId: "s1xxxxxxxx", state: "stopped", finishedAt: "2026-11-28T11:58:00Z" }),
      ],
    }));
    expect(screen.getByText("Subagents · 1 running · 1 failed · 2 done")).toBeTruthy();
    // Running and failed ones are cards; done and stopped ones are lanes with their line on hover.
    expect(document.querySelectorAll(".sa")).toHaveLength(2);
    expect(card("Explore auth")).not.toBeNull();
    expect(screen.getByText("background")).toBeTruthy();
    expect(screen.getByText("Explore")).toBeTruthy();
    expect(card("Failed one")).not.toBeNull();
    expect(screen.getByText(/^failed after 2m/)).toBeTruthy();
    expect(screen.getByText(/^running 4m · 3 steps · last step 10s ago/)).toBeTruthy();
    expect(card("Done one")).toBeNull();
    expect(screen.getByText(/^done in 2m · .* · 3 steps$/)).toBeTruthy();
    expect(screen.getByText("stopped · no activity · 3 steps")).toBeTruthy();
    expect(card("Subagent s1xxxxx")).toBeNull();
  });

  it("each subagent card shows its state icon", async () => {
    await mount(detail({
      subagents: [
        sub({ agentId: "r1", description: "Run" }),
        sub({ agentId: "p1", description: "Perm", state: "needsPermission" }),
        sub({ agentId: "f1", description: "Fail", state: "failed", finishedAt: "2026-11-28T11:58:00Z" }),
      ],
    }));
    const icon = (desc: string) => card(desc)?.querySelector("svg.si");
    expect(icon("Run")?.getAttribute("aria-label")).toBe("running");
    expect(icon("Run")?.classList.contains("spin")).toBe(true);
    expect(icon("Perm")?.getAttribute("aria-label")).toBe("needs permission");
    expect(icon("Fail")?.getAttribute("aria-label")).toBe("failed");
    expect(screen.getByText(/^needs permission · 3 steps · last step 10s ago/)).toBeTruthy();
  });

  it("prompt, then wait box, then lanes, then subagent cards, then steps", async () => {
    h.agent = agent({ state: "needsPermission", wait: { kind: "permission", tool: "Bash", input: "ls" } });
    await mount(detail({ activity: turn, subagents: [sub({ description: "Sub one" })] }));
    const order = (a: Element, b: Element) =>
      Boolean(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);
    const prompt = screen.getByText("please fix it");
    const wait = screen.getByText("Wants to run a command");
    const lanes = screen.getByText("Main agent");
    const subs = screen.getByText(/^Subagents/);
    const steps = screen.getByText("Steps");
    expect(order(prompt, wait)).toBe(true);
    expect(order(wait, lanes)).toBe(true);
    expect(order(lanes, subs)).toBe(true);
    expect(order(subs, steps)).toBe(true);
  });

  it("reloads on each clock tick while a subagent is live", async () => {
    await mount(detail({ subagents: [sub()] }));
    expect(ipc.agentDetail).toHaveBeenCalledTimes(1);
    vi.useFakeTimers();
    try {
      clock.now = new Date(NOW.getTime() + 30_000);
      await vi.advanceTimersByTimeAsync(1100);
      expect(ipc.agentDetail).toHaveBeenCalledTimes(2);
      clock.now = new Date(NOW.getTime() + 60_000);
      await vi.advanceTimersByTimeAsync(1100);
      expect(ipc.agentDetail).toHaveBeenCalledTimes(3);
    } finally {
      vi.useRealTimers();
    }
  });

  it("clock tick does not reload without a live subagent", async () => {
    await mount(detail({ subagents: [sub({ state: "done", finishedAt: "2026-11-28T11:58:00Z" })] }));
    vi.useFakeTimers();
    try {
      clock.now = new Date(NOW.getTime() + 30_000);
      await vi.advanceTimersByTimeAsync(1100);
    } finally {
      vi.useRealTimers();
    }
    expect(ipc.agentDetail).toHaveBeenCalledTimes(1);
  });

  it("hides the subagents section when there are none", async () => {
    await mount(detail({ subagents: [] }));
    expect(screen.queryByText(/^Subagents/)).toBeNull();
  });

  it("Show all reveals finished beyond 10", async () => {
    const subs = Array.from({ length: 12 }, (_, i) =>
      sub({ agentId: `d${i}`, description: `Job ${i}`, state: "failed", finishedAt: "2026-11-28T11:58:00Z" }),
    );
    await mount(detail({ subagents: subs }));
    expect(document.querySelectorAll(".sa")).toHaveLength(10);
    await fireEvent.click(screen.getByText("Show all (12)"));
    expect(document.querySelectorAll(".sa")).toHaveLength(12);
  });

  it("reloads_on_subagents_changed_at", async () => {
    await mount();
    expect(ipc.agentDetail).toHaveBeenCalledTimes(1);
    vi.useFakeTimers();
    try {
      h.agent = agent({ subagentsChangedAt: "2026-11-28T11:59:59Z" });
      h.changed.forEach((f) => f());
      await vi.advanceTimersByTimeAsync(1100);
    } finally {
      vi.useRealTimers();
    }
    expect(ipc.agentDetail).toHaveBeenCalledTimes(2);
  });

  it("detail_loads_throttled", async () => {
    await mount();
    vi.useFakeTimers();
    try {
      for (let i = 1; i <= 5; i++) {
        h.agent = agent({ subagentsChangedAt: `2026-11-28T11:59:5${i}Z` });
        h.changed.forEach((f) => f());
        await vi.advanceTimersByTimeAsync(100);
      }
      await vi.advanceTimersByTimeAsync(1500);
    } finally {
      vi.useRealTimers();
    }
    expect(ipc.agentDetail).toHaveBeenCalledTimes(2);
  });

  it("subagent card ticks every second", async () => {
    vi.useFakeTimers({ now: NOW, toFake: ["setInterval", "clearInterval", "Date"] });
    try {
      await mount(detail({ subagents: [sub({ lastStepAt: "2026-11-28T11:59:57Z" })] }));
      expect(screen.getByText(/last step 3s ago/)).toBeTruthy();
      await vi.advanceTimersByTimeAsync(5000);
      expect(screen.getByText(/last step 8s ago/)).toBeTruthy();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("AgentPanel turn body", () => {
  const now = () => document.querySelector(".now") as HTMLElement;

  it("working shows the prompt, what runs now, steps and files", async () => {
    h.agent = agent({ state: "working" });
    await mount(detail({ activity: turn }));
    expect(within(now()).getByText("Right now")).toBeTruthy();
    expect(within(now()).getByText("Running the tests")).toBeTruthy();
    expect(within(now()).getByText("npm test")).toBeTruthy();
    expect(screen.getByText("please fix it")).toBeTruthy();
    expect(screen.getByText("Steps")).toBeTruthy();
    expect(screen.getByText("Files changed")).toBeTruthy();
    expect(screen.getAllByText("src/a.ts").length).toBeGreaterThan(0);
    expect(screen.queryByText("All fixed.")).toBeNull();
  });

  it("shows the session's first prompt, then the latest message when it is a later one", async () => {
    await mount(detail({ firstPrompt: "build the cart", firstPromptAt: "2026-11-28T10:00:00Z", prompt: "now fix the colors" }));
    const text = document.querySelector(".pr")!.textContent!;
    expect(text).toMatch(/^\s*Prompt.*build the cart.*Latest message.*now fix the colors/s);
  });

  it("a session with one prompt shows it once", async () => {
    await mount();
    expect(screen.getAllByText("please fix it")).toHaveLength(1);
    expect(screen.queryByText(/Latest message/)).toBeNull();
  });

  it("an unread session start shows only the latest message", async () => {
    await mount(detail({ firstPrompt: null, firstPromptAt: null, prompt: "now fix the colors" }));
    expect(screen.getByText(/^Latest message/)).toBeTruthy();
    expect(screen.queryByText(/^Prompt/)).toBeNull();
  });

  it("Right now lists every tool still running, not only the last started", async () => {
    h.agent = agent({ state: "working" });
    await mount(detail({
      activity: [
        ev("11:50", { kind: "text", text: "Checking both" }),
        ev("11:51", { tool: "Bash", target: "npm test", text: "Running npm test", pending: true }),
        ev("11:52", { tool: "Bash", target: "cargo test", text: "Running cargo test", pending: true }),
        ev("11:53", { tool: "Read", target: "/w/shop/src/a.ts", text: "Read /w/shop/src/a.ts" }),
      ],
    }));
    const now = document.querySelector(".now")!.textContent!;
    expect(now).toContain("npm test");
    expect(now).toContain("cargo test");
    expect(now).not.toContain("src/a.ts");
  });

  it("done shows the result once, as markdown", async () => {
    await mount(
      detail({
        lastMessage: "**All** fixed",
        activity: [...turn.slice(0, 3).map((e) => ({ ...e })), ev("11:55", { kind: "text", text: "**All** fixed" })],
      }),
    );
    expect(now().querySelector("strong")?.textContent).toBe("All");
    expect(screen.getAllByText(/fixed/)).toHaveLength(1);
    expect(within(now()).queryByText("Right now")).toBeNull();
  });

  it("waiting shows the box in place of Right now", async () => {
    h.agent = agent({ state: "needsPermission", wait: { kind: "permission", tool: "Bash", input: "ls" } });
    await mount(detail({ activity: turn }));
    expect(within(now()).getByText("Wants to run a command")).toBeTruthy();
    expect(screen.queryByText("Right now")).toBeNull();
  });

  it("shows files relative to the cwd, full path in the title", async () => {
    await mount(detail({ filesChanged: [{ path: "/w/shop/src/a.ts", added: 3, removed: 1 }] }));
    expect(screen.getByText("src/a.ts").getAttribute("title")).toBe("/w/shop/src/a.ts");
  });

  it("an empty turn shows no empty sections", async () => {
    await mount(detail({ firstPrompt: null, prompt: null, activity: [], filesChanged: [], lastMessage: null }));
    for (const t of ["Prompt", "Steps", "Files changed", "Main agent"]) expect(screen.queryByText(t)).toBeNull();
  });

  it("states that the start of the turn is missing", async () => {
    h.agent = agent({ state: "working" });
    await mount(detail({ activity: turn, activityDropped: true }));
    expect(screen.getByText("Earlier activity is not shown")).toBeTruthy();
  });
});

describe("AgentPanel session info", () => {
  const info = { model: "claude-opus-5-5", contextTokens: 142_000, contextWindow: 200_000, permissionMode: "auto" };
  const stats = (over = {}) => ({
    inputTokens: 3_140_000, outputTokens: 48_000, cacheReadTokens: 2_900_000, cacheWriteTokens: 160_000,
    startedAt: "2026-11-28T10:47:00Z", turns: 34, partial: false, ...over,
  });

  it("shows model, context and mode chips", async () => {
    h.agent = agent(info);
    await mount();
    expect(screen.getByText("Opus 5.5").getAttribute("title")).toBe("claude-opus-5-5");
    expect(screen.getByText("ctx 71%").classList.contains("warn")).toBe(true);
    expect(screen.getByText("auto")).toBeTruthy();
  });

  it("hides chips when info is missing", async () => {
    await mount();
    expect(screen.queryByText(/^ctx /)).toBeNull();
    expect(screen.queryByText("Opus 5.5")).toBeNull();
    expect(screen.queryByRole("button", { name: /details/ })).toBeNull();
  });

  it("1M window, no auto-compact window set: percent of the model window", async () => {
    h.agent = agent({ ...info, contextTokens: 93_200, contextWindow: 1_000_000 });
    sessionDetails.open = true;
    await mount(detail({ stats: stats() }));
    expect(screen.getByText("ctx 9%")).toBeTruthy();
    expect(screen.getByText("93k / 1M · 9%")).toBeTruthy();
    expect(screen.getByText("window 1M")).toBeTruthy();
  });

  it("explicit auto-compact window: percent of it", async () => {
    h.agent = agent({ ...info, contextTokens: 93_200, contextWindow: 1_000_000, autoCompactAt: 400_000 });
    sessionDetails.open = true;
    await mount(detail({ stats: stats() }));
    expect(screen.getByText("ctx 23%")).toBeTruthy();
    expect(screen.getByText("93k / 400k · 23%")).toBeTruthy();
    expect(screen.getByText("auto-compact at 400k · window 1M")).toBeTruthy();
  });

  it("details toggle shows the grid and remembers it", async () => {
    h.agent = agent(info);
    await mount(detail({ stats: stats() }));
    expect(screen.queryByText("in 3.1M · out 48k")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: /details/ }));
    expect(screen.getByText("142k / 200k · 71%")).toBeTruthy();
    expect(screen.getByText("in 3.1M · out 48k")).toBeTruthy();
    expect(screen.getByText("cache read 2.9M · write 160k")).toBeTruthy();
    expect(screen.getByText(/1h 12m/)).toBeTruthy();
    expect(screen.getByText("34 turns")).toBeTruthy();
    expect(screen.getByText("/h/.claude")).toBeTruthy();
    expect(screen.getByText("s1")).toBeTruthy();
    cleanup();
    h.agent = agent({ ...info, sessionId: "s2" });
    await mount(detail({ sessionId: "s2", stats: stats() }));
    expect(screen.getByText("in 3.1M · out 48k")).toBeTruthy();
  });

  it("partial stats show lower bounds", async () => {
    h.agent = agent(info);
    sessionDetails.open = true;
    await mount(detail({ stats: stats({ partial: true }) }));
    expect(screen.getByText("in ≥ 3.1M · out ≥ 48k")).toBeTruthy();
    expect(screen.getByText("≥ 34 turns")).toBeTruthy();
    expect(screen.getByText("cache read ≥ 2.9M · write ≥ 160k")).toBeTruthy();
    expect(screen.getByText(/≥ 1h 12m/)).toBeTruthy();
    expect(screen.queryByText(/started/)).toBeNull();
  });

  it("no stats yet hides the token and time rows", async () => {
    h.agent = agent(info);
    sessionDetails.open = true;
    await mount(detail({ stats: null }));
    expect(screen.getByText("142k / 200k · 71%")).toBeTruthy();
    expect(screen.queryByText(/^in /)).toBeNull();
    expect(screen.queryByText(/turns/)).toBeNull();
  });
});
