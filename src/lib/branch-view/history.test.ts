import { describe, expect, it } from "vitest";
import type { BranchHistory } from "../generated/BranchHistory";
import { formatDate, groupTitle, mergePage, relativeTime } from "./history";

const c = (sha: string) => ({ sha, parents: [], subject: sha, authorName: "a", authorTime: 0 });

describe("history", () => {
  it("merge_page_appends", () => {
    const h: BranchHistory = {
      groups: [
        { kind: "notPushed", total: 3, commits: [c("1")] },
        { kind: "pushed", total: 5, commits: [c("2")] },
      ],
      nextCursor: "pushed:1",
    };
    const page: BranchHistory = {
      groups: [{ kind: "pushed", total: 5, commits: [c("3")] }, { kind: "log", total: 1, commits: [c("4")] }],
      nextCursor: null,
    };
    const m = mergePage(h, page);
    expect(m.groups.map((g) => [g.kind, g.commits.map((x) => x.sha)])).toEqual([
      ["notPushed", ["1"]],
      ["pushed", ["2", "3"]],
      ["log", ["4"]],
    ]);
    expect(m.nextCursor).toBeNull();
    expect(h.groups[1].commits).toHaveLength(1);
  });

  it("group_titles", () => {
    expect(groupTitle("notPushed")).toBe("Not pushed");
    expect(groupTitle("notPulled")).toBe("Not pulled");
    expect(groupTitle("pushed")).toBe("Pushed");
    expect(groupTitle("log")).toBe("Commits");
  });

  it("relative_time_buckets", () => {
    const now = 1_800_000_000;
    expect(relativeTime(now - 30, now)).toBe("just now");
    expect(relativeTime(now + 5, now)).toBe("just now");
    expect(relativeTime(now - 5 * 60, now)).toBe("5 min ago");
    expect(relativeTime(now - 3 * 3600, now)).toBe("3 h ago");
    expect(relativeTime(now - 2 * 86400, now)).toBe("2 days ago");
    expect(relativeTime(now - 86400, now)).toBe("1 day ago");
    expect(relativeTime(now - 36 * 3600, now)).toBe("1 day ago");
    const old = now - 30 * 86400;
    expect(relativeTime(old, now)).toBe(formatDate(old).slice(0, 10));
    expect(relativeTime(old, now)).toMatch(/^\d{4}-\d{2}-\d{2}$/);
  });
});
