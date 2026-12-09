// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import AgentSection from "./AgentSection.svelte";
import type { AgentInfo } from "../generated/AgentInfo";

const NOW = new Date("2026-01-01T12:00:00Z");
const iso = (minutesAgo: number) => new Date(NOW.getTime() - minutesAgo * 60_000).toISOString();

const agent = (over: Partial<AgentInfo>): AgentInfo => ({
  sessionId: "s",
  repoId: 1,
  cwd: "/r",
  title: "Title",
  state: "done",
  wait: null,
  mayNeedYou: false,
  hooksActive: false,
  closed: false,
  open: false,
  stale: false,
  entrypoint: "cli",
  gitBranch: null,
  stateSince: iso(5),
  cacheExpiresAt: null,
  cacheTtlSecs: null,
  lastEntryAt: null,
  hidden: false,
  backgroundAgents: 0,
  backgroundCommands: 0,
  waitingForBackground: false,
  tool: "claude",
  homeDir: "/h/.claude",
  subagentsChangedAt: null,
  model: null,
  permissionMode: null,
  contextTokens: null,
  contextWindow: null,
  autoCompactAt: null,
  ...over,
});

const props = (agents: AgentInfo[], over: Record<string, unknown> = {}) => ({
  cardId: 1,
  agents,
  worktreeNames: new Map<number, string>(),
  selectedSessionId: null,
  showCacheTimer: true,
  showHint: false,
  now: NOW,
  onSelect: vi.fn(),
  onDismissHint: vi.fn(),
  onOpenSettings: vi.fn(),
  ...over,
});

afterEach(() => cleanup());

