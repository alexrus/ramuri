import type { ChecksState } from "../generated/ChecksState";
import type { LocalBranch } from "../generated/LocalBranch";
import type { RepoData } from "../generated/RepoData";
import { worstChecks } from "../stores/checks";
import type { BranchGitHub } from "../stores/github.svelte";

export type InProgressRow =
  | { kind: "branch"; branch: LocalBranch; label: string; indent: boolean; checks: ChecksState }
  | { kind: "folder"; prefix: string; count: number; collapsed: boolean; worst: ChecksState | null };

interface InProgressOpts {
  grouping: boolean;
  collapsedFolders: string[];
  branch: (name: string) => BranchGitHub | null;
  expanded: boolean;
}

const time = (b: LocalBranch) => Date.parse(b.tipTime) || 0;

export function allBranchesCount(data: RepoData): number {
  return data.localBranches.length + data.remoteBranches.filter((r) => !r.hasLocal).length;
}

export function inProgressRows(
  data: RepoData,
  opts: InProgressOpts,
  cap = 8,
): { total: number; rows: InProgressRow[]; hiddenCount: number; worst: ChecksState } {
  const baseName = data.base?.name;
  const branches = data.localBranches
    .filter((b) => !b.isHead && b.checkedOutIn === null && !b.mergedIntoBase && b.name !== baseName && !opts.branch(b.name)?.merged)
    .sort((a, b) => time(b) - time(a));

  // Top-level units in order of their newest member; a folder is one unit.
  type Unit = { kind: "branch"; branch: LocalBranch } | { kind: "folder"; prefix: string; members: LocalBranch[] };
  const units: Unit[] = [];
  const folders = new Map<string, Extract<Unit, { kind: "folder" }>>();
  for (const b of branches) {
    const i = b.name.indexOf("/");
    if (!opts.grouping || i <= 0) {
      units.push({ kind: "branch", branch: b });
      continue;
    }
    const prefix = b.name.slice(0, i);
    let f = folders.get(prefix);
    if (!f) {
      f = { kind: "folder", prefix, members: [] };
      folders.set(prefix, f);
      units.push(f);
    }
    f.members.push(b);
  }

  const shown = opts.expanded ? units : units.slice(0, cap);
  const checksOf = (b: LocalBranch): ChecksState => opts.branch(b.name)?.checks ?? "none";
  const rows: InProgressRow[] = [];
  for (const u of shown) {
    if (u.kind === "branch") {
      rows.push({ kind: "branch", branch: u.branch, label: u.branch.name, indent: false, checks: checksOf(u.branch) });
      continue;
    }
    const collapsed = opts.collapsedFolders.includes(u.prefix);
    let worst: ChecksState | null = null;
    if (collapsed) {
      const top = worstChecks(u.members.map(checksOf));
      worst = top === "none" ? null : top;
    }
    rows.push({ kind: "folder", prefix: u.prefix, count: u.members.length, collapsed, worst });
    if (!collapsed) {
      for (const m of u.members) {
        rows.push({ kind: "branch", branch: m, label: m.name.slice(u.prefix.length + 1), indent: true, checks: checksOf(m) });
      }
    }
  }
  // Over every in-progress branch, hidden or folded ones too: the collapsed section's dot.
  const worst = worstChecks(branches.map(checksOf));
  return { total: branches.length, rows, hiddenCount: units.length - shown.length, worst };
}
