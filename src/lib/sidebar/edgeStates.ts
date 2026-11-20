import type { SkipReason } from "../generated/SkipReason";

export function skipReasonText(r: SkipReason): string {
  switch (r.kind) {
    case "notGit":
      return "is not a Git repository, so it was skipped.";
    case "bare":
      return "is a bare repository, so it was skipped.";
    case "alreadyAdded":
      return "is already added.";
    case "notFound":
      return "was not found.";
  }
}