describe("AgentSection", () => {
  it("renders_nothing_when_empty", () => {
    const { container } = render(AgentSection, props([]));
    expect(container.textContent?.trim()).toBe("");
  });

  it("renders_rows_in_sort_order_with_count", () => {
    const list = [
      agent({ sessionId: "d", title: "Done one", state: "done", stateSince: iso(1) }),
      agent({ sessionId: "w", title: "Working one", state: "working", stateSince: iso(2) }),
      agent({ sessionId: "p", title: "Perm one", state: "needsPermission", stateSince: iso(3) }),
    ];
    const { container } = render(AgentSection, props(list));
    expect(screen.getByText(/Agents/).textContent).toContain("3");
    const titles = [...container.querySelectorAll(".ag .lbl")].map((e) => e.textContent);
    expect(titles).toEqual(["Perm one", "Working one", "Done one"]);
  });

  it("waiting_row_has_orange_class_why_and_cache", () => {
    const a = agent({ state: "needsPermission", cacheExpiresAt: new Date(NOW.getTime() + 48 * 60_000).toISOString() });
    const { container } = render(AgentSection, props([a]));
    expect(container.querySelector(".ag.wait")).not.toBeNull();
    expect(screen.getByText("waiting")).toBeTruthy();
    expect(container.querySelector(".cache")?.textContent).toContain("48m");
  });

  it("background_only_row_shows_subagent_count_instead_of_worktree", () => {
    const a = agent({ repoId: 2, state: "working", waitingForBackground: true, backgroundAgents: 2 });
    const { container } = render(AgentSection, props([a], { worktreeNames: new Map([[2, "wt-x"]]) }));
    expect(container.querySelector(".ag .meta .background")?.textContent).toBe("2 subagents");
    expect(container.querySelector(".ag .meta .chipn.background svg.spin")).toBeTruthy();
    expect(screen.queryByText("wt-x")).toBeNull();
  });

  it("done_row_shows_cache_only_when_enabled", () => {
    const a = agent({ cacheExpiresAt: new Date(NOW.getTime() + 48 * 60_000).toISOString() });
    const on = render(AgentSection, props([a]));
    expect(on.container.querySelector(".cache")?.textContent).toContain("48m");
    cleanup();
    const off = render(AgentSection, props([a], { showCacheTimer: false }));
    expect(off.container.querySelector(".cache")).toBeNull();
    expect(off.container.textContent).not.toContain("48m");
  });

  it("waiting_cache_hidden_when_disabled", () => {
    const a = agent({ state: "asksQuestion", cacheExpiresAt: new Date(NOW.getTime() + 10 * 60_000).toISOString() });
    const { container } = render(AgentSection, props([a], { showCacheTimer: false }));
    expect(screen.getAllByText("waiting").length).toBeGreaterThan(0);
    expect(container.querySelector(".cache")).toBeNull();
  });

  it("attention_label_has_triangle_full_and_short_text", () => {
    const a = agent({ state: "asksQuestion" });
    const { container } = render(AgentSection, props([a]));
    const why = container.querySelector(".why")!;
    expect(why.getAttribute("title")).toBe("needs your attention");
    expect(why.querySelector('[data-icon="attention"]')).not.toBeNull();
    expect(why.querySelector(".full")?.textContent).toBe("waiting");
    expect(why.querySelector(".short")?.textContent).toBe("waiting");
  });

  it("permission_label_unchanged", () => {
    const a = agent({ state: "needsPermission" });
    const { container } = render(AgentSection, props([a]));
    const why = container.querySelector(".why")!;
    expect(why.textContent).toBe("waiting");
    expect(why.querySelector('[data-icon="attention"]')).toBeNull();
  });

  it("shows_worktree_name_for_child_agent", () => {
    const a = agent({ repoId: 9, state: "working" });
    render(AgentSection, props([a], { worktreeNames: new Map([[9, "checkout-fix"]]) }));
    expect(screen.getByText("checkout-fix")).toBeTruthy();
  });

  it("click_selects", async () => {
    const p = props([agent({ sessionId: "abc", title: "Pick me" })]);
    render(AgentSection, p);
    await fireEvent.click(screen.getByText("Pick me"));
    expect(p.onSelect).toHaveBeenCalledWith("abc");
  });

  it("hint_links_call_back", async () => {
    const p = props([agent({})], { showHint: true });
    render(AgentSection, p);
    expect(screen.getByText(/Install Claude Code hooks/)).toBeTruthy();
    await fireEvent.click(screen.getByText("Dismiss"));
    await fireEvent.click(screen.getByText("Settings"));
    expect(p.onDismissHint).toHaveBeenCalled();
    expect(p.onOpenSettings).toHaveBeenCalled();
  });

  it("codex_row_has_codex_badge_and_claude_row_claude_badge", () => {
    render(AgentSection, props([agent({ sessionId: "x", tool: "codex", title: "Cx" }), agent({ sessionId: "y", title: "Cl" })]));
    expect(screen.getByLabelText("Codex")).toBeTruthy();
    expect(screen.getByLabelText("Claude Code")).toBeTruthy();
  });

  it("hint_names_the_tool_of_the_agents", () => {
    render(AgentSection, props([agent({ tool: "codex" })], { showHint: true }));
    expect(screen.getByText(/Install Codex hooks/)).toBeTruthy();
    cleanup();
    render(AgentSection, props([agent({ tool: "codex" }), agent({ sessionId: "z" })], { showHint: true }));
    expect(screen.getByText(/Install Claude Code and Codex hooks/)).toBeTruthy();
  });

  it("no_hint_when_not_requested", () => {
    render(AgentSection, props([agent({})]));
    expect(screen.queryByText("Dismiss")).toBeNull();
  });
});

import CardHeader from "./CardHeader.svelte";

describe("CardHeader agent counts", () => {
  const hp = (over: Record<string, unknown>) => ({
    name: "r",
    collapsed: true,
    waiting: 0,
    working: 0,
    onToggleCollapsed: () => {},
    onSelect: () => {},
    onDeactivate: () => {},
    ...over,
  });

  it("shows_counts_only_when_collapsed_and_nonzero", () => {
    const a = render(CardHeader, hp({ waiting: 2, working: 1 }));
    expect(a.container.querySelector(".dot.o")?.textContent).toContain("2");
    expect(a.container.querySelector(".dot.b")?.textContent).toContain("1");
    cleanup();
    const b = render(CardHeader, hp({ waiting: 0, working: 3 }));
    expect(b.container.querySelector(".dot.o")).toBeNull();
    expect(b.container.querySelector(".dot.b")).not.toBeNull();
    cleanup();
    const c = render(CardHeader, hp({ collapsed: false, waiting: 2 }));
    expect(c.container.querySelector(".hcount")).toBeNull();
  });
});
