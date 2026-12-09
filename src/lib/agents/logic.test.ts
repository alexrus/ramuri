import { describe, expect, it } from "vitest";
import {
  agentsForCard, backgroundLabel, cacheLabel, cardCounts, isVisible, isWaiting, ramuriTerminalFor,
  goTarget, rowMeta, sortAgents, modelLabel, formatTokens, contextLevel, durationLabel, sparkBuckets, stateLabel, subagentHeader, subagentLine, waitingVisibleCount, whereLabel,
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

describe("codex visibility", () => {
  const cx = (o: any = {}): any =>
    ag({ tool: "codex", cacheExpiresAt: null, cacheTtlSecs: null, lastEntryAt: ago(5), ...o });
  const none = { cacheWarm: false, open: false, desktop: false };
  it("codex_waiting_visible_without_open", () => {
    expect(isVisible(cx({ state: "needsPermission" }), none, NOW)).toBe(true);
    expect(isVisible(cx({ state: "asksQuestion", lastEntryAt: ago(300) }), none, NOW)).toBe(true);
    expect(isVisible(cx({ state: "asksQuestion", closed: true }), all, NOW)).toBe(false);
    expect(isVisible(cx({ state: "asksQuestion", hidden: true }), all, NOW)).toBe(false);
  });
  it("codex_done_visible_30m_after_last_entry_under_cache_warm", () => {
    expect(isVisible(cx({ lastEntryAt: ago(29) }), all, NOW)).toBe(true);
    expect(isVisible(cx({ lastEntryAt: ago(31) }), all, NOW)).toBe(false);
    expect(isVisible(cx({ lastEntryAt: ago(5) }), { ...all, cacheWarm: false }, NOW)).toBe(false);
    expect(isVisible(cx({ lastEntryAt: null }), all, NOW)).toBe(false);
  });
  it("codex_open_from_hooks_still_counts", () => {
    expect(isVisible(cx({ lastEntryAt: ago(90), open: true }), all, NOW)).toBe(true);
    expect(isVisible(cx({ lastEntryAt: ago(90), open: true }), { ...all, open: false }, NOW)).toBe(false);
  });
  it("claude_waiting_without_open_or_cache_still_hidden", () => {
    const q = ag({ state: "asksQuestion", cacheExpiresAt: null, open: false, lastEntryAt: ago(1) });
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
  it("cacheLabel rounds up and shows <1m", () => {
    expect(cacheLabel(null, NOW)).toBeNull();
    expect(cacheLabel(ahead(47.5), NOW)).toBe("48m");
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
  it("whereLabel_codex", () => {
    const host = (place: any): any => ({ pid: 1, sid: 2, place });
    const cx = (entrypoint: string | null): any => ag({ tool: "codex", entrypoint });
    expect(whereLabel(cx("codex_work_desktop"), null, host({ kind: "codexDesktop" }))).toBe("Codex app");
    expect(whereLabel(cx("codex_work_desktop"), null, null)).toBe("Codex app");
    expect(whereLabel(cx("codex_cli_rs"), null, null)).toBe("terminal");
    expect(whereLabel(cx("codex_vscode"), null, null)).toBe("VS Code");
    expect(whereLabel(cx("codex_cli_rs"), null, host({ kind: "vsCode" }))).toBe("VS Code");
    expect(whereLabel(cx("codex_cli_rs"), null, host({ kind: "terminalApp", tty: "/dev/ttys1" }))).toBe("Terminal.app");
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
  it("codex_desktop_label", () => {
    expect(goTarget(ag({ tool: "codex" }), host({ kind: "codexDesktop" }), [])).toEqual({
      kind: "external", label: "Open in Codex",
    });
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

describe("rowMeta", () => {
  it("waiting row gives why plus cache", () => {
    const a = ag({ state: "needsPermission", cacheExpiresAt: ahead(10) });
    expect(rowMeta(a, null, NOW)).toEqual({ text: "waiting", kind: "why", cache: "10m" });
    const q = ag({ state: "asksQuestion", cacheExpiresAt: ago(1) });
    expect(rowMeta(q, "wt", NOW)).toEqual({ text: "waiting", kind: "why", cache: "cold" });
  });
  it("done in worktree gives where plus cache", () => {
    expect(rowMeta(ag(), "feat-x", NOW)).toEqual({ text: "feat-x", kind: "where", cache: "10m" });
  });
  it("done in main checkout gives cache as main text", () => {
    expect(rowMeta(ag(), null, NOW)).toEqual({ text: "10m", kind: "cache", cache: null });
  });
  it("done with no expiry and no worktree has nothing", () => {
    expect(rowMeta(ag({ cacheExpiresAt: null }), null, NOW)).toEqual({ text: null, kind: null, cache: null });
  });
  it("working only for background subagents shows their count", () => {
    const bg = (n: number) => ag({ state: "working", waitingForBackground: true, backgroundAgents: n });
    expect(rowMeta(bg(1), "wt", NOW)).toEqual({ text: "1 subagent", kind: "background", cache: null });
    expect(rowMeta(bg(2), null, NOW)).toEqual({ text: "2 subagents", kind: "background", cache: null });
    const own = ag({ state: "working", waitingForBackground: false, backgroundAgents: 1 });
    expect(rowMeta(own, "wt", NOW)).toEqual({ text: "wt", kind: "where", cache: null });
  });
  it("working shows no cache", () => {
    expect(rowMeta(ag({ state: "working" }), "wt", NOW)).toEqual({ text: "wt", kind: "where", cache: null });
    expect(rowMeta(ag({ state: "working" }), null, NOW)).toEqual({ text: null, kind: null, cache: null });
    expect(rowMeta(ag({ state: "working", mayNeedYou: true }), "wt", NOW)).toEqual({
      text: "may need you", kind: "hint", cache: null,
    });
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
    expect(subagentHeader(l)).toBe("Subagents · 3 running · 1 done");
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
