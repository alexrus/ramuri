import { describe, expect, it, vi } from "vitest";
import { applyTheme, applyZoom } from "./theme";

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

describe("applyZoom", () => {
  it("apply_zoom_sets_factor", async () => {
    const setZoom = vi.fn(async (_f: number) => {});
    await applyZoom(125, { setZoom });
    expect(setZoom).toHaveBeenCalledWith(1.25);
  });

  it("apply_zoom_swallows_rejection", async () => {
    const err = vi.spyOn(console, "error").mockImplementation(() => {});
    await expect(
      applyZoom(110, {
        setZoom: async () => {
          throw new Error("denied");
        },
      }),
    ).resolves.toBeUndefined();
    expect(err).toHaveBeenCalled();
    err.mockRestore();
  });
});
