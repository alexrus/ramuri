import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({
  pick: "/x" as string | null,
  locateRepo: vi.fn(async (_id: number, _p: string) => ({})),
  rescanRepo: vi.fn(async (_id: number) => {}),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: async () => h.pick }));
vi.mock("../ipc", () => ({
  locateRepo: (id: number, p: string) => h.locateRepo(id, p),
  rescanRepo: (id: number) => h.rescanRepo(id),
}));

import { repoRecovery } from "./recovery.svelte";

beforeEach(() => {
  h.pick = "/x";
  h.locateRepo.mockReset().mockResolvedValue({});
  h.rescanRepo.mockReset().mockResolvedValue(undefined);
});

describe("repoRecovery", () => {
  it("locate_calls_locate_repo_with_pick", async () => {
    const rec = repoRecovery(() => 1);
    await rec.locate();
    expect(h.locateRepo).toHaveBeenCalledWith(1, "/x");
    expect(rec.failure).toBeNull();
  });

  it("locate_cancel_is_noop", async () => {
    h.pick = null;
    const rec = repoRecovery(() => 1);
    await rec.locate();
    expect(h.locateRepo).not.toHaveBeenCalled();
    expect(rec.failure).toBeNull();
  });

  it("retry_failure_sets_message", async () => {
    h.rescanRepo.mockRejectedValueOnce({ message: "boom" });
    const rec = repoRecovery(() => 2);
    await rec.retry();
    expect(h.rescanRepo).toHaveBeenCalledWith(2);
    expect(rec.failure).toBe("boom");
    await rec.retry();
    expect(rec.failure).toBeNull();
  });

  it("clear_resets_failure", () => {
    const rec = repoRecovery(() => 1);
    rec.fail(new Error("x"));
    expect(rec.failure).toBe("x");
    rec.clear();
    expect(rec.failure).toBeNull();
  });
});
