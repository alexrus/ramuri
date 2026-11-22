import { describe, expect, it } from "vitest";
import { errorAction, fetchBannerText } from "./errorText";

const err = (kind: string): any => ({ kind, message: "m", stderr: "", remote: null });

describe("errorText", () => {
  it("error_action_per_kind", () => {
    expect(errorAction(err("auth"))).toBe("details");
    expect(errorAction(err("other"))).toBe("details");
    expect(errorAction(err("network"))).toBe("retry");
    expect(errorAction(err("rejected"))).toBe("pull");
    expect(errorAction(err("localChanges"))).toBe("stash");
    expect(errorAction(err("conflicts"))).toBe("conflict");
    expect(errorAction(err("diverged"))).toBe("none");
  });

  it("banner_text_auto_vs_manual", () => {
    const at = "2026-11-19T10:00:00Z";
    const now = Date.parse(at) + 3 * 60_000;
    const lf = (auto: boolean): any => ({
      at,
      ok: false,
      auto,
      error: { kind: "network", message: "Can't reach origin", stderr: "" },
    });
    expect(fetchBannerText(lf(true), now)).toBe("Auto-fetch failed · origin: Can't reach origin · 3 min ago");
    expect(fetchBannerText(lf(false), now)).toBe("Fetch failed · origin: Can't reach origin · 3 min ago");
    expect(fetchBannerText(lf(false), Date.parse(at) + 10_000)).toContain("just now");
  });
});
