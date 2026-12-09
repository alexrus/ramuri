// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, screen, waitFor } from "@testing-library/svelte";
import type { Selection } from "../stores/selection-logic";

const disk = vi.hoisted(() => new Map<string, { text: string; stamp: string }>());
const ipc = vi.hoisted(() => ({
  getFileListing: vi.fn(async () => ({ version: 1, paths: [...disk.keys()] })),
  getWorktreeFiles: vi.fn(async () => ({ version: 1, files: [] })),
  getFileView: vi.fn(async (_r: number, p: string) => ({
    version: 1,
    content: { kind: "text", text: disk.get(p)!.text },
    stamp: disk.get(p)!.stamp,
    marks: [],
  })),
  getLastCommitForPath: vi.fn(async () => null),
  writeFile: vi.fn(async (_r: number, p: string, text: string, stamp: string) => {
    const f = disk.get(p)!;
    if (f.stamp !== stamp) return { kind: "conflict", stamp: f.stamp };
    disk.set(p, { text, stamp: `${stamp}+` });
    return { kind: "saved", stamp: `${stamp}+` };
  }),
  setUnsavedEdits: vi.fn(async () => {}),
}));
const here = vi.hoisted(() => ({
  sel: { kind: "files", repoId: 1, source: 2 } as Selection,
  behind: { kind: "files", repoId: 1, source: 2 } as Selection,
}));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/snapshots.svelte", () => ({ snapshots: { get: () => undefined }, onSnapshotsChanged: () => () => {} }));
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get value() {
      return here.sel;
    },
    repos: [
      { id: 2, name: "web" },
      { id: 3, name: "web-feat" },
    ],
  },
  backdropSelection: () => (here.sel.kind === "allBranches" ? here.behind : here.sel),
}));

import * as files from "../stores/files.svelte";
import { closeTabAsking, guardLeave } from "./guard";

const flush = () => new Promise((r) => setTimeout(r, 0));
const other: Selection = { kind: "repo", repoId: 1 };

async function answer(name: "Save" | "Discard" | "Cancel") {
  await fireEvent.click(await screen.findByRole("button", { name }));
}

beforeEach(async () => {
  disk.clear();
  disk.set("a.ts", { text: "a\n", stamp: "s1" });
  disk.set("b.ts", { text: "b\n", stamp: "s1" });
  files.discardAll();
  files.openFiles(1, 2);
  await flush();
  files.openPreview("a.ts");
  await flush();
});
afterEach(() => cleanup());

const dirty = () => files.edit("a.ts", "mine");
const open = () => [...files.filesView.tabs, files.filesView.preview];

