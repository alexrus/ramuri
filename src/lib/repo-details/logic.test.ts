import { describe, expect, it } from "vitest";
import type { RepoData } from "../generated/RepoData";
import { baseTip, fetchedLabel, formatSize, keepNewer } from "./logic";

describe("repo details logic", () => {
  it("format_size_units", () => {
    expect(formatSize(0)).toBe("0 KB");
    expect(formatSize(1536)).toBe("2 KB");
    expect(formatSize(1572864)).toBe("1.5 MB");
    expect(formatSize(2 * 1024 * 1024)).toBe("2 MB");
    expect(formatSize(44040192)).toBe("42 MB");
    expect(formatSize(3221225472)).toBe("3 GB");
    expect(formatSize(1048575)).toBe("1 MB");
    expect(formatSize(1073741823)).toBe("1 GB");
  });

  it("keep_newer_drops_older", () => {
    const held = { version: 6, n: "a" };
    expect(keepNewer(held, { version: 5, n: "b" })).toBe(held);
    const newer = { version: 7, n: "c" };
    expect(keepNewer(held, newer)).toBe(newer);
    expect(keepNewer(null, newer)).toBe(newer);
  });

  it("base_tip_from_snapshot", () => {
    const data = {
      base: { name: "main", source: "auto" },
      localBranches: [
        { name: "x", tipSha: "1" },
        { name: "main", tipSha: "abc" },
      ],
    } as unknown as RepoData;
    expect(baseTip(data)).toBe("abc");
    expect(baseTip({ ...data, base: null })).toBeNull();
    expect(baseTip(null)).toBeNull();
    expect(baseTip(undefined)).toBeNull();
  });

  it("fetched_label_never_and_ago", () => {
    const now = Date.parse("2026-11-20T10:10:00Z");
    expect(fetchedLabel(null, now)).toBe("Never fetched");
    expect(fetchedLabel({ at: "2026-11-20T10:00:00Z", ok: false, auto: false, error: null }, now)).toBe(
      "Fetched 10 min ago",
    );
  });
});
