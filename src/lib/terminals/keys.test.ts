import { describe, expect, it } from "vitest";
import { terminalKeyAction } from "./keys";

const key = (k: string, mods: Partial<KeyboardEvent> = {}) =>
  ({ key: k, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...mods }) as KeyboardEvent;

describe("terminalKeyAction", () => {
  it("cmd_shortcuts", () => {
    expect(terminalKeyAction(key("k", { metaKey: true }), false)).toBe("clear");
    expect(terminalKeyAction(key("c", { metaKey: true }), true)).toBe("copy");
    expect(terminalKeyAction(key("a", { metaKey: true }), false)).toBe("selectAll");
    // Left to the app / menu.
    expect(terminalKeyAction(key("v", { metaKey: true }), false)).toBe("none");
    expect(terminalKeyAction(key("w", { metaKey: true }), false)).toBe("none");
    expect(terminalKeyAction(key("t", { metaKey: true }), false)).toBe("none");
  });

  it("cmd_c_without_selection_sends_nothing", () => {
    expect(terminalKeyAction(key("c", { metaKey: true }), false)).toBe("none");
  });

  it("everything_else_passes", () => {
    expect(terminalKeyAction(key("c", { ctrlKey: true }), false)).toBe("pass");
    expect(terminalKeyAction(key("k"), false)).toBe("pass");
    expect(terminalKeyAction(key("ArrowUp", { altKey: true }), false)).toBe("pass");
  });
});
