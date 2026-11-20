import type { FileDiff } from "../generated/FileDiff";

export type DiffRow =
  | { kind: "hunk"; header: string; hunk: number }
  | {
      kind: "context" | "add" | "del" | "noNewline";
      oldNo: number | null;
      newNo: number | null;
      text: string;
      truncated: boolean;
      hunk: number;
    };

export function flattenDiff(diff: FileDiff): DiffRow[] {
  const rows: DiffRow[] = [];
  diff.hunks.forEach((h, hunk) => {
    rows.push({ kind: "hunk", header: h.header, hunk });
    for (const l of h.lines) {
      rows.push({
        kind: l.kind,
        oldNo: l.oldNo,
        newNo: l.newNo,
        text: l.text,
        truncated: l.truncated,
        hunk,
      });
    }
  });
  return rows;
}

const short = (sha: string | null) => (sha ? sha.slice(0, 7) : "none");

/** Text for diffs that have no content rows; `null` when there is something to render. */
export function specialState(diff: FileDiff): string | null {
  if (diff.status === "U") return "Conflicted file: resolve it in a terminal or editor";
  if (diff.tooLarge) return null;
  if (diff.binary) {
    return diff.binarySize == null
      ? "Binary file"
      : `Binary file, ${Math.ceil(diff.binarySize / 1024)} KB`;
  }
  if (diff.submodule) {
    return `Submodule ${short(diff.submodule.oldSha)} → ${short(diff.submodule.newSha)}`;
  }
  if (diff.hunks.length === 0) {
    if (diff.modeChange) return `File mode ${diff.modeChange.old} → ${diff.modeChange.new}`;
    if (diff.status === "A" || diff.status === "D") return "Empty file";
    if (diff.status === "R" || diff.status === "C") return "Renamed without changes";
  }
  return null;
}

/** Placeholder text of a too-large diff: its line count, or its size when the file was not read. */
export function largeLabel(diff: FileDiff): string {
  if (diff.lineCount > 0) return `Large diff (${diff.lineCount} lines)`;
  if (diff.binarySize != null) return `Large diff (${(diff.binarySize / (1024 * 1024)).toFixed(1)} MB)`;
  return "Large diff";
}
