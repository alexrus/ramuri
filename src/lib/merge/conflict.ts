import type { OperationInfo } from "../generated/OperationInfo";

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** Banner line for the operation in progress; `null` when there is none. */
export function bannerText(info: OperationInfo, active: string): string | null {
  const files = plural(info.conflicted, "conflicted file", "conflicted files");
  switch (info.kind.kind) {
    case "merge":
      return `Merging ${info.theirName ?? "?"} into ${active} · ${files}`;
    case "rebase":
      return `Rebasing ${info.branch ?? active} onto ${info.ontoName ?? "?"} · ${files}`;
    case "cherryPick":
      return "A cherry-pick is in progress: finish or abort it in a terminal";
    case "revert":
      return "A revert is in progress: finish or abort it in a terminal";
    case "none":
      return null;
  }
}

export function commitMergeState(conflicted: number): { disabled: boolean; label: string } {
  return conflicted > 0
    ? { disabled: true, label: `Resolve ${plural(conflicted, "conflict", "conflicts")} to commit` }
    : { disabled: false, label: "Commit merge" };
}

export const errText = (e: unknown): string =>
  typeof e === "string"
    ? e
    : e && typeof e === "object" && "message" in e && typeof (e as { message: unknown }).message === "string"
      ? (e as { message: string }).message
      : JSON.stringify(e);
