import { describe, expect, it } from "vitest";
import type { TerminalInfo } from "../generated/TerminalInfo";
import { terminalHeaderView } from "./header";

const term = (over: Partial<TerminalInfo> = {}): TerminalInfo => ({
  id: "7",
  repoId: 1,
  shellName: "zsh",
  foreground: null,
  running: false,
  exitMarker: null,
  createdAt: "1",
  dead: null,
  cwd: null,
  shellPid: 100,
  ...over,
});

const HOME = "/Users/demo";
const ROOT = "/Users/demo/Work/acme-web";

describe("terminalHeaderView", () => {
  it("header_shows_running_pid_or_idle_and_tilde_cwd", () => {
    const running = terminalHeaderView(
      term({ running: true, foreground: { pid: 48213, label: "npm run dev" }, cwd: "/Users/demo/w/x" }),
      "acme-web",
      HOME,
      ROOT,
    );
    expect(running.title).toBe("acme-web / npm run dev");
    expect(running.status).toBe("running · pid 48213");
    expect(running.cwd).toBe("~/w/x");

    const idle = terminalHeaderView(term(), "acme-web", HOME, ROOT);
    expect(idle.title).toBe("acme-web / zsh");
    expect(idle.status).toBe("idle");
    // cwd unknown: the repo root, ~-shortened.
    expect(idle.cwd).toBe("~/Work/acme-web");

    const dead = terminalHeaderView(term({ dead: 2 }), "acme-web", HOME, ROOT);
    expect(dead.status).toBe("exited 2");

    // Only a whole path segment is replaced; no home: nothing shortened.
    expect(terminalHeaderView(term({ cwd: "/Users/demob/x" }), "r", HOME, ROOT).cwd).toBe("/Users/demob/x");
    expect(terminalHeaderView(term({ cwd: "/Users/demo" }), "r", HOME, ROOT).cwd).toBe("~");
    expect(terminalHeaderView(term({ cwd: "/Users/demo/w" }), "r", null, ROOT).cwd).toBe("/Users/demo/w");
  });

  it("header_buttons_follow_foreground_and_dead", () => {
    const fg = { pid: 1, label: "sleep 5" };
    expect(terminalHeaderView(term(), "r", HOME, ROOT).canInterrupt).toBe(false);
    expect(terminalHeaderView(term({ foreground: fg }), "r", HOME, ROOT).canInterrupt).toBe(true);
    expect(terminalHeaderView(term({ foreground: fg, dead: 1 }), "r", HOME, ROOT).canInterrupt).toBe(false);
    expect(terminalHeaderView(term(), "r", HOME, ROOT).canClear).toBe(true);
    expect(terminalHeaderView(term({ dead: 1 }), "r", HOME, ROOT).canClear).toBe(false);
  });
});
