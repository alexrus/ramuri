import { describe, expect, it } from "vitest";
import type { TerminalInfo } from "../generated/TerminalInfo";
import { terminalRowView } from "./rowView";

const term = (over: Partial<TerminalInfo> = {}): TerminalInfo => ({
  id: "1",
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

describe("terminalRowView", () => {
  it("row_running_green_semibold", () => {
    const v = terminalRowView(term({ running: true, foreground: { pid: 5, label: "npm run dev" } }));
    expect(v).toEqual({ text: "npm run dev", title: "npm run dev", tone: "running" });
  });

  it("row_idle_shows_shell_name", () => {
    const v = terminalRowView(term({ running: false, foreground: { pid: 5, label: "git status" } }));
    expect(v).toEqual({ text: "zsh", title: "zsh", tone: "idle" });
  });

  it("row_exit_marker_red_text", () => {
    const v = terminalRowView(term({ exitMarker: { label: "npm run dev", code: 1 } }));
    expect(v).toEqual({ text: "npm run dev · exited 1", title: "npm run dev · exited 1", tone: "exited" });
  });

  it("row_label_truncated_to_40", () => {
    const label = "x".repeat(60);
    const v = terminalRowView(term({ running: true, foreground: { pid: 5, label } }));
    expect(v.text).toBe("x".repeat(40) + "…");
    expect(v.text.length).toBe(41);
    expect(v.title).toBe(label);
  });

  it("row_exit_marker_keeps_suffix_when_label_long", () => {
    const v = terminalRowView(term({ exitMarker: { label: "y".repeat(60), code: 2 } }));
    expect(v.text).toBe("y".repeat(40) + "… · exited 2");
    expect(v.title).toBe("y".repeat(60) + " · exited 2");
  });
});
