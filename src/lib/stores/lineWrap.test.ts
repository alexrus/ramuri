import { afterEach, describe, expect, it, vi } from "vitest";

const saved = { lineWrap: false };
const patchSettings = vi.fn();
vi.mock("./settings.svelte", () => ({
  settings: { get value() { return saved; } },
  patchSettings: (p: unknown) => patchSettings(p),
}));

import { lineWrap, resetLineWrapOverride, toggleLineWrap } from "./lineWrap.svelte";

afterEach(() => {
  resetLineWrapOverride();
  saved.lineWrap = false;
  patchSettings.mockClear();
});

describe("lineWrap", () => {
  it("follows the setting with no override", () => {
    expect(lineWrap.value).toBe(false);
    saved.lineWrap = true;
    expect(lineWrap.value).toBe(true);
  });

  it("toggle flips and never saves", () => {
    toggleLineWrap();
    expect(lineWrap.value).toBe(true);
    toggleLineWrap();
    expect(lineWrap.value).toBe(false);
    expect(patchSettings).not.toHaveBeenCalled();
  });

  it("override survives setting change", () => {
    toggleLineWrap();
    saved.lineWrap = true;
    saved.lineWrap = false;
    expect(lineWrap.value).toBe(true);
  });
});
