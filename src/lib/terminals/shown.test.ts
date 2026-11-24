import { describe, expect, it } from "vitest";
import { shownTerminal } from "./shown";

describe("shownTerminal", () => {
  it("shown_requires_selected_visible_focused", () => {
    const sel = { kind: "terminal", repoId: 1, terminalId: "4" } as const;
    expect(shownTerminal(sel, true, true)).toBe("4");
    expect(shownTerminal(sel, false, true)).toBeNull();
    expect(shownTerminal(sel, true, false)).toBeNull();
    expect(shownTerminal(sel, false, false)).toBeNull();
    expect(shownTerminal({ kind: "branch", repoId: 1, name: "main" }, true, true)).toBeNull();
    expect(shownTerminal({ kind: "none" }, true, true)).toBeNull();
  });
});