describe("guardLeave", () => {
  it("is true at once with nothing dirty", async () => {
    expect(await guardLeave(other)).toBe(true);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("is true at once for the same files selection", async () => {
    dirty();
    expect(await guardLeave({ kind: "files", repoId: 1, source: 2 })).toBe(true);
  });

  it("lists the dirty files; cancel stays and keeps the buffers", async () => {
    dirty();
    const p = guardLeave(other);
    expect(await screen.findByText("Unsaved changes")).toBeTruthy();
    expect(screen.getByText("a.ts")).toBeTruthy();
    await answer("Cancel");
    expect(await p).toBe(false);
    expect(files.buffer("a.ts")).toBe("mine");
    await waitFor(() => expect(screen.queryByText("Unsaved changes")).toBeNull());
  });

  it("discard leaves and clears the buffers", async () => {
    dirty();
    const p = guardLeave(other);
    await answer("Discard");
    expect(await p).toBe(true);
    expect(files.hasUnsaved()).toBe(false);
  });

  it("save writes and leaves", async () => {
    dirty();
    const p = guardLeave(other);
    await answer("Save");
    expect(await p).toBe(true);
    expect(disk.get("a.ts")!.text).toBe("mine");
  });

  it("save with a conflict stays", async () => {
    dirty();
    disk.set("a.ts", { text: "theirs", stamp: "s2" });
    const p = guardLeave(other);
    await answer("Save");
    expect(await p).toBe(false);
    expect(files.buffer("a.ts")).toBe("mine");
  });

  it("save with a conflict in another tab of this source shows that tab and its banner", async () => {
    dirty();
    files.pin("b.ts");
    await flush();
    expect(files.filesView.active).toBe("b.ts");
    disk.set("a.ts", { text: "theirs", stamp: "s2" });
    const p = guardLeave(other);
    await answer("Save");
    expect(await p).toBe(false);
    await flush();
    expect(files.filesView.active).toBe("a.ts");
    expect(files.filesView.conflict).toBe(true);
    expect(files.filesView.conflictPaths).toEqual(new Set(["a.ts"]));
    files.closeTab("b.ts");
  });

  it("save failing in another source names its unsaved paths", async () => {
    files.openFiles(1, 3);
    await flush();
    files.openPreview("b.ts");
    await flush();
    files.edit("b.ts", "theirs");
    disk.set("b.ts", { text: "agent", stamp: "s9" });
    files.openFiles(1, 2);
    await flush();
    dirty();
    const p = guardLeave(other);
    await answer("Save");
    expect(await p).toBe(false);
    expect(files.filesView.error).toBe("Not saved: web-feat: b.ts");
    expect(disk.get("a.ts")!.text).toBe("mine");
    files.discardAll();
  });

  it("the same file dirty in two spaces of one source is listed once; later leaves still ask", async () => {
    dirty();
    files.openFiles(2, 2);
    await flush();
    files.openPreview("a.ts");
    await flush();
    files.edit("a.ts", "other");
    const p = guardLeave(other);
    await screen.findByText("Unsaved changes");
    expect(screen.getAllByText("a.ts")).toHaveLength(1);
    await answer("Cancel");
    expect(await p).toBe(false);
    await waitFor(() => expect(screen.queryByText("Unsaved changes")).toBeNull());
    const again = guardLeave(other);
    await answer("Discard");
    expect(await again).toBe(true);
    files.openFiles(1, 2);
    await flush();
  });

  it("from the All branches modal over Files: asks; returning to the same Files does not", async () => {
    dirty();
    here.sel = { kind: "allBranches", repoId: 1 };
    try {
      expect(await guardLeave({ kind: "files", repoId: 1, source: 2 })).toBe(true);
      const p = guardLeave({ kind: "branch", repoId: 1, name: "main" });
      await answer("Cancel");
      expect(await p).toBe(false);
      expect(files.buffer("a.ts")).toBe("mine");
    } finally {
      here.sel = here.behind;
    }
  });

  it("lists dirty files of every source, named by source", async () => {
    dirty();
    files.openFiles(1, 3);
    await flush();
    files.openPreview("b.ts");
    await flush();
    files.edit("b.ts", "theirs");
    const p = guardLeave(other);
    expect(await screen.findByText("web: a.ts")).toBeTruthy();
    expect(screen.getByText("web-feat: b.ts")).toBeTruthy();
    await answer("Discard");
    expect(await p).toBe(true);
    files.openFiles(1, 2);
    await flush();
  });

  it("a second leave while asking does not proceed", async () => {
    dirty();
    const first = guardLeave(other);
    await screen.findByText("Unsaved changes");
    expect(await guardLeave({ kind: "repo", repoId: 3 })).toBe(false);
    await answer("Discard");
    expect(await first).toBe(true);
  });
});

it("tells the backend when unsaved edits appear and go", async () => {
  ipc.setUnsavedEdits.mockClear();
  dirty();
  await flush();
  expect(ipc.setUnsavedEdits).toHaveBeenLastCalledWith(true);
  files.discardAll();
  await flush();
  expect(ipc.setUnsavedEdits).toHaveBeenLastCalledWith(false);
});

describe("closeTabAsking", () => {
  it("closes a clean tab without asking", async () => {
    await closeTabAsking("a.ts");
    expect(files.filesView.preview).toBeNull();
  });

  it("asks for the one file; cancel keeps the tab", async () => {
    dirty();
    const p = closeTabAsking("a.ts");
    await answer("Cancel");
    await p;
    expect(open()).toContain("a.ts");
    expect(files.buffer("a.ts")).toBe("mine");
  });

  it("save writes then closes", async () => {
    dirty();
    const p = closeTabAsking("a.ts");
    await answer("Save");
    await p;
    expect(disk.get("a.ts")!.text).toBe("mine");
    expect(open()).not.toContain("a.ts");
  });

  it("save with a conflict keeps the tab open", async () => {
    dirty();
    disk.set("a.ts", { text: "theirs", stamp: "s2" });
    const p = closeTabAsking("a.ts");
    await answer("Save");
    await p;
    expect(open()).toContain("a.ts");
  });
});
