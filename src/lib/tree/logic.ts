import type { GraphRef } from "../generated/GraphRef";
import type { RepoData } from "../generated/RepoData";
import type { LaneRow } from "./lanes";

export type Pill = {
  kind: "head" | "local" | "remote" | "tag";
  name: string;
  sync: string | null;
  emphasized: boolean;
};

export type PillOpts = {
  remotes: boolean;
  tags: boolean;
  branch: string;
  detachedHead: string | null;
  aheadBehind: Map<string, { ahead: number; behind: number }>;
};

function aheadBehindText(ab: { ahead: number; behind: number } | undefined): string | null {
  if (!ab) return null;
  const parts: string[] = [];
  if (ab.ahead > 0) parts.push(`↑${ab.ahead}`);
  if (ab.behind > 0) parts.push(`↓${ab.behind}`);
  return parts.length > 0 ? parts.join(" ") : null;
}

export function pillsBySha(refs: GraphRef[], opts: PillOpts): Map<string, Pill[]> {
  const remoteSha = new Map<string, string>();
  for (const r of refs) if (r.kind === "remote") remoteSha.set(r.name, r.sha);

  const bySha = new Map<string, { h: Pill[]; l: Pill[]; r: Pill[]; t: Pill[] }>();
  const bucket = (sha: string) => {
    let b = bySha.get(sha);
    if (!b) {
      b = { h: [], l: [], r: [], t: [] };
      bySha.set(sha, b);
    }
    return b;
  };

  // Remote refs that are merged into a local pill.
  const merged = new Set<string>();

  if (opts.detachedHead) {
    bucket(opts.detachedHead).h.push({
      kind: "head",
      name: "HEAD",
      sync: null,
      emphasized: opts.branch === "HEAD",
    });
  }

  for (const r of refs) {
    if (r.kind !== "local") continue;
    let sync: string | null = null;
    if (r.upstream) {
      if (remoteSha.get(r.upstream) === r.sha) {
        merged.add(r.upstream);
        if (opts.remotes) sync = `⇄ ${r.upstream.split("/")[0]}`;
      } else if (opts.remotes) {
        sync = aheadBehindText(opts.aheadBehind.get(r.name));
      }
    }
    const pill: Pill = {
      kind: r.isHead ? "head" : "local",
      name: r.name,
      sync,
      emphasized: r.name === opts.branch,
    };
    const b = bucket(r.sha);
    (r.isHead ? b.h : b.l).push(pill);
  }

  for (const r of refs) {
    if (r.kind === "remote" && opts.remotes && !merged.has(r.name)) {
      bucket(r.sha).r.push({ kind: "remote", name: r.name, sync: null, emphasized: false });
    } else if (r.kind === "tag" && opts.tags) {
      bucket(r.sha).t.push({ kind: "tag", name: r.name, sync: null, emphasized: false });
    }
  }

  const out = new Map<string, Pill[]>();
  for (const [sha, b] of bySha) {
    const pills = [...b.h, ...b.l, ...b.r, ...b.t];
    if (pills.length > 0) out.set(sha, pills);
  }
  return out;
}

export function graphKey(data: RepoData): string {
  const head =
    data.head.kind === "detached" ? `detached:${data.head.sha}` : `${data.head.kind}:${data.head.name}`;
  const refs = [
    ...data.localBranches.map((b) => `${b.name}@${b.tipSha}`),
    ...data.remoteBranches.map((b) => `${b.remote}/${b.name}@${b.tipSha}`),
  ].sort();
  return [head, ...refs].join("\n");
}

export function extendAncestors(
  set: Set<string>,
  rows: LaneRow[],
  from: number,
  tip: string,
): void {
  const wanted = new Set<string>();
  for (let i = 0; i < from && i < rows.length; i++) {
    if (set.has(rows[i].sha)) for (const p of rows[i].parents) wanted.add(p);
  }
  for (let i = from; i < rows.length; i++) {
    const row = rows[i];
    if (row.sha === tip || wanted.has(row.sha)) {
      set.add(row.sha);
      for (const p of row.parents) wanted.add(p);
    }
  }
}

const MAX_CI_SHAS = 100;

export function ciShas(
  rows: LaneRow[],
  start: number,
  end: number,
  unpushed: Set<string>,
): string[] {
  const out: string[] = [];
  const stop = Math.min(end, rows.length);
  for (let i = Math.max(start, 0); i < stop && out.length < MAX_CI_SHAS; i++) {
    if (!unpushed.has(rows[i].sha)) out.push(rows[i].sha);
  }
  return out;
}

export const LANE_COLORS = [
  "--blue",
  "--violet",
  "--green",
  "--orange",
  "--teal",
  "--pink",
  "--yellow",
];

export function laneColor(i: number): string {
  return `var(${LANE_COLORS[i % LANE_COLORS.length]})`;
}
