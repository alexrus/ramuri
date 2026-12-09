import { describe, expect, it } from "vitest";
import type { WorktreeFile } from "../generated/WorktreeFile";
import { buildTree, fileLetters, lineSeparator, quickOpen, reconcileTabs } from "./logic";

const wf = (over: Partial<WorktreeFile>): WorktreeFile => ({
  path: "x",
  origPath: null,
  status: "modified",
  indexStatus: ".",
  worktreeStatus: "M",
  conflicted: false,
  stagedLines: { added: 0, removed: 0 },
  unstagedLines: { added: 0, removed: 0 },
  binary: false,
  group: 0,
  ...over,
});

describe("files logic", () => {
  it("folders first, alphabetical, letters from worktree files", () => {
    const letters = fileLetters([
      wf({ path: "src/b.ts", worktreeStatus: "M", indexStatus: "." }),
      wf({ path: "new.txt", indexStatus: "?", worktreeStatus: "?" }),
    ]);
    const t = buildTree(["src/b.ts", "src/a.ts", "new.txt", "README.md"], letters, false);
    expect(t.map((n) => n.name)).toEqual(["src", "new.txt", "README.md"]);
    expect(t[0].changed).toBe(true);
    expect(t[0].children.map((n) => [n.name, n.letter])).toEqual([
      ["a.ts", null],
      ["b.ts", "M"],
    ]);
    expect(t[1].letter).toBe("A");
  });

  it("changedOnly keeps changed files and their folders", () => {
    const letters = fileLetters([wf({ path: "src/b.ts" })]);
    const t = buildTree(["src/b.ts", "src/a.ts", "lib/c.ts", "README.md"], letters, true);
    expect(t.map((n) => n.name)).toEqual(["src"]);
    expect(t[0].children.map((n) => n.name)).toEqual(["b.ts"]);
  });

  it("staged-only file uses index letter; conflict is C", () => {
    const l = fileLetters([
      wf({ path: "a", indexStatus: "A", worktreeStatus: "." }),
      wf({ path: "b", conflicted: true, indexStatus: "U", worktreeStatus: "U" }),
    ]);
    expect(l.get("a")).toBe("A");
    expect(l.get("b")).toBe("C");
  });

  it("untracked nested repo entry (trailing slash) is a leaf", () => {
    const t = buildTree(["vendor/lib/", "a.ts"], new Map(), false);
    const vendor = t[0];
    expect(vendor.name).toBe("vendor");
    expect(vendor.children).toHaveLength(1);
    expect(vendor.children[0]).toMatchObject({ name: "lib", path: "vendor/lib/", dir: false, children: [] });
  });

  it("quickOpen ranks name matches first", () => {
    expect(quickOpen(["totals/x.ts", "src/checkout/totals.ts"], "tot")[0]).toBe("src/checkout/totals.ts");
    expect(quickOpen(["a"], "")).toEqual([]);
    expect(quickOpen(["abc"], "xz")).toEqual([]);
  });

  it("reconcileTabs closes vanished untracked file unless dirty", () => {
    const letters = new Map([["c", "M"]]);
    const r = reconcileTabs(["a", "b", "c", "d"], "a", new Set(["d"]), letters, new Set(["b"]));
    expect(r).toEqual({ tabs: ["b", "c", "d"], preview: null });
  });

  it("lineSeparator", () => {
    expect(lineSeparator("a\r\nb\n")).toBe("\r\n");
    expect(lineSeparator("a\nb")).toBe("\n");
    expect(lineSeparator("a")).toBe("\n");
  });
});
