import { describe, expect, it } from "vitest";
import {
  agentsForCard, backgroundLabel, cacheLabel, cardCounts, isVisible, isWaiting, ramuriTerminalFor,
  goTarget, rowParts, sortAgents, modelLabel, formatTokens, contextLevel, durationLabel, sparkBuckets, stateLabel, subagentHeader, subagentLine, waitingVisibleCount, whereLabel,
} from "./logic";

const NOW = new Date("2026-01-01T12:00:00Z");
const ago = (min: number) => new Date(NOW.getTime() - min * 60_000).toISOString();
const ahead = (min: number) => new Date(NOW.getTime() + min * 60_000).toISOString();

const ag = (o: any = {}): any => ({
  sessionId: "s", repoId: 1, cwd: "/r", title: "t", state: "done", wait: null, mayNeedYou: false, hooksActive: false,
  closed: false, open: false, stale: false, entrypoint: null, gitBranch: null, stateSince: ago(5),
  cacheExpiresAt: ahead(10), cacheTtlSecs: 300, lastEntryAt: null, hidden: false, backgroundAgents: 0, waitingForBackground: false, subagentsChangedAt: null, ...o,
});
const all = { cacheWarm: true, open: true, desktop: false };

describe("visibility", () => {
  it("isWaiting", () => {
    expect(isWaiting(ag({ state: "needsPermission" }))).toBe(true);
    expect(isWaiting(ag({ state: "asksQuestion" }))).toBe(true);
    expect(isWaiting(ag({ state: "working" }))).toBe(false);
  });
  it("working always visible", () => {
    const w = ag({ state: "working", cacheExpiresAt: ago(1), open: false, hidden: true });
    expect(isVisible(w, { cacheWarm: false, open: false, desktop: false }, NOW)).toBe(true);
  });
  it("warm visible, cold not", () => {
    expect(isVisible(ag(), all, NOW)).toBe(true);
    expect(isVisible(ag({ cacheExpiresAt: ago(1) }), all, NOW)).toBe(false);
    expect(isVisible(ag({ cacheExpiresAt: null }), all, NOW)).toBe(false);
  });
  it("waiting cold closed cli is hidden", () => {
    const q = ag({ state: "asksQuestion", cacheExpiresAt: ago(9), open: false, entrypoint: "cli" });
    expect(isVisible(q, all, NOW)).toBe(false);
  });
  it("open cli visible when cold", () => {
    const a = ag({ cacheExpiresAt: ago(1), open: true, entrypoint: "cli" });
    expect(isVisible(a, all, NOW)).toBe(true);
    expect(isVisible(a, { ...all, open: false }, NOW)).toBe(false);
  });
  it("desktop needs its own box", () => {
    const a = ag({ cacheExpiresAt: ago(1), open: true, entrypoint: "claude-desktop" });
    expect(isVisible(a, all, NOW)).toBe(false);
    expect(isVisible(a, { ...all, desktop: true }, NOW)).toBe(true);
  });
  it("cacheWarm off hides warm", () => {
    expect(isVisible(ag({ open: false }), { cacheWarm: false, open: true, desktop: true }, NOW)).toBe(false);
  });
  it("hidden wins", () => {
    const q = ag({ state: "asksQuestion", open: true, entrypoint: "cli", hidden: true });
    expect(isVisible(q, all, NOW)).toBe(false);
  });
});

