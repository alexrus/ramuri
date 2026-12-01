import type { ChecksState } from "../generated/ChecksState";
import type { GitHubRepoStatus } from "../generated/GitHubRepoStatus";
import type { RemotePr } from "../generated/RemotePr";
import type { RepoData } from "../generated/RepoData";

export type PrPill = { number: number; url: string; kind: "open" | "draft" | "merged" } | null;

export interface Row {
  key: string;
  group: "local" | "remote";
  name: string;
  remote: string | null;
  fullName: string;
  tipSha: string;
  tipTime: string;
  isHead: boolean;
  isBase: boolean;
  upstream: { ahead: number; behind: number } | null;
  checks: ChecksState | null;
  pr: PrPill;
  /** Folder name of the linked worktree that has this branch checked out. */
  worktree: string | null;
}

/** Last path component of a worktree root. */
export const folderName = (root: string): string => root.replace(/\/+$/, "").split("/").pop() ?? root;

function pill(pr: { number: number; url: string; state: { kind: "open" | "merged" }; isDraft: boolean } | null | undefined): PrPill {
  if (!pr) return null;
  const kind = pr.state.kind === "merged" ? "merged" : pr.isDraft ? "draft" : "open";
  return { number: pr.number, url: pr.url, kind };
}

export function buildRows(
  data: RepoData,
  gh: GitHubRepoStatus | null,
  remotePrs: Record<string, RemotePr | null>,
): Row[] {
  const ok = gh !== null && gh.state.kind === "ok";
  const rows: Row[] = [];
  for (const b of data.localBranches) {
    const g = ok ? gh.branches[b.name] : undefined;
    rows.push({
      key: `l:${b.name}`,
      group: "local",
      name: b.name,
      remote: null,
      fullName: b.name,
      tipSha: b.tipSha,
      tipTime: b.tipTime,
      isHead: b.isHead,
      isBase: data.base?.name === b.name,
      upstream: b.upstream ? { ahead: b.upstream.ahead, behind: b.upstream.behind } : null,
      checks: g ? g.checks : null,
      pr: pill(g?.pr),
      worktree: b.checkedOutIn ? folderName(b.checkedOutIn) : null,
    });
  }
  for (const b of data.remoteBranches) {
    if (b.hasLocal || b.name === "HEAD") continue;
    const fullName = `${b.remote}/${b.name}`;
    rows.push({
      key: `r:${fullName}`,
      group: "remote",
      name: b.name,
      remote: b.remote,
      fullName,
      tipSha: b.tipSha,
      tipTime: b.tipTime,
      isHead: false,
      isBase: false,
      upstream: null,
      checks: null,
      pr: ok ? pill(remotePrs[fullName]) : null,
      worktree: null,
    });
  }
  return rows;
}

/**
 * Display section of a row, not the branch kind: row actions and menus key off `Row.group`.
 * Local rows split by whether they track an upstream (ahead/behind ignored).
 */
export type Section = "synced" | "local" | "remote";

export const sectionOf = (row: Row): Section =>
  row.group === "remote" ? "remote" : row.upstream ? "synced" : "local";

export interface ViewOpts {
  filter: string;
  scope: "all" | Section;
  sort: { key: "name" | "lastCommit" | "author"; dir: "asc" | "desc" };
  authors: Record<string, string>;
}

export interface ViewGroup {
  group: Section;
  rows: { row: Row; match: [number, number] | null }[];
}

type ViewRow = ViewGroup["rows"][number];

/**
 * The base row is pinned outside every group: it ignores scope and filter (it only gets a
 * highlight when the filter matches), and `empty` counts only non-base rows.
 */
export function view(
  rows: Row[],
  o: ViewOpts,
): { base: ViewRow | null; groups: ViewGroup[]; total: number; empty: boolean } {
  const needle = o.filter.toLowerCase();
  const matchOf = (row: Row): [number, number] | null => {
    if (!needle) return null;
    const i = row.fullName.toLowerCase().indexOf(needle);
    return i >= 0 ? [i, i + needle.length] : null;
  };
  const sign = o.sort.dir === "asc" ? 1 : -1;
  const time = (r: Row): number => {
    const t = Date.parse(r.tipTime);
    return Number.isNaN(t) ? -Infinity : t;
  };
  const GROUP_ORDER = { synced: 0, local: 1, remote: 2 } as const;
  const primary = (a: Row, b: Row): number => {
    switch (o.sort.key) {
      case "name":
        return sign * a.fullName.localeCompare(b.fullName);
      case "lastCommit": {
        const x = time(a);
        const y = time(b);
        return x === y ? 0 : sign * (x < y ? -1 : 1);
      }
      case "author": {
        const x = o.authors[a.tipSha];
        const y = o.authors[b.tipSha];
        if (x === undefined && y === undefined) return 0;
        if (x === undefined) return 1;
        if (y === undefined) return -1;
        return sign * x.localeCompare(y);
      }
    }
  };
  // Equal primary keys: name ascending regardless of direction, then local before remote.
  const cmp = (a: Row, b: Row): number =>
    primary(a, b) ||
    a.name.localeCompare(b.name) ||
    GROUP_ORDER[sectionOf(a)] - GROUP_ORDER[sectionOf(b)];
  const baseRow = rows.find((r) => r.isBase);
  const base = baseRow ? { row: baseRow, match: matchOf(baseRow) } : null;
  const groups: ViewGroup[] = [];
  for (const group of ["synced", "local", "remote"] as const) {
    if (o.scope !== "all" && o.scope !== group) continue;
    const out: ViewRow[] = [];
    for (const row of rows) {
      if (row.isBase || sectionOf(row) !== group) continue;
      const match = matchOf(row);
      if (needle && !match) continue;
      out.push({ row, match });
    }
    out.sort((a, b) => cmp(a.row, b.row));
    if (out.length) groups.push({ group, rows: out });
  }
  const others = rows.some((r) => !r.isBase);
  return { base, groups, total: rows.length, empty: others && groups.length === 0 };
}
