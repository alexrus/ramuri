import { describe, expect, it } from "vitest";
import type { BranchGitHub } from "../generated/BranchGitHub";
import type { GitHubRepoStatus } from "../generated/GitHubRepoStatus";
import type { RemotePr } from "../generated/RemotePr";
import type { RepoData } from "../generated/RepoData";
import { buildRows, view, type Section, type ViewOpts } from "./rows";

const local = (name: string, tipTime: string, extra: object = {}) => ({
  name,
  tipSha: `sha-${name}`,
  tipTime,
  isHead: false,
  upstream: null,
  mergedIntoBase: false,
  checkedOutIn: null,
  ...extra,
});
const remote = (r: string, name: string, tipTime: string, hasLocal = false) => ({
  remote: r,
  name,
  tipSha: `sha-${r}-${name}`,
  tipTime,
  hasLocal,
});

function data(): RepoData {
  return {
    head: { kind: "branch", name: "main" },
    operation: { kind: "none" },
    base: { name: "main", source: "auto" },
    localBranches: [
      local("main", "2026-01-03T00:00:00Z", { isHead: true, upstream: { refName: "origin/main", ahead: 1, behind: 2 } }),
      local("dev", "2026-01-01T00:00:00Z"),
      local("feat", "2026-01-02T00:00:00Z"),
    ],
    remoteBranches: [
      remote("origin", "main", "2026-01-03T00:00:00Z", true),
      remote("origin", "HEAD", "2026-01-03T00:00:00Z"),
      remote("upstream", "main", "2026-01-05T00:00:00Z"),
      remote("upstream", "alpha", "2026-01-04T00:00:00Z"),
    ],
    worktree: { changedPaths: 0 },
    stashCount: 0,
    linkedWorktrees: [],
    lastActivity: null,
  } as unknown as RepoData;
}

const opts = (o: Partial<ViewOpts> = {}): ViewOpts => ({
  filter: "",
  scope: "all",
  sort: { key: "lastCommit", dir: "desc" },
  authors: {},
  ...o,
});
const names = (v: ReturnType<typeof view>, g: Section) =>
  v.groups.find((x) => x.group === g)?.rows.map((r) => r.row.fullName);

const okGh = (branches: Record<string, BranchGitHub>): GitHubRepoStatus =>
  ({ repoId: "r", fetchedAt: null, state: { kind: "ok" }, stale: false, repo: null, branches }) as unknown as GitHubRepoStatus;

describe("buildRows", () => {
  it("remote_only_excludes_tracked_and_head", () => {
    const rows = buildRows(data(), null, {});
    const r = rows.filter((x) => x.group === "remote").map((x) => x.fullName);
    expect(r.sort()).toEqual(["upstream/alpha", "upstream/main"]);
    const main = rows.find((x) => x.key === "l:main")!;
    expect(main.isBase).toBe(true);
    expect(main.isHead).toBe(true);
    expect(main.upstream).toEqual({ ahead: 1, behind: 2 });
    expect(rows.find((x) => x.key === "r:upstream/main")!.remote).toBe("upstream");
  });

  it("pr_pill_from_branch_github_and_remote_prs", () => {
    const gh = okGh({
      main: { pr: { number: 1, url: "u1", title: "t", state: { kind: "open" }, isDraft: false, headSha: "", baseRef: "" }, checks: "passed", merged: false },
      dev: { pr: { number: 2, url: "u2", title: "t", state: { kind: "open" }, isDraft: true, headSha: "", baseRef: "" }, checks: "running", merged: false },
      feat: { pr: { number: 3, url: "u3", title: "t", state: { kind: "merged" }, isDraft: false, headSha: "", baseRef: "" }, checks: "failed", merged: true },
    });
    const rp: Record<string, RemotePr | null> = {
      "upstream/main": { number: 9, url: "u9", state: { kind: "open" }, isDraft: false },
      "upstream/alpha": null,
    };
    const rows = buildRows(data(), gh, rp);
    const by = (k: string) => rows.find((x) => x.key === k)!;
    expect(by("l:main").pr).toEqual({ number: 1, url: "u1", kind: "open" });
    expect(by("l:main").checks).toBe("passed");
    expect(by("l:dev").pr?.kind).toBe("draft");
    expect(by("l:feat").pr?.kind).toBe("merged");
    expect(by("r:upstream/main").pr).toEqual({ number: 9, url: "u9", kind: "open" });
    expect(by("r:upstream/main").checks).toBeNull();
    expect(by("r:upstream/alpha").pr).toBeNull();
  });

  it("signed_out_all_pills_null", () => {
    const gh = { ...okGh({ main: { pr: { number: 1, url: "u", title: "", state: { kind: "open" }, isDraft: false, headSha: "", baseRef: "" }, checks: "passed", merged: false } }), state: { kind: "signedOut" } } as unknown as GitHubRepoStatus;
    const rp = { "upstream/main": { number: 9, url: "u9", state: { kind: "open" }, isDraft: false } } as Record<string, RemotePr | null>;
    for (const g of [null, gh]) {
      for (const r of buildRows(data(), g, rp)) {
        expect(r.pr).toBeNull();
        expect(r.checks).toBeNull();
      }
    }
  });
});