describe("sort and card", () => {
  it("sort puts waiting first", () => {
    const list = [
      ag({ sessionId: "d-old", stateSince: ago(50) }),
      ag({ sessionId: "w-new", state: "working", stateSince: ago(1) }),
      ag({ sessionId: "p-new", state: "needsPermission", stateSince: ago(2) }),
      ag({ sessionId: "d-new", stateSince: ago(10) }),
      ag({ sessionId: "w-old", state: "working", stateSince: ago(8) }),
      ag({ sessionId: "q-old", state: "asksQuestion", stateSince: ago(9) }),
    ];
    expect(sortAgents(list).map((a) => a.sessionId)).toEqual([
      "q-old", "p-new", "w-new", "w-old", "d-new", "d-old",
    ]);
  });
  it("agentsForCard includes children, filters and sorts", () => {
    const list = [
      ag({ sessionId: "a", repoId: 1 }),
      ag({ sessionId: "b", repoId: 2, state: "working" }),
      ag({ sessionId: "c", repoId: 3 }),
      ag({ sessionId: "d", repoId: 1, cacheExpiresAt: ago(1) }),
    ];
    expect(agentsForCard(list, 1, [2], all, NOW).map((a) => a.sessionId)).toEqual(["b", "a"]);
  });
  it("cardCounts", () => {
    expect(
      cardCounts([ag({ state: "working" }), ag({ state: "needsPermission" }), ag({ state: "asksQuestion" }), ag()]),
    ).toEqual({ waiting: 2, working: 1 });
  });
  it("card counts no hidden waiting agent", () => {
    const list = [ag({ sessionId: "q", state: "asksQuestion", hidden: true })];
    expect(cardCounts(agentsForCard(list, 1, [], all, NOW))).toEqual({ waiting: 0, working: 0 });
  });
});

describe("labels", () => {
  it("cacheLabel rounds down and shows <1m", () => {
    expect(cacheLabel(null, NOW)).toBeNull();
    expect(cacheLabel(ahead(47.5), NOW)).toBe("47m");
    // The shared clock lags up to 30 s, so a fresh 1 h cache can be 60m20s ahead.
    expect(cacheLabel(ahead(60 + 20 / 60), NOW)).toBe("60m");
    expect(cacheLabel(ahead(0.5), NOW)).toBe("<1m");
    expect(cacheLabel(ago(1), NOW)).toBe("cold");
    expect(cacheLabel(NOW.toISOString(), NOW)).toBe("cold");
  });
  it("stateLabel", () => {
    expect(stateLabel(ag({ state: "working", stateSince: ago(4) }), NOW)).toBe("working · 4m");
    expect(stateLabel(ag({ state: "needsPermission", stateSince: ago(3) }), NOW)).toBe("needs permission · 3m");
    expect(stateLabel(ag({ state: "asksQuestion", stateSince: ago(9) }), NOW)).toBe("needs your attention · 9m");
    expect(stateLabel(ag({ state: "asksQuestion", stateSince: "" }), NOW)).toBe("needs your attention");
    expect(stateLabel(ag({ stateSince: ago(12) }), NOW)).toBe("done · 12m ago");
    expect(stateLabel(ag({ stale: true, stateSince: ago(2) }), NOW)).toBe("done · no activity");
    expect(stateLabel(ag({ closed: true, stateSince: ago(12) }), NOW)).toBe("done · 12m ago");
    expect(stateLabel(ag({ stateSince: "" }), NOW)).toBe("done");
  });
  it("whereLabel", () => {
    const ramuri = { kind: "ramuri", terminalId: "t", repoId: 1, label: "Show terminal" } as const;
    const host = (place: any): any => ({ pid: 1, sid: 2, place });
    expect(whereLabel(ag({ entrypoint: "cli" }), ramuri, null)).toBe("Ramuri terminal");
    expect(whereLabel(ag({ entrypoint: "cli" }), null, null)).toBe("terminal");
    expect(whereLabel(ag({ entrypoint: "cli" }), null, host({ kind: "terminalApp", tty: "/dev/ttys1" }))).toBe("Terminal.app");
    expect(whereLabel(ag({ entrypoint: "cli" }), null, host({ kind: "vsCode" }))).toBe("VS Code");
    expect(whereLabel(ag({ entrypoint: "cli" }), null, host({ kind: "claudeDesktop", localId: "local_a" }))).toBe("Claude desktop");
    expect(whereLabel(ag({ entrypoint: "cli" }), null, host({ kind: "other" }))).toBe("terminal");
    expect(whereLabel(ag({ entrypoint: "claude-desktop" }), null, null)).toBe("Claude desktop");
    expect(whereLabel(ag({ entrypoint: "sdk-ts" }), null, null)).toBe("sdk-ts");
    expect(whereLabel(ag({ entrypoint: null }), null, null)).toBeNull();
  });
});

