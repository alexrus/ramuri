import { describe, expect, it } from "vitest";
import type { RepoInfo } from "../generated/RepoInfo";
import type { RepoSnapshot } from "../generated/RepoSnapshot";
import type { RepoData } from "../generated/RepoData";
import { applySnapshot } from "./snapshot-logic";
import { resolveSelection } from "./selection-logic";
import { clampWidth } from "../layout/width";

function snap(repoId: number, version: number, branches: string[] | null = null): RepoSnapshot {
  const data =
    branches === null
      ? null
      : ({
          head: { kind: "branch", name: branches[0] ?? "main" },
          localBranches: branches.map((name) => ({ name })),
        } as unknown as RepoData);
  return { repoId, version, status: { kind: "fresh" }, scanning: false, data, scannedAt: null };
}

const repo = (id: number): RepoInfo => ({ id, root: `/r${id}`, name: `r${id}`, identity: null });

describe("applySnapshot", () => {
  it("drops_older_or_equal_version", () => {
    const map = new Map<number, RepoSnapshot>();
    expect(applySnapshot(map, snap(1, 4))).toBe(true);
    expect(applySnapshot(map, snap(1, 4))).toBe(false);
    expect(applySnapshot(map, snap(1, 3))).toBe(false);
    expect(map.get(1)?.version).toBe(4);
    expect(applySnapshot(map, snap(1, 5))).toBe(true);
    expect(map.get(1)?.version).toBe(5);
  });
});

describe("resolveSelection", () => {
  it("terminal_falls_back_to_repo", () => {
    const snaps = new Map([[1, snap(1, 1, ["main"])]]);
    expect(resolveSelection({ kind: "terminal", repoId: 1, terminalId: "t" }, [repo(1)], snaps, () => false)).toEqual({
      kind: "repo",
      repoId: 1,
    });
  });
  it("terminal_kept_while_open", () => {
    const snaps = new Map([[1, snap(1, 1, ["main"])]]);
    const sel = { kind: "terminal", repoId: 1, terminalId: "t" } as const;
    expect(resolveSelection(sel, [repo(1)], snaps, (id) => id === "t")).toEqual(sel);
  });
  it("removed_repo_falls_back_to_none", () => {
    expect(resolveSelection({ kind: "repo", repoId: 2 }, [repo(1)], new Map(), () => false)).toEqual({ kind: "none" });
    expect(resolveSelection({ kind: "allBranches", repoId: 2 }, [repo(1)], new Map(), () => false)).toEqual({ kind: "none" });
  });
  it("missing_branch_falls_back_to_repo", () => {
    const snaps = new Map([[1, snap(1, 1, ["main"])]]);
    expect(resolveSelection({ kind: "branch", repoId: 1, name: "gone" }, [repo(1)], snaps, () => false)).toEqual({
      kind: "repo",
      repoId: 1,
    });
  });
  it("branch_kept_while_no_data", () => {
    const sel = { kind: "branch", repoId: 1, name: "x" } as const;
    expect(resolveSelection(sel, [repo(1)], new Map([[1, snap(1, 1, null)]]), () => false)).toEqual(sel);
    expect(resolveSelection(sel, [repo(1)], new Map(), () => false)).toEqual(sel);
    const ok = new Map([[1, snap(1, 1, ["x"])]]);
    expect(resolveSelection(sel, [repo(1)], ok, () => false)).toEqual(sel);
  });
});

describe("clampWidth", () => {
  it("clamp_width_bounds", () => {
    expect(clampWidth(100)).toBe(260);
    expect(clampWidth(260)).toBe(260);
    expect(clampWidth(400)).toBe(400);
    expect(clampWidth(560)).toBe(560);
    expect(clampWidth(900)).toBe(560);
  });
});
