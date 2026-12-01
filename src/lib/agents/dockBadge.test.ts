import { describe, expect, it, vi } from "vitest";

const setBadgeCount = vi.fn(async (_v?: number) => {});
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ setBadgeCount }) }));

import { badgeGate, pushBadge } from "./dockBadge.svelte";

describe("dock badge", () => {
  it("gate_sends_only_on_change", () => {
    const g = badgeGate();
    expect(g(0)).toEqual({ value: undefined });
    expect(g(2)).toEqual({ value: 2 });
    expect(g(2)).toBeNull();
    expect(g(0)).toEqual({ value: undefined });
    expect(g(0)).toBeNull();
  });

  it("push_sets_window_badge", async () => {
    await pushBadge(3);
    expect(setBadgeCount).toHaveBeenLastCalledWith(3);
  });

  it("push_logs_failure", async () => {
    setBadgeCount.mockRejectedValueOnce(new Error("denied"));
    const err = vi.spyOn(console, "error").mockImplementation(() => {});
    await expect(pushBadge(3)).resolves.toBeUndefined();
    expect(err).toHaveBeenCalledWith("dock badge failed", expect.any(Error));
    err.mockRestore();
  });
});