describe("goTarget", () => {
  const t = (id: string, o: any = {}): any => ({
    id, repoId: 1, cwd: "/r", foreground: { pid: 1, label: "claude" }, shellPid: 1, dead: null, ...o,
  });
  const host = (place: any, sid = 77): any => ({ pid: 5, sid, place });
  const term = { kind: "terminalApp", tty: "/dev/ttys1" };
  it("sid_match_wins_over_heuristic", () => {
    expect(goTarget(ag(), host(term), [t("t1", { shellPid: 5 }), t("t2", { shellPid: 77 })])).toEqual({
      kind: "ramuri", terminalId: "t2", repoId: 1, label: "Show terminal",
    });
  });
  it("sid_match_carries_terminal_repo_id", () => {
    expect(goTarget(ag(), host(term), [t("t9", { shellPid: 77, repoId: 9 })])).toEqual({
      kind: "ramuri", terminalId: "t9", repoId: 9, label: "Show terminal",
    });
  });
  it("dead terminal is never a sid match", () => {
    expect(goTarget(ag(), host(term), [t("t2", { shellPid: 77, dead: 0 })])).toEqual({
      kind: "external", label: "Show in Terminal",
    });
  });
  it("external_labels", () => {
    const lbl = (place: any) => goTarget(ag(), host(place), []);
    expect(lbl({ kind: "claudeDesktop", localId: "local_a" })).toEqual({ kind: "external", label: "Open in Claude" });
    expect(lbl(term)).toEqual({ kind: "external", label: "Show in Terminal" });
    expect(lbl({ kind: "vsCode" })).toEqual({ kind: "external", label: "Open VS Code" });
  });
  it("no_host_falls_back_to_heuristic", () => {
    expect(goTarget(ag(), null, [t("t1")])).toEqual({ kind: "ramuri", terminalId: "t1", repoId: 1, label: "Show terminal" });
    expect(goTarget(ag(), null, [])).toBeNull();
  });
  it("other_place_without_terminal_is_null", () => {
    expect(goTarget(ag(), host({ kind: "other" }), [])).toBeNull();
  });
  it("other_place_ignores_heuristic", () => {
    expect(goTarget(ag(), host({ kind: "other" }), [t("t1")])).toBeNull();
  });
  it("closed_agent_is_null", () => {
    expect(goTarget(ag({ closed: true }), host(term), [t("t1", { shellPid: 77 })])).toBeNull();
    expect(goTarget(ag({ closed: true }), null, [t("t1")])).toBeNull();
  });
});

describe("rowParts", () => {
  it("status_priority", () => {
    expect(rowParts(ag({ state: "needsPermission", mayNeedYou: true }), null, NOW).status).toBe("needsYou");
    expect(rowParts(ag({ state: "asksQuestion" }), null, NOW).status).toBe("needsYou");
    expect(rowParts(ag({ state: "working", mayNeedYou: true }), null, NOW).status).toBe("mayNeedYou");
    expect(rowParts(ag({ state: "working" }), null, NOW).status).toBe("working");
    expect(rowParts(ag(), null, NOW).status).toBe("done");
  });
  it("model_where_cache", () => {
    const p = rowParts(ag({ model: "claude-opus-5-5", cacheExpiresAt: ahead(10) }), "feat-x", NOW);
    expect(p.model).toBe("Opus 5.5");
    expect(p.where).toBe("feat-x");
    expect(p.cache).toBe("10m");
    const q = rowParts(ag({ model: null, cacheExpiresAt: null }), null, NOW);
    expect([q.model, q.where, q.cache]).toEqual([null, null, null]);
    expect(rowParts(ag({ state: "working", cacheExpiresAt: ahead(4) }), null, NOW).cache).toBe("4m");
  });
  it("context_uses_auto_compact_then_window", () => {
    expect(rowParts(ag({ contextTokens: 50_000, contextWindow: 200_000, autoCompactAt: null }), null, NOW).context)
      .toEqual({ percent: 25, level: "ok" });
    expect(rowParts(ag({ contextTokens: 90_000, contextWindow: 200_000, autoCompactAt: 100_000 }), null, NOW).context)
      .toEqual({ percent: 90, level: "high" });
  });
  it("context_null_when_unknown", () => {
    expect(rowParts(ag({ contextTokens: null, contextWindow: 200_000, autoCompactAt: null }), null, NOW).context).toBeNull();
    expect(rowParts(ag({ contextTokens: 10, contextWindow: null, autoCompactAt: null }), null, NOW).context).toBeNull();
    expect(rowParts(ag({ contextTokens: 10, contextWindow: 0, autoCompactAt: null }), null, NOW).context).toBeNull();
  });
  it("lanes", () => {
    expect(rowParts(ag({ state: "working", backgroundAgents: 2 }), null, NOW).lanes).toEqual({ main: true, subs: 2 });
    expect(rowParts(ag({ state: "working", waitingForBackground: true, backgroundAgents: 1 }), null, NOW).lanes)
      .toEqual({ main: false, subs: 1 });
    expect(rowParts(ag({ backgroundAgents: 3 }), null, NOW).lanes).toEqual({ main: false, subs: 0 });
    expect(rowParts(ag({ state: "needsPermission", backgroundAgents: 1 }), null, NOW).lanes).toEqual({ main: false, subs: 0 });
  });
});

