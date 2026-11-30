import { describe, expect, it } from "vitest";
import type { GraphRef } from "../generated/GraphRef";
import type { RepoData } from "../generated/RepoData";
import { emptyLanes, layoutPage } from "./lanes";
import {
  ciShas,
  extendAncestors,
  graphKey,
  laneColor,
  pillsBySha,
} from "./logic";

const ref = (p: Partial<GraphRef> & { name: string; sha: string }): GraphRef => ({
  kind: "local",
  isHead: false,
  upstream: null,
  ...p,
});

const opts = (o: Partial<Parameters<typeof pillsBySha>[1]> = {}) => ({
  remotes: true,
  tags: true,
  branch: "main",
  detachedHead: null,
  aheadBehind: new Map<string, { ahead: number; behind: number }>(),
  ...o,
});

describe("pillsBySha", () => {
  it("merges local and upstream on one sha", () => {
    const m = pillsBySha(
      [
        ref({ name: "main", sha: "a", upstream: "origin/main" }),
        ref({ name: "origin/main", kind: "remote", sha: "a" }),
      ],
      opts(),
    );
    expect(m.get("a")).toEqual([
      { kind: "local", name: "main", sync: "⇄ origin", emphasized: true },
    ]);
  });

  it("upstream elsewhere keeps two pills", () => {
    const refs = [
      ref({ name: "main", sha: "a", upstream: "origin/main" }),
      ref({ name: "origin/main", kind: "remote", sha: "b" }),
    ];
    const ab = (ahead: number, behind: number) =>
      new Map([["main", { ahead, behind }]]);
    const m = pillsBySha(refs, opts({ aheadBehind: ab(1, 0) }));
    expect(m.get("a")).toEqual([
      { kind: "local", name: "main", sync: "↑1", emphasized: true },
    ]);
    expect(m.get("b")).toEqual([
      { kind: "remote", name: "origin/main", sync: null, emphasized: false },
    ]);
    expect(pillsBySha(refs, opts({ aheadBehind: ab(1, 2) })).get("a")![0].sync).toBe("↑1 ↓2");
    expect(pillsBySha(refs, opts({ aheadBehind: ab(0, 2) })).get("a")![0].sync).toBe("↓2");
    expect(pillsBySha(refs, opts({ aheadBehind: ab(0, 0) })).get("a")![0].sync).toBeNull();
    expect(pillsBySha(refs, opts()).get("a")![0].sync).toBeNull();
  });

  it("head pill first and emphasized", () => {
    const m = pillsBySha(
      [
        ref({ name: "origin/main", kind: "remote", sha: "a" }),
        ref({ name: "v1", kind: "tag", sha: "a" }),
        ref({ name: "dev", sha: "a" }),
        ref({ name: "main", sha: "a", isHead: true }),
      ],
      opts(),
    );
    const p = m.get("a")!;
    expect(p.map((x) => [x.kind, x.name])).toEqual([
      ["head", "main"],
      ["local", "dev"],
      ["remote", "origin/main"],
      ["tag", "v1"],
    ]);
    expect(p[0].emphasized).toBe(true);
    expect(p[1].emphasized).toBe(false);
  });

  it("detached head gets a HEAD pill", () => {
    const refs = [ref({ name: "dev", sha: "a" })];
    const m = pillsBySha(refs, opts({ detachedHead: "a", branch: "HEAD" }));
    expect(m.get("a")).toEqual([
      { kind: "head", name: "HEAD", sync: null, emphasized: true },
      { kind: "local", name: "dev", sync: null, emphasized: false },
    ]);
    const n = pillsBySha(refs, opts({ detachedHead: "a" }));
    expect(n.get("a")![0].emphasized).toBe(false);
  });

  it("remotes off hides remote pills and sync", () => {
    const refs = [
      ref({ name: "main", sha: "a", upstream: "origin/main" }),
      ref({ name: "origin/main", kind: "remote", sha: "a" }),
      ref({ name: "dev", sha: "b", upstream: "origin/dev" }),
      ref({ name: "origin/dev", kind: "remote", sha: "c" }),
    ];
    const m = pillsBySha(
      refs,
      opts({ remotes: false, aheadBehind: new Map([["dev", { ahead: 1, behind: 1 }]]) }),
    );
    expect(m.get("a")).toEqual([
      { kind: "local", name: "main", sync: null, emphasized: true },
    ]);
    expect(m.get("b")![0].sync).toBeNull();
    expect(m.has("c")).toBe(false);
  });

  it("tags off hides tags", () => {
    const m = pillsBySha([ref({ name: "v1", kind: "tag", sha: "a" })], opts({ tags: false }));
    expect(m.has("a")).toBe(false);
  });
});

describe("graphKey", () => {
  const data = (o: { remoteTip?: string; reverse?: boolean } = {}) => {
    const locals = [
      { name: "a", tipSha: "1" },
      { name: "b", tipSha: "2" },
    ];
    const remotes = [
      { remote: "origin", name: "a", tipSha: o.remoteTip ?? "1" },
      { remote: "origin", name: "b", tipSha: "2" },
    ];
    if (o.reverse) {
      locals.reverse();
      remotes.reverse();
    }
    return {
      head: { kind: "branch", name: "a" },
      localBranches: locals,
      remoteBranches: remotes,
    } as unknown as RepoData;
  };

  it("changes when a remote tip moves and not on reorder", () => {
    expect(graphKey(data())).toBe(graphKey(data({ reverse: true })));
    expect(graphKey(data())).not.toBe(graphKey(data({ remoteTip: "9" })));
  });

  it("changes when HEAD changes", () => {
    const d = data();
    const e = { ...d, head: { kind: "detached", sha: "1" } } as RepoData;
    expect(graphKey(d)).not.toBe(graphKey(e));
  });
});

describe("extendAncestors", () => {
  it("marks only the tip's history", () => {
    const c = (sha: string, ...parents: string[]) => ({ sha, parents });
    const { rows } = layoutPage(
      [c("M", "A", "B"), c("A", "R"), c("B", "R"), c("R")],
      emptyLanes,
    );
    const set = new Set<string>();
    extendAncestors(set, rows, 0, "A");
    expect([...set].sort()).toEqual(["A", "R"]);
  });
});

describe("ciShas", () => {
  const rows = Array.from({ length: 150 }, (_, i) => ({
    sha: `s${i}`,
    lane: 0,
    before: [],
    after: [],
    parents: [],
  }));

  it("skips unpushed and caps at 100", () => {
    expect(ciShas(rows, 0, 150, new Set())).toHaveLength(100);
    expect(ciShas(rows, 0, 3, new Set(["s1"]))).toEqual(["s0", "s2"]);
    expect(ciShas(rows, 148, 999, new Set())).toEqual(["s148", "s149"]);
  });
});

describe("laneColor", () => {
  it("wraps after 7", () => {
    expect(laneColor(0)).toBe("var(--blue)");
    expect(laneColor(6)).toBe("var(--yellow)");
    expect(laneColor(7)).toBe("var(--blue)");
  });
});
