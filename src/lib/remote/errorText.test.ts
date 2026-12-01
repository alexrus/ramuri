import { describe, expect, it } from "vitest";
import { ago, errorAction, fetchBannerText } from "./errorText";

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
      error: { kind: "network", message: "Can't reach origin", stderr: "", remote: "origin" },
    });
    expect(fetchBannerText(lf(true), now)).toBe("Auto-fetch failed · origin: Can't reach origin · 3 min ago");
    expect(fetchBannerText(lf(false), now)).toBe("Fetch failed · origin: Can't reach origin · 3 min ago");
    expect(fetchBannerText(lf(false), Date.parse(at) + 10_000)).toContain("just now");
  });

  it("banner_remote_prefix_and_other_first_line", () => {
    const at = "2026-11-19T10:00:00Z";
    const now = Date.parse(at) + 2 * 60_000;
    const mk = (error: any): any => ({ at, ok: false, auto: false, error });
    expect(fetchBannerText(mk({ kind: "network", message: "Can't reach upstream", stderr: "", remote: "upstream" }), now)).toBe(
      "Fetch failed · upstream: Can't reach upstream · 2 min ago",
    );
    expect(fetchBannerText(mk({ kind: "network", message: "Can't reach the remote", stderr: "", remote: null }), now)).toBe(
      "Fetch failed · Can't reach the remote · 2 min ago",
    );
    expect(fetchBannerText(mk({ kind: "other", message: "\n\nfatal: boom\nmore lines", stderr: "", remote: null }), now)).toBe(
      "Fetch failed · fatal: boom · 2 min ago",
    );
  });
});

describe("ago", () => {
  it("ago_of_empty_is_dash", () => {
    expect(ago("", Date.now())).toBe("—");
    expect(ago("garbage", Date.now())).toBe("—");
  });
});
