// @vitest-environment jsdom
import { describe, expect, it, vi } from "vitest";
import { commitKeydown, stepSha } from "./commitKeys";

const shas = ["a", "b", "c"];

function press(
  key: string,
  selected: string | null,
  target: Element = document.body,
  init: KeyboardEventInit = {},
) {
  const select = vi.fn();
  const close = vi.fn();
  const e = new KeyboardEvent("keydown", { key, cancelable: true, bubbles: true, ...init });
  target.addEventListener("keydown", (ev) => commitKeydown(ev as KeyboardEvent, shas, selected, select, close), {
    once: true,
  });
  target.dispatchEvent(e);
  return { e, select, close };
}

describe("commitKeydown", () => {
  it("down_selects_next", () => {
    const { e, select } = press("ArrowDown", "a");
    expect(select).toHaveBeenCalledWith("b");
    expect(e.defaultPrevented).toBe(true);
  });

  it("down_without_selection_selects_first", () => {
    const { select } = press("ArrowDown", null);
    expect(select).toHaveBeenCalledWith("a");
  });

  it("down_at_end_noop", () => {
    const { select } = press("ArrowDown", "c");
    expect(select).not.toHaveBeenCalled();
  });

  it("up_selects_previous", () => {
    const { e, select } = press("ArrowUp", "b");
    expect(select).toHaveBeenCalledWith("a");
    expect(e.defaultPrevented).toBe(true);
  });

  it("up_at_start_noop", () => {
    const { select } = press("ArrowUp", "a");
    expect(select).not.toHaveBeenCalled();
  });

  it("escape_closes_when_selected", () => {
    const { e, close } = press("Escape", "a");
    expect(close).toHaveBeenCalledTimes(1);
    expect(e.defaultPrevented).toBe(true);
  });

  it("escape_noop_without_selection", () => {
    const { close } = press("Escape", null);
    expect(close).not.toHaveBeenCalled();
  });

  it("ignores_editable_targets", () => {
    const input = document.createElement("input");
    const textarea = document.createElement("textarea");
    const host = document.createElement("div");
    host.setAttribute("contenteditable", "true");
    const inner = document.createElement("div");
    host.appendChild(inner);
    document.body.append(input, textarea, host);
    for (const t of [input, textarea, inner]) {
      const { select, close } = press("ArrowDown", "a", t);
      const esc = press("Escape", "a", t);
      expect(select).not.toHaveBeenCalled();
      expect(esc.close).not.toHaveBeenCalled();
      expect(close).not.toHaveBeenCalled();
    }
  });

  it("ignores_modifiers", () => {
    const { select } = press("ArrowDown", "a", document.body, { metaKey: true });
    expect(select).not.toHaveBeenCalled();
  });
});

describe("stepSha", () => {
  it("next_and_previous", () => {
    expect(stepSha(shas, "b", 1)).toBe("c");
    expect(stepSha(shas, "b", -1)).toBe("a");
  });

  it("undefined_at_the_ends", () => {
    expect(stepSha(shas, "c", 1)).toBeUndefined();
    expect(stepSha(shas, "a", -1)).toBeUndefined();
  });

  it("first_without_selection_or_when_missing", () => {
    expect(stepSha(shas, null, 1)).toBe("a");
    expect(stepSha(shas, "zz", -1)).toBe("a");
    expect(stepSha([], null, 1)).toBeUndefined();
  });
});
