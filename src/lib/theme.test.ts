import { describe, expect, it, vi } from "vitest";
import { applyTheme, applyFontSize } from "./theme";

/** The three attribute methods `applyTheme` uses (the test env has no DOM). */
function fakeRoot() {
  const attrs = new Map<string, string>();
  return {
    attrs,
    setAttribute: (k: string, v: string) => void attrs.set(k, v),
    removeAttribute: (k: string) => void attrs.delete(k),
  } as unknown as HTMLElement & { attrs: Map<string, string> };
}

describe("applyTheme", () => {
  it("apply_theme_sets_attribute", () => {
    const root = fakeRoot();
    applyTheme("dark", root);
    expect(root.attrs.get("data-theme")).toBe("dark");
    applyTheme("light", root);
    expect(root.attrs.get("data-theme")).toBe("light");
    applyTheme("system", root);
    expect(root.attrs.has("data-theme")).toBe(false);
  });
});

describe("applyFontSize", () => {
  it("apply_font_size_zooms_relative_to_13px", async () => {
    const setZoom = vi.fn(async (_f: number) => {});
    await applyFontSize(26, { setZoom });
    expect(setZoom).toHaveBeenCalledWith(2);
  });

  it("apply_font_size_swallows_rejection", async () => {
    const err = vi.spyOn(console, "error").mockImplementation(() => {});
    await expect(
      applyFontSize(14, {
        setZoom: async () => {
          throw new Error("denied");
        },
      }),
    ).resolves.toBeUndefined();
    expect(err).toHaveBeenCalled();
    err.mockRestore();
  });
});
