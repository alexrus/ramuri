// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { installSelectAll, isSelectAll, selectAllTarget } from "./selectAll";

const cmdA = () => new KeyboardEvent("keydown", { key: "a", metaKey: true, bubbles: true, cancelable: true });
const down = (id: string) => document.getElementById(id)!.dispatchEvent(new Event("pointerdown", { bubbles: true }));

afterEach(() => {
  document.body.innerHTML = "";
  window.getSelection()?.removeAllRanges();
});

describe("selectAll", () => {
  it("native_in_text_fields", () => {
    expect(selectAllTarget(document.createElement("textarea"), null)).toBe("native");
    expect(selectAllTarget(document.createElement("input"), null)).toBe("native");
  });

  it("scopes_to_last_pointerdown_area", () => {
    document.body.innerHTML = `<nav><span id="row">main</span></nav><div class="selectable" id="diff"><span id="line">x</span></div>`;
    expect(selectAllTarget(document.body, document.getElementById("row"))).toBeNull();
    expect(selectAllTarget(document.body, document.getElementById("line"))).toBe(document.getElementById("diff"));
    expect(selectAllTarget(document.body, null)).toBeNull();
  });

  it("ignores_other_modifiers", () => {
    expect(isSelectAll(new KeyboardEvent("keydown", { key: "a", metaKey: true }))).toBe(true);
    expect(isSelectAll(new KeyboardEvent("keydown", { key: "A", ctrlKey: true }))).toBe(true);
    expect(isSelectAll(new KeyboardEvent("keydown", { key: "a", metaKey: true, shiftKey: true }))).toBe(false);
    expect(isSelectAll(new KeyboardEvent("keydown", { key: "a", metaKey: true, altKey: true }))).toBe(false);
    expect(isSelectAll(new KeyboardEvent("keydown", { key: "a" }))).toBe(false);
  });

  it("install_selects_area_and_blocks_outside", () => {
    document.body.innerHTML = `<span id="row">main</span><div class="selectable" id="diff"><span id="line">x</span></div>`;
    const off = installSelectAll(window);

    down("line");
    const inArea = cmdA();
    document.body.dispatchEvent(inArea);
    expect(inArea.defaultPrevented).toBe(true);
    expect(window.getSelection()!.toString()).toBe("x");

    down("row");
    const outside = cmdA();
    document.body.dispatchEvent(outside);
    expect(outside.defaultPrevented).toBe(true);
    expect(window.getSelection()!.toString()).toBe("");

    off();
    const after = cmdA();
    document.body.dispatchEvent(after);
    expect(after.defaultPrevented).toBe(false);
  });

  it("install_leaves_text_fields_native", () => {
    document.body.innerHTML = `<textarea id="msg">hello</textarea>`;
    const off = installSelectAll(window);
    down("msg");
    const e = cmdA();
    document.getElementById("msg")!.dispatchEvent(e);
    expect(e.defaultPrevented).toBe(false);
    off();
  });
});
