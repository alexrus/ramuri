import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

import { getBranchDetails, revealRepo } from "./ipc";

describe("ipc", () => {
  beforeEach(() => invoke.mockReset());

  it("get_branch_details_passes_shas", async () => {
    invoke.mockResolvedValue({ version: 1, commits: {} });
    await getBranchDetails(1, ["a", "b"]);
    expect(invoke).toHaveBeenCalledWith("get_branch_details", {
      repoId: 1,
      shas: ["a", "b"],
    });
  });

  it("reveal_repo_passes_id", async () => {
    invoke.mockResolvedValue(undefined);
    await revealRepo(7);
    expect(invoke).toHaveBeenCalledWith("reveal_repo", { repoId: 7 });
  });
});