describe("ramuriTerminalFor", () => {
  const t = (id: string, o: any = {}): any => ({
    id, repoId: 1, cwd: "/r", foreground: { pid: 1, label: "claude" }, ...o,
  });
  const a = ag();
  it("single match", () => {
    expect(ramuriTerminalFor(a, [t("t1"), t("t2", { cwd: "/x" }), t("t3", { foreground: null })])).toBe("t1");
  });
  it("two claude terminals in same folder give no match", () => {
    expect(ramuriTerminalFor(a, [t("t1"), t("t2")])).toBeNull();
  });
  it("none", () => {
    expect(ramuriTerminalFor(a, [t("t1", { repoId: 2 }), t("t2", { foreground: { pid: 2, label: "zsh" } })])).toBeNull();
  });
});

describe("backgroundLabel", () => {
  it("says how many background subagents it waits for", () => {
    const bg = (n: number, w = true) => ag({ state: "working", waitingForBackground: w, backgroundAgents: n });
    expect(backgroundLabel(bg(1))).toBe("waiting for 1 background subagent");
    expect(backgroundLabel(bg(3))).toBe("waiting for 3 background subagents");
    expect(backgroundLabel(bg(1, false))).toBeNull();
    expect(backgroundLabel(bg(0))).toBeNull();
  });
  it("names background commands too", () => {
    const w = (agents: number, commands: number) =>
      ag({ state: "working", waitingForBackground: true, backgroundAgents: agents, backgroundCommands: commands });
    expect(backgroundLabel(w(0, 1))).toBe("waiting for 1 background command");
    expect(backgroundLabel(w(0, 2))).toBe("waiting for 2 background commands");
    expect(backgroundLabel(w(1, 1))).toBe("waiting for 1 background subagent, 1 background command");
  });
});

const sa = (o: any = {}): any => ({
  agentId: "abcdef1234", description: null, agentType: null, model: null, background: null,
  state: "running", startedAt: null, finishedAt: null, steps: 0, lastStepAt: null,
  current: null, recent: [], stepTimes: [], ...o,
});
const secAgo = (s: number) => new Date(NOW.getTime() - s * 1000).toISOString();

describe("subagentHeader", () => {
  it("counts running and finished", () => {
    const l = [sa(), sa(), sa({ state: "needsPermission" }), sa({ state: "failed" })];
    expect(subagentHeader(l)).toBe("Subagents · 3 running · 1 failed");
  });
  it("counts failed apart from done", () => {
    const l = [sa({ state: "failed" }), sa({ state: "done" }), sa({ state: "stopped" })];
    expect(subagentHeader(l)).toBe("Subagents · 1 failed · 2 done");
  });
  it("omits a zero part", () => {
    expect(subagentHeader([sa({ state: "done" }), sa({ state: "stopped" })])).toBe("Subagents · 2 done");
    expect(subagentHeader([sa()])).toBe("Subagents · 1 running");
  });
});