describe("view", () => {
  // Upstreams stripped so all locals share one section; `real` keeps them.
  const rows = () => buildRows(data(), null, {}).map((r) => ({ ...r, upstream: null, isBase: false }));
  const real = () => buildRows(data(), null, {});

  it("sections_split_local_by_upstream", () => {
    const v = view(real(), opts());
    expect(v.base?.row.fullName).toBe("main");
    expect(v.groups.map((g) => g.group)).toEqual(["local", "remote"]);
    expect(names(v, "local")).toEqual(["feat", "dev"]);
  });

  it("scope_synced_and_local_only", () => {
    const synced = view(real(), opts({ scope: "synced" }));
    expect(synced.groups).toEqual([]);
    expect(synced.base?.row.fullName).toBe("main");
    expect(names(view(real(), opts({ scope: "local" })), "local")).toEqual(["feat", "dev"]);
    const miss = view(real(), opts({ scope: "local", filter: "main" }));
    expect(miss.groups).toEqual([]);
    expect(miss.empty).toBe(true);
    expect(miss.base?.match).toEqual([0, 4]);
  });

  it("filter_applies_per_section", () => {
    const v = view(real(), opts({ filter: "ma" }));
    expect(v.groups.map((g) => g.group)).toEqual(["remote"]);
    expect(v.base?.match).toEqual([0, 2]);
  });

  it("base_ignores_sort_and_scope", () => {
    for (const scope of ["all", "synced", "local", "remote"] as const) {
      const v = view(real(), opts({ scope, sort: { key: "lastCommit", dir: "asc" }, filter: "zzz" }));
      expect(v.base?.row.fullName).toBe("main");
      expect(v.base?.match).toBeNull();
      for (const g of v.groups) expect(g.rows.some((r) => r.row.isBase)).toBe(false);
    }
  });

  it("base_pinned_regardless_of_section", () => {
    const v = view(buildRows(data(), null, {}).map((r) => ({ ...r, upstream: null })), opts());
    expect(v.base?.row.fullName).toBe("main");
    expect(names(v, "local")).toEqual(["feat", "dev"]);
  });

  it("only_base_not_empty", () => {
    const only = buildRows(data(), null, {}).filter((r) => r.isBase);
    const v = view(only, opts({ scope: "remote" }));
    expect(v.base?.row.fullName).toBe("main");
    expect(v.groups).toEqual([]);
    expect(v.empty).toBe(false);
  });

  it("no_base_row_when_base_not_local", () => {
    expect(view(rows(), opts()).base).toBeNull();
  });

  it("default_sort_newest_first_per_group", () => {
    const v = view(rows(), opts());
    expect(names(v, "local")).toEqual(["main", "feat", "dev"]);
    expect(names(v, "remote")).toEqual(["upstream/main", "upstream/alpha"]);
  });

  it("sort_toggle_reverses", () => {
    const v = view(rows(), opts({ sort: { key: "lastCommit", dir: "asc" } }));
    expect(names(v, "local")).toEqual(["dev", "feat", "main"]);
    const n = view(rows(), opts({ sort: { key: "name", dir: "asc" } }));
    expect(names(n, "local")).toEqual(["dev", "feat", "main"]);
    const nd = view(rows(), opts({ sort: { key: "name", dir: "desc" } }));
    expect(names(nd, "local")).toEqual(["main", "feat", "dev"]);
  });

  it("author_sort_unknown_last", () => {
    const authors = { "sha-main": "Zed", "sha-dev": "Amy" };
    for (const dir of ["asc", "desc"] as const) {
      const v = view(rows(), opts({ sort: { key: "author", dir }, authors }));
      const l = names(v, "local")!;
      expect(l[2]).toBe("feat");
      expect(l.slice(0, 2)).toEqual(dir === "asc" ? ["dev", "main"] : ["main", "dev"]);
    }
  });

  it("filter_is_case_insensitive_on_full_name", () => {
    const v = view(rows(), opts({ filter: "UPSTREAM/m" }));
    expect(v.groups).toHaveLength(1);
    expect(v.groups[0].rows).toHaveLength(1);
    expect(v.groups[0].rows[0].row.fullName).toBe("upstream/main");
    expect(v.groups[0].rows[0].match).toEqual([0, 10]);
  });

  it("filter_hides_empty_groups_and_reports_empty", () => {
    const v = view(rows(), opts({ filter: "dev" }));
    expect(v.groups.map((g) => g.group)).toEqual(["local"]);
    expect(v.empty).toBe(false);
    const none = view(rows(), opts({ filter: "zzz" }));
    expect(none.groups).toEqual([]);
    expect(none.empty).toBe(true);
    expect(none.total).toBe(5);
    expect(view([], opts()).empty).toBe(false);
  });

  it("scope_local_and_remote_only", () => {
    expect(view(rows(), opts({ scope: "local" })).groups.map((g) => g.group)).toEqual(["local"]);
    expect(view(rows(), opts({ scope: "remote" })).groups.map((g) => g.group)).toEqual(["remote"]);
  });

  it("equal_dates_tiebreak_by_name", () => {
    const rs = [
      { ...rows()[0], name: "b", fullName: "b", group: "local" as const, tipTime: "2026-01-01T00:00:00Z" },
      { ...rows()[0], name: "a", fullName: "a", group: "local" as const, tipTime: "2026-01-01T00:00:00Z" },
    ];
    for (const dir of ["asc", "desc"] as const) {
      expect(names(view(rs, opts({ sort: { key: "lastCommit", dir } })), "local")).toEqual(["a", "b"]);
    }
  });

  it("empty_time_sorts_oldest", () => {
    const rs = [
      { ...rows()[0], name: "x", fullName: "x", group: "local" as const, tipTime: "" },
      { ...rows()[0], name: "y", fullName: "y", group: "local" as const, tipTime: "2026-01-01T00:00:00Z" },
    ];
    expect(names(view(rs, opts({ sort: { key: "lastCommit", dir: "desc" } })), "local")).toEqual(["y", "x"]);
    expect(names(view(rs, opts({ sort: { key: "lastCommit", dir: "asc" } })), "local")).toEqual(["x", "y"]);
  });

  it("total_counts_before_filter", () => {
    expect(view(rows(), opts({ filter: "dev", scope: "local" })).total).toBe(5);
  });
});

describe("worktree tag", () => {
  it("all_branches_tags_worktree_branch", () => {
    const d = data();
    d.localBranches[1] = local("dev", "2026-01-01T00:00:00Z", { checkedOutIn: "/w/shop.worktrees/dev-tree" }) as any;
    const rows = buildRows(d, null, {});
    expect(rows.find((r) => r.name === "dev")?.worktree).toBe("dev-tree");
    expect(rows.find((r) => r.name === "feat")?.worktree).toBeNull();
    expect(rows.filter((r) => r.group === "remote").every((r) => r.worktree === null)).toBe(true);
  });
});
