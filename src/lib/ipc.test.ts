import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

import { getBranchDetails, getRepoGraph, revealRepo, writeFile } from "./ipc";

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

  it("get_repo_graph_passes_scope_tips_offset", async () => {
    invoke.mockResolvedValue({ commits: [] });
    await getRepoGraph(3, { kind: "local" }, null, 0);
    expect(invoke).toHaveBeenCalledWith("get_repo_graph", {
      repoId: 3,
      scope: { kind: "local" },
      tips: null,
      offset: 0,
    });
  });
});

describe("writeFile", () => {
  beforeEach(() => invoke.mockReset());
  it("passes camelCase args", async () => {
    invoke.mockResolvedValue({ kind: "saved", stamp: "3:4" });
    await writeFile(3, "a.ts", "x", "1:2");
    expect(invoke).toHaveBeenCalledWith("write_file", {
      repoId: 3,
      path: "a.ts",
      text: "x",
      expectedStamp: "1:2",
    });
  });
});
