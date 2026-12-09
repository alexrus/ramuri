import { describe, expect, it } from "vitest";
import type { RepoInfo } from "../generated/RepoInfo";
import type { RepoSnapshot } from "../generated/RepoSnapshot";
import type { RepoData } from "../generated/RepoData";
import { applySnapshot } from "./snapshot-logic";
import { fileSources, narrowSelection, parseSelection, resolveSelection } from "./selection-logic";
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

const repo = (id: number): RepoInfo => ({ id, root: `/r${id}`, name: `r${id}`, identity: null, parent: null });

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

describe("resolveSelection worktree fallback", () => {
  const child = (id: number, parent: number): RepoInfo => ({ ...repo(id), parent });
  const withHead = (repoId: number, head: RepoData["head"], branches: string[]): RepoSnapshot => {
    const s = snap(repoId, 1, branches);
    return { ...s, data: { ...(s.data as RepoData), head } };
  };
  const repos = [repo(1), child(2, 1)];

  it("closed_child_terminal_lands_on_child_head_branch", () => {
    const snaps = new Map([[2, withHead(2, { kind: "branch", name: "feat" }, ["main", "feat"])]]);
    expect(resolveSelection({ kind: "terminal", repoId: 2, terminalId: "t" }, repos, snaps, () => false)).toEqual({
      kind: "branch",
      repoId: 2,
      name: "feat",
    });
  });
  it("closed_child_terminal_detached_lands_on_HEAD", () => {
    const snaps = new Map([[2, withHead(2, { kind: "detached", sha: "abc" }, ["main"])]]);
    expect(resolveSelection({ kind: "terminal", repoId: 2, terminalId: "t" }, repos, snaps, () => false)).toEqual({
      kind: "branch",
      repoId: 2,
      name: "HEAD",
    });
  });
  it("missing_child_branch_lands_on_child_head_branch", () => {
    const snaps = new Map([[2, withHead(2, { kind: "branch", name: "feat" }, ["main", "feat"])]]);
    expect(resolveSelection({ kind: "branch", repoId: 2, name: "gone" }, repos, snaps, () => false)).toEqual({
      kind: "branch",
      repoId: 2,
      name: "feat",
    });
  });
  it("child_without_snapshot_falls_back_to_parent_repo", () => {
    expect(resolveSelection({ kind: "terminal", repoId: 2, terminalId: "t" }, repos, new Map(), () => false)).toEqual({
      kind: "repo",
      repoId: 1,
    });
  });
  it("main_repo_terminal_still_falls_back_to_repo", () => {
    const snaps = new Map([[1, snap(1, 1, ["main"])]]);
    expect(resolveSelection({ kind: "terminal", repoId: 1, terminalId: "t" }, repos, snaps, () => false)).toEqual({
      kind: "repo",
      repoId: 1,
    });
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

describe("container selections", () => {
  const key = { project: "shop", service: "api", number: 1 };
  const none = () => false;
  const lookup = (c: boolean, g: boolean) => ({ hasContainer: () => c, hasGroup: () => g });

  it("parse_container_and_group", () => {
    const c = { kind: "container", repoId: 1, key };
    const g = { kind: "composeGroup", repoId: 1, project: "shop" };
    expect(parseSelection(JSON.parse(JSON.stringify(c)))).toEqual(c);
    expect(parseSelection(JSON.parse(JSON.stringify(g)))).toEqual(g);
    expect(parseSelection({ kind: "container", repoId: 1, key: { project: "x" } })).toEqual({ kind: "none" });
    expect(parseSelection({ kind: "composeGroup", repoId: 1 })).toEqual({ kind: "none" });
  });

  it("missing_container_falls_back_to_group", () => {
    const sel = { kind: "container", repoId: 1, key } as const;
    expect(resolveSelection(sel, [repo(1)], new Map(), none, lookup(false, true))).toEqual({
      kind: "composeGroup",
      repoId: 1,
      project: "shop",
    });
    expect(resolveSelection(sel, [repo(1)], new Map(), none, lookup(false, false))).toEqual({ kind: "repo", repoId: 1 });
    expect(resolveSelection(sel, [repo(1)], new Map(), none, lookup(true, true))).toEqual(sel);
  });

  it("missing_group_falls_back_to_repo", () => {
    const sel = { kind: "composeGroup", repoId: 1, project: "shop" } as const;
    expect(resolveSelection(sel, [repo(1)], new Map(), none, lookup(false, false))).toEqual({ kind: "repo", repoId: 1 });
    expect(resolveSelection(sel, [repo(1)], new Map(), none, lookup(false, true))).toEqual(sel);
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

describe("files selection", () => {
  const wt = (id: number, parent: number): RepoInfo => ({ ...repo(id), parent });
  const repos = [repo(1), wt(2, 1), repo(3)];
  it("parses_files_and_rejects_missing_source", () => {
    const f = { kind: "files", repoId: 1, source: 2 } as const;
    expect(parseSelection(JSON.parse(JSON.stringify(f)))).toEqual(f);
    expect(parseSelection({ kind: "files", repoId: 1 })).toEqual({ kind: "none" });
  });
  it("file_sources_card_repo_then_children", () => {
    expect(fileSources(1, repos).map((r) => r.id)).toEqual([1, 2]);
  });
  it("narrow_resets_removed_source_to_card_repo", () => {
    const sel = { kind: "files", repoId: 1, source: 2 } as const;
    const out = narrowSelection(sel, new Map(), () => false, undefined, [repo(1), repo(3)]);
    expect(out).toEqual({ kind: "files", repoId: 1, source: 1 });
    expect(narrowSelection(sel, new Map(), () => false, undefined, repos)).toEqual(sel);
  });
});
