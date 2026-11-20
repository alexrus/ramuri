import type { BranchHistory } from "../generated/BranchHistory";
import type { HistoryCommit } from "../generated/HistoryCommit";
import type { GroupKind } from "../generated/GroupKind";

/** Appends the page's commits to the same-kind group (new kinds are added) and takes its cursor. */
export function mergePage(h: BranchHistory, page: BranchHistory): BranchHistory {
  const groups = h.groups.map((g) => ({ ...g, commits: [...g.commits] }));
  for (const g of page.groups) {
    const into = groups.find((x) => x.kind === g.kind);
    if (into) {
      into.commits.push(...g.commits);
      into.total = g.total;
    } else groups.push({ ...g, commits: [...g.commits] });
  }
  return { groups, nextCursor: page.nextCursor };
}

export function groupTitle(kind: GroupKind): string {
  switch (kind) {
    case "notPushed":
      return "Not pushed";
    case "notPulled":
      return "Not pulled";
    case "pushed":
      return "Pushed";
    case "log":
      return "Commits";
  }
}

const pad = (n: number) => String(n).padStart(2, "0");

/** `YYYY-MM-DD HH:MM` in local time. */
export function formatDate(unix: number): string {
  const d = new Date(unix * 1000);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function relativeTime(unix: number, now: number): string {
  const s = now - unix;
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 7 * 86400) {
    const d = Math.floor(s / 86400);
    return `${d} ${d === 1 ? "day" : "days"} ago`;
  }
  return formatDate(unix).slice(0, 10);
}

export type HistoryItem =
  | { type: "header"; kind: GroupKind; total: number }
  | { type: "pr" }
  | { type: "commit"; kind: GroupKind; commit: HistoryCommit };

/** Flat row list for the virtual list; `pr` marks the first remote group when `withPr`. */
export function flattenHistory(h: BranchHistory | null, withPr: boolean): HistoryItem[] {
  const out: HistoryItem[] = [];
  let prDone = !withPr;
  for (const g of h?.groups ?? []) {
    if (g.total === 0 && g.commits.length === 0) continue;
    if (!prDone && (g.kind === "notPulled" || g.kind === "pushed")) {
      out.push({ type: "pr" });
      prDone = true;
    }
    out.push({ type: "header", kind: g.kind, total: g.total });
    for (const commit of g.commits) out.push({ type: "commit", kind: g.kind, commit });
  }
  return out;
}
