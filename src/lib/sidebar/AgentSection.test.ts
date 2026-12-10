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
  claudeDir: "/h/.claude",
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

  it("two_lines_with_model_context_cache", () => {
    const a = agent({
      state: "working", model: "claude-opus-5-5", contextTokens: 92_000, contextWindow: 200_000,
      cacheExpiresAt: new Date(NOW.getTime() + 4 * 60_000).toISOString(),
    });
    const { container } = render(AgentSection, props([a]));
    expect(container.querySelector(".ag .tag.tag-work")?.textContent).toBe("working");
    expect(container.querySelector(".l2 .model")?.textContent).toBe("Opus 5.5");
    expect(container.querySelector(".l2 .ctx")?.textContent).toBe("46%");
    expect(container.querySelector(".l2 .cache")?.textContent).toContain("4m");
    expect(container.querySelector('.ic [data-icon="claude"]')).not.toBeNull();
  });

  it("needs_you_row_stands_out", () => {
    const { container } = render(
      AgentSection,
      props([agent({ sessionId: "w", state: "needsPermission" })], { selectedSessionId: "w" }),
    );
    const row = container.querySelector(".ag")!;
    expect(row.classList.contains("wait")).toBe(true);
    expect(row.classList.contains("selected")).toBe(true);
    expect(row.querySelector(".bang")).toBeNull();
    expect(row.querySelector(".tag.tag-wait")?.textContent).toBe("needs you");
  });

  it("may_need_you_tag", () => {
    const { container } = render(AgentSection, props([agent({ state: "working", mayNeedYou: true })]));
    expect(container.querySelector(".ag.hint")).not.toBeNull();
    expect(container.querySelector(".tag.tag-hint")?.textContent).toBe("may need you");
    expect(container.querySelector(".bang")).toBeNull();
  });

  it("lanes_per_running_unit", () => {
    const { container } = render(AgentSection, props([agent({ state: "working", backgroundAgents: 2 })]));
    expect(container.querySelectorAll(".lanes .lane").length).toBe(3);
    expect(container.querySelectorAll(".lanes .lane.sub").length).toBe(2);
    cleanup();
    const bg = render(
      AgentSection,
      props([agent({ state: "working", waitingForBackground: true, backgroundAgents: 1 })]),
    );
    expect(bg.container.querySelectorAll(".lanes .lane").length).toBe(1);
    expect(bg.container.querySelectorAll(".lanes .lane.sub").length).toBe(1);
    cleanup();
    const done = render(AgentSection, props([agent({ backgroundAgents: 2 })]));
    expect(done.container.querySelector(".lanes")).toBeNull();
  });

  it("cache_hidden_when_disabled_and_cold_marked", () => {
    const cold = agent({ cacheExpiresAt: new Date(NOW.getTime() - 60_000).toISOString() });
    const on = render(AgentSection, props([cold]));
    expect(on.container.querySelector(".cache.cold")?.textContent).toContain("cold");
    cleanup();
    const off = render(AgentSection, props([cold], { showCacheTimer: false }));
    expect(off.container.querySelector(".cache")).toBeNull();
  });

  it("no_stray_dots_when_parts_missing", () => {
    const { container } = render(AgentSection, props([agent({ model: "claude-opus-5-5" })]));
    expect(container.querySelectorAll(".l2 .dot").length).toBe(0);
  });

  it("shows_worktree_name_for_child_agent", () => {
    const a = agent({ repoId: 9, state: "working" });
    const { container } = render(AgentSection, props([a], { worktreeNames: new Map([[9, "checkout-fix"]]) }));
    expect(container.querySelector(".l2 .where")?.textContent).toBe("checkout-fix");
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

describe("AgentSection collapsed", () => {
  it("hides_rows_and_hint_when_collapsed", () => {
    const { container } = render(AgentSection, props([agent({ state: "working" })], { collapsed: true, showHint: true }));
    expect(screen.getByText("Agents · 1")).toBeTruthy();
    expect(container.querySelector(".ag")).toBeNull();
    expect(container.querySelector(".hint-line")).toBeNull();
  });

  it("collapsed_header_shows_needs_you_when_an_agent_waits", () => {
    const { container } = render(
      AgentSection,
      props([agent({ sessionId: "a", state: "asksQuestion" }), agent({ sessionId: "b", state: "working" })], { collapsed: true }),
    );
    expect(container.querySelector(".sub-h .tag-wait")?.textContent).toBe("needs you");
  });

  it("collapsed_needs_you_is_right_aligned", () => {
    const { container } = render(AgentSection, props([agent({ state: "asksQuestion" })], { collapsed: true }));
    // after the flex spacer, so it sits at the right edge
    expect(container.querySelector(".sub-h .sp ~ .tag-wait")).not.toBeNull();
  });

  it("collapsed_header_has_no_tag_for_working_or_may_need_you", () => {
    const { container } = render(
      AgentSection,
      props([agent({ sessionId: "a", state: "working", mayNeedYou: true }), agent({ sessionId: "b", state: "working" })], {
        collapsed: true,
      }),
    );
    expect(container.querySelector(".sub-h .tag")).toBeNull();
  });

  it("expanded_header_has_no_tag", () => {
    const { container } = render(AgentSection, props([agent({ state: "asksQuestion" })]));
    expect(container.querySelector(".sub-h .tag")).toBeNull();
  });

  it("chevron_calls_toggle", async () => {
    const onToggleCollapsed = vi.fn();
    render(AgentSection, props([agent({})], { onToggleCollapsed }));
    await fireEvent.click(screen.getByRole("button", { name: "Collapse Agents" }));
    expect(onToggleCollapsed).toHaveBeenCalledTimes(1);
  });
});