describe("subagentLine", () => {
  it("running", () => {
    const s = sa({ startedAt: ago(4), steps: 31, lastStepAt: secAgo(3) });
    expect(subagentLine(s, NOW)).toBe("running 4m · 31 steps · last step 3s ago");
  });
  it("done, failed, stopped", () => {
    const t = new Date(2026, 0, 1, 9, 5).toISOString();
    const started = new Date(new Date(t).getTime() - 3 * 60_000).toISOString();
    const hm = new Date(t).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    const fin = (state: string, steps: number) => sa({ state, startedAt: started, finishedAt: t, steps });
    expect(subagentLine(fin("done", 10), NOW)).toBe(`done in 3m · ${hm} · 10 steps`);
    expect(subagentLine(fin("failed", 1), NOW)).toBe(`failed after 3m · ${hm} · 1 step`);
    expect(subagentLine(fin("stopped", 4), NOW)).toBe("stopped · no activity · 4 steps");
  });
  it("needs permission replaces the running part", () => {
    const s = sa({ state: "needsPermission", startedAt: ago(4), steps: 31, lastStepAt: secAgo(3) });
    expect(subagentLine(s, NOW)).toBe("needs permission · 31 steps · last step 3s ago");
  });
});

describe("sparkBuckets", () => {
  it("buckets 30 s over 4 minutes, oldest first", () => {
    expect(sparkBuckets([secAgo(10), secAgo(40), secAgo(300)], NOW)).toEqual([0, 0, 0, 0, 0, 0, 1, 1]);
  });
  it("puts a slightly future time in the last bucket", () => {
    expect(sparkBuckets([secAgo(-2)], NOW)).toEqual([0, 0, 0, 0, 0, 0, 0, 1]);
  });
});

describe("waitingVisibleCount", () => {
  const rule = { cacheWarm: true, open: true, desktop: false };
  const warm = ahead(20);
  it("counts_desktop_waiting_while_cache_warm", () => {
    const d = ag({ state: "asksQuestion", open: true, entrypoint: "claude-desktop", cacheExpiresAt: warm, repoId: 1 });
    expect(waitingVisibleCount([d], [1], rule, NOW)).toBe(1);
  });
  it("counts_closed_until_cache_cold", () => {
    const q = ag({ state: "needsPermission", open: false, entrypoint: "cli", cacheExpiresAt: warm, repoId: 1 });
    expect(waitingVisibleCount([q], [1], rule, NOW)).toBe(1);
    expect(waitingVisibleCount([q], [1], rule, new Date(NOW.getTime() + 21 * 60_000))).toBe(0);
  });
  it("skips_hidden_and_unknown_repo", () => {
    const h = ag({ state: "asksQuestion", open: true, entrypoint: "cli", hidden: true, repoId: 1 });
    const other = ag({ sessionId: "o", state: "asksQuestion", open: true, entrypoint: "cli", repoId: 9 });
    const working = ag({ sessionId: "w", state: "working", repoId: 1 });
    expect(waitingVisibleCount([h, other, working], [1], rule, NOW)).toBe(0);
  });
});

describe("session info", () => {
  it("modelLabel", () => {
    expect(modelLabel("claude-opus-5-5")).toBe("Opus 5.5");
    expect(modelLabel("claude-sonnet-4-5-20250929")).toBe("Sonnet 4.5");
    expect(modelLabel("claude-haiku-5-5")).toBe("Haiku 5.5");
    expect(modelLabel("claude-fable-5-2")).toBe("Fable 5.2");
    expect(modelLabel("gpt-x")).toBe("gpt-x");
  });
  it("formatTokens", () => {
    expect(formatTokens(950)).toBe("950");
    expect(formatTokens(142_300)).toBe("142k");
    expect(formatTokens(3_140_000)).toBe("3.1M");
  });
  it("contextLevel", () => {
    expect(contextLevel(139_999, 200_000)).toEqual({ percent: 69, level: "ok" });
    expect(contextLevel(140_000, 200_000)).toEqual({ percent: 70, level: "warn" });
    expect(contextLevel(180_000, 200_000)).toEqual({ percent: 90, level: "high" });
  });
  it("durationLabel", () => {
    expect(durationLabel(ago(72), NOW.toISOString())).toBe("1h 12m");
    expect(durationLabel(ago(5), NOW.toISOString())).toBe("5m");
  });
});
