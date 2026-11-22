// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";

const ipc = vi.hoisted(() => ({
  fetchRepo: vi.fn(),
  pullBranch: vi.fn(),
  pushBranch: vi.fn(),
  mergeIntoActive: vi.fn(),
  getWorktreeFiles: vi.fn(),
}));
vi.mock("../ipc", () => ipc);

import { remoteOps } from "./remoteOps.svelte";

const oe = (kind: string, over: any = {}): any => ({ kind, message: "msg", stderr: "raw", remote: "origin", ...over });

beforeEach(() => {
  vi.clearAllMocks();
  ipc.getWorktreeFiles.mockResolvedValue({ version: 1, files: [{ path: "a.txt", status: "modified" }] });
  remoteOps.dismiss("panel", 1);
  remoteOps.cancelStash();
});

describe("remoteOps", () => {
  it("local_changes_opens_dialog_then_retries_with_stash", async () => {
    ipc.pullBranch.mockRejectedValueOnce(oe("localChanges")).mockResolvedValueOnce(undefined);
    await remoteOps.pull(1, "feat", "panel");
    expect(ipc.pullBranch).toHaveBeenCalledWith(1, "feat", false);
    expect(remoteOps.stashDialog?.files.map((f) => f.path)).toEqual(["a.txt"]);
    expect(remoteOps.error("panel", 1)).toBeNull();
    await remoteOps.retryWithStash();
    expect(ipc.pullBranch).toHaveBeenLastCalledWith(1, "feat", true);
    expect(remoteOps.stashDialog).toBeNull();
  });

  it("merge_local_changes_retries_merge_with_stash", async () => {
    ipc.mergeIntoActive.mockRejectedValueOnce(oe("localChanges")).mockResolvedValueOnce(undefined);
    await remoteOps.merge(1, "other", "panel");
    await remoteOps.retryWithStash();
    expect(ipc.mergeIntoActive).toHaveBeenLastCalledWith(1, "other", true);
  });

  it("rejected_offers_pull", async () => {
    ipc.pushBranch.mockRejectedValueOnce(oe("rejected"));
    await remoteOps.push(1, "feat", "panel");
    const e = remoteOps.error("panel", 1);
    expect(e?.error.kind).toBe("rejected");
    ipc.pullBranch.mockResolvedValue(undefined);
    await remoteOps.runAction("panel", 1);
    expect(ipc.pullBranch).toHaveBeenCalledWith(1, "feat", false);
    expect(remoteOps.error("panel", 1)).toBeNull();
  });

  it("network_retry_repeats_same_op", async () => {
    ipc.fetchRepo.mockRejectedValueOnce(oe("network")).mockResolvedValueOnce(undefined);
    await remoteOps.fetch(1, "panel");
    expect(remoteOps.error("panel", 1)?.op).toBe("fetch");
    await remoteOps.runAction("panel", 1);
    expect(ipc.fetchRepo).toHaveBeenCalledTimes(2);
    expect(remoteOps.error("panel", 1)).toBeNull();
  });

  it("conflicts_show_no_error_line", async () => {
    ipc.mergeIntoActive.mockRejectedValueOnce(oe("conflicts"));
    await remoteOps.merge(1, "other", "panel");
    expect(remoteOps.error("panel", 1)).toBeNull();
    expect(remoteOps.stashDialog).toBeNull();
  });

  it("scopes_are_independent", async () => {
    ipc.pushBranch.mockRejectedValueOnce(oe("auth"));
    await remoteOps.push(1, "feat", "card:1");
    expect(remoteOps.error("card:1", 1)).not.toBeNull();
    expect(remoteOps.error("panel", 1)).toBeNull();
    remoteOps.dismiss("card:1", 1);
    expect(remoteOps.error("card:1", 1)).toBeNull();
  });

  it("banner_dismiss_keyed_by_at", () => {
    expect(remoteOps.bannerDismissed(1, "t1")).toBe(false);
    remoteOps.dismissBanner(1, "t1");
    expect(remoteOps.bannerDismissed(1, "t1")).toBe(true);
    expect(remoteOps.bannerDismissed(1, "t2")).toBe(false);
  });
});
