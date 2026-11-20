import { describe, expect, it } from "vitest";
import type { FileDiff } from "../generated/FileDiff";
import { flattenDiff, largeLabel, specialState } from "./rows";

export function diff(over: Partial<FileDiff> = {}): FileDiff {
  return {
    oldPath: "a.ts",
    newPath: "a.ts",
    status: "M",
    binary: false,
    binarySize: null,
    submodule: null,
    modeChange: null,
    hunks: [],
    lineCount: 0,
    tooLarge: false,
    ...over,
  };
}

describe("flattenDiff", () => {
  it("rows_flatten_hunks_with_numbers", () => {
    const d = diff({
      hunks: [
        {
          header: "@@ -1,2 +1,2 @@",
          lines: [
            { kind: "context", oldNo: 1, newNo: 1, text: "a", truncated: false },
            { kind: "del", oldNo: 2, newNo: null, text: "b", truncated: false },
            { kind: "add", oldNo: null, newNo: 2, text: "c", truncated: false },
          ],
        },
        {
          header: "@@ -10 +10 @@",
          lines: [{ kind: "noNewline", oldNo: null, newNo: null, text: "x", truncated: true }],
        },
      ],
    });
    const rows = flattenDiff(d);
    expect(rows).toEqual([
      { kind: "hunk", header: "@@ -1,2 +1,2 @@", hunk: 0 },
      { kind: "context", oldNo: 1, newNo: 1, text: "a", truncated: false, hunk: 0 },
      { kind: "del", oldNo: 2, newNo: null, text: "b", truncated: false, hunk: 0 },
      { kind: "add", oldNo: null, newNo: 2, text: "c", truncated: false, hunk: 0 },
      { kind: "hunk", header: "@@ -10 +10 @@", hunk: 1 },
      { kind: "noNewline", oldNo: null, newNo: null, text: "x", truncated: true, hunk: 1 },
    ]);
  });
});

describe("specialState", () => {
  it("special_states_text", () => {
    expect(specialState(diff({ binary: true, binarySize: 1500 }))).toBe("Binary file, 2 KB");
    expect(
      specialState(diff({ submodule: { oldSha: "1234567890", newSha: "abcdefghij" } })),
    ).toBe("Submodule 1234567 → abcdefg");
    expect(specialState(diff({ modeChange: { old: "100644", new: "100755" } }))).toBe(
      "File mode 100644 → 100755",
    );
    expect(specialState(diff({ status: "A" }))).toBe("Empty file");
    expect(specialState(diff({ status: "D" }))).toBe("Empty file");
    expect(specialState(diff({ status: "R" }))).toBe("Renamed without changes");
    expect(specialState(diff({ status: "C" }))).toBe("Renamed without changes");
    expect(specialState(diff({ status: " " }))).toBeNull();
    expect(specialState(diff({ status: "M" }))).toBeNull();
    expect(
      specialState(
        diff({
          lineCount: 1,
          hunks: [
            { header: "@@", lines: [{ kind: "add", oldNo: null, newNo: 1, text: "x", truncated: false }] },
          ],
        }),
      ),
    ).toBeNull();
    expect(specialState(diff({ tooLarge: true, lineCount: 6000 }))).toBeNull();
  });
});

describe("conflicted and large", () => {
  it("conflicted_file_special_state", () => {
    expect(specialState(diff({ status: "U" }))).toBe("Conflicted file: resolve it in a terminal or editor");
  });

  it("large_label_lines_or_size", () => {
    expect(largeLabel(diff({ tooLarge: true, lineCount: 6000 }))).toBe("Large diff (6000 lines)");
    expect(largeLabel(diff({ tooLarge: true, lineCount: 0, binarySize: 9 * 1024 * 1024 }))).toBe(
      "Large diff (9.0 MB)",
    );
    expect(largeLabel(diff({ tooLarge: true, lineCount: 0 }))).toBe("Large diff");
  });
});
