// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { EditorView } from "@codemirror/view";
import { folderIcon } from "./icons";
import { PATHS } from "../ui/icons";

const h = vi.hoisted(() => ({
  disk: new Map<string, string>(),
  // the store keeps state per (repo, source) for the app run: each test opens a fresh repo id
  id: 0,
}));
const ipc = vi.hoisted(() => ({
  getFileListing: vi.fn(),
  getWorktreeFiles: vi.fn(),
  getFileView: vi.fn(),
  getLastCommitForPath: vi.fn(),
  writeFile: vi.fn(),
  setUnsavedEdits: vi.fn(async () => {}),
  openInEditor: vi.fn(),
}));
const sel = vi.hoisted(() => ({ select: vi.fn(async () => true) }));
const bv = vi.hoisted(() => ({ queueChangesFile: vi.fn(), clearQueuedChangesFile: vi.fn() }));
vi.mock("../stores/branchView.svelte", () => bv);
vi.mock("../ipc", () => ipc);
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: () => ({ version: 1, data: { head: { kind: "branch", name: "main" } } }) },
  onSnapshotsChanged: () => () => {},
}));
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get repos() {
      return [{ id: h.id, name: "shop", root: "/w/shop", identity: null, parent: null }];
    },
  },
  select: sel.select,
}));

import FilesPanel from "./FilesPanel.svelte";

// jsdom has no layout: CodeMirror measures text ranges
Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
Range.prototype.getBoundingClientRect = () => new DOMRect();

const wf = (path: string, worktreeStatus: string) => ({
  path,
  origPath: null,
  status: "modified",
  indexStatus: ".",
  worktreeStatus,
  conflicted: false,
  stagedLines: { added: 0, removed: 0 },
  unstagedLines: { added: 0, removed: 0 },
  binary: false,
  group: 0,
});

beforeEach(() => {
  vi.clearAllMocks();
  h.id++;
  h.disk = new Map([
    ["README.md", "# shop\n"],
    ["app.ts", "export {};\n"],
    ["src/checkout/totals.ts", "export const total = 1;\n"],
  ]);
  ipc.getFileListing.mockResolvedValue({ version: 1, paths: [...h.disk.keys(), "gone.txt"] });
  ipc.getWorktreeFiles.mockResolvedValue({ version: 1, files: [wf("src/checkout/totals.ts", "M")] });
  ipc.getFileView.mockImplementation(async (_r: number, p: string) => {
    const text = h.disk.get(p);
    return text === undefined
      ? { version: 1, content: { kind: "missing" }, stamp: null, marks: [] }
      : { version: 1, content: { kind: "text", text }, stamp: "s1", marks: [] };
  });
  ipc.getLastCommitForPath.mockResolvedValue({ sha: "abc1234", subject: "seed", author: "Ana", time: "2026-12-01T00:00:00Z" });
  ipc.writeFile.mockResolvedValue({ kind: "conflict", stamp: "s2" });
});
afterEach(cleanup);

const panel = async () => {
  const r = render(FilesPanel, { repoId: h.id, source: h.id });
  await screen.findByText("README.md");
  return r;
};
const row = (name: string) => screen.getByText(name, { selector: ".tree .name" });
const tabs = () => [...document.querySelectorAll(".tab")];
const editor = () => EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement)!;
const shown = async (text: string) =>
  waitFor(() => expect(document.querySelector(".cm-content")?.textContent).toContain(text));

describe("FilesPanel", () => {
  it("shows file and folder icons in the tree", async () => {
    await panel();
    const icon = (name: string) => [...row(name).closest(".trow")!.querySelectorAll("svg.fi path")].at(-1)!.getAttribute("d");
    const d = (n: keyof typeof PATHS) => [...PATHS[n].matchAll(/ d="([^"]+)"/g)].at(-1)![1];
    expect(icon("README.md")).toBe(d("file-text"));
    expect(icon("src")).toBe(d(folderIcon(false)));
  });

  it("shows the header and filter chips with counts", async () => {
    await panel();
    expect(screen.getByText("shop / Files")).toBeTruthy();
    expect(screen.getByRole("button", { name: "All · 4" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Changed · 1" })).toBeTruthy();
  });

  it("click opens an italic preview tab that the next click replaces; double click pins", async () => {
    await panel();
    await fireEvent.click(row("README.md"));
    await shown("# shop");
    expect(tabs()).toHaveLength(1);
    expect(tabs()[0].classList.contains("preview")).toBe(true);
    await fireEvent.click(row("app.ts"));
    await shown("export {};");
    expect(tabs().map((t) => t.textContent)).toEqual([expect.stringContaining("app.ts")]);
    await fireEvent.dblClick(row("app.ts"));
    expect(tabs()[0].classList.contains("preview")).toBe(false);
  });

  it("editing shows the dirty dot and Save; a conflicting save shows the banner", async () => {
    await panel();
    await fireEvent.click(row("README.md"));
    await shown("# shop");
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    editor().dispatch({ changes: { from: 0, insert: "x" } });
    await waitFor(() => expect(document.querySelector(".tab .dirty")).toBeTruthy());
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Changed on disk")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Reload" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Keep mine" })).toBeTruthy();
    expect(tabs()[0].classList.contains("conflict")).toBe(true);
  });

  it("the footer shows the last commit once it arrives", async () => {
    await panel();
    await fireEvent.click(row("README.md"));
    await shown("# shop");
    expect(await screen.findByText("abc1234")).toBeTruthy();
    expect(document.querySelector(".foot")?.textContent).toContain("seed");
  });

  it("keeps undo history when another file is opened and closed over", async () => {
    await panel();
    await fireEvent.click(row("README.md"));
    await shown("# shop");
    editor().dispatch({ changes: { from: 0, insert: "x" } });
    await waitFor(() => expect(document.querySelector(".tab .dirty")).toBeTruthy());
    await fireEvent.click(row("gone.txt"));
    await screen.findByText("Deleted on disk");
    await fireEvent.click(row("app.ts"));
    await shown("export {};");
    await fireEvent.click(tabs()[0]);
    await shown("x# shop");
    const mac = /Mac/.test(navigator.platform);
    await fireEvent.keyDown(editor().contentDOM, { key: "z", metaKey: mac, ctrlKey: !mac });
    await waitFor(() => expect(document.querySelector(".tab .dirty")).toBeNull());
    expect(document.querySelector(".cm-content")?.textContent).not.toContain("x# shop");
  });

  it("⌘S saves the active dirty tab with the focus outside the editor", async () => {
    await panel();
    await fireEvent.click(row("README.md"));
    await shown("# shop");
    editor().dispatch({ changes: { from: 0, insert: "x" } });
    await waitFor(() => expect(document.querySelector(".tab .dirty")).toBeTruthy());
    await fireEvent.click(tabs()[0]);
    await fireEvent.keyDown(window, { key: "s", metaKey: true });
    expect(ipc.writeFile).toHaveBeenCalledTimes(1);
    expect(ipc.writeFile).toHaveBeenCalledWith(h.id, "README.md", "x# shop\n", "s1");
  });

  it("⌘S in the editor saves once", async () => {
    await panel();
    await fireEvent.click(row("README.md"));
    await shown("# shop");
    editor().dispatch({ changes: { from: 0, insert: "x" } });
    await waitFor(() => expect(document.querySelector(".tab .dirty")).toBeTruthy());
    const mac = /Mac/.test(navigator.platform);
    await fireEvent.keyDown(editor().contentDOM, { key: "s", metaKey: mac, ctrlKey: !mac });
    expect(ipc.writeFile).toHaveBeenCalledTimes(1);
  });

  it("Changed hides unchanged files and expands folders", async () => {
    await panel();
    await fireEvent.click(screen.getByRole("button", { name: "Changed · 1" }));
    expect(screen.queryByText("README.md")).toBeNull();
    expect(row("totals.ts")).toBeTruthy();
  });

  it("a missing file shows Deleted on disk", async () => {
    await panel();
    await fireEvent.click(row("gone.txt"));
    expect(await screen.findByText("Deleted on disk")).toBeTruthy();
  });

  it("⌘P + Enter opens the match pinned", async () => {
    await panel();
    await fireEvent.keyDown(window, { key: "p", metaKey: true });
    const input = screen.getByPlaceholderText("Go to file");
    await fireEvent.input(input, { target: { value: "totals" } });
    await fireEvent.keyDown(input, { key: "Enter" });
    await shown("export const total");
    expect(screen.queryByPlaceholderText("Go to file")).toBeNull();
    expect(tabs()).toHaveLength(1);
    expect(tabs()[0].classList.contains("preview")).toBe(false);
    expect(tabs()[0].textContent).toContain("totals.ts");
  });

  it("Ctrl-P and Ctrl-S are left to the editor (macOS: Ctrl-P is cursor up)", async () => {
    await panel();
    await fireEvent.click(row("README.md"));
    await shown("# shop");
    editor().dispatch({ changes: { from: 0, insert: "x" } });
    await waitFor(() => expect(document.querySelector(".tab .dirty")).toBeTruthy());
    await fireEvent.click(tabs()[0]);
    await fireEvent.keyDown(window, { key: "p", ctrlKey: true });
    await fireEvent.keyDown(window, { key: "s", ctrlKey: true });
    expect(screen.queryByPlaceholderText("Go to file")).toBeNull();
    expect(ipc.writeFile).not.toHaveBeenCalled();
  });

  it("Diff queues the file and selects the source head branch", async () => {
    await panel();
    await fireEvent.click(screen.getByRole("button", { name: "Changed · 1" }));
    await fireEvent.click(row("totals.ts"));
    await shown("export const total");
    await fireEvent.click(screen.getByRole("button", { name: "Diff" }));
    expect(bv.queueChangesFile).toHaveBeenCalledWith(h.id, "main", "src/checkout/totals.ts", "changes");
    expect(sel.select).toHaveBeenCalledWith({ kind: "branch", repoId: h.id, name: "main" });
    expect(bv.clearQueuedChangesFile).not.toHaveBeenCalled();
  });

  it("Diff clears the queued file when the guard cancels", async () => {
    sel.select.mockResolvedValueOnce(false);
    await panel();
    await fireEvent.click(screen.getByRole("button", { name: "Changed · 1" }));
    await fireEvent.click(row("totals.ts"));
    await shown("export const total");
    await fireEvent.click(screen.getByRole("button", { name: "Diff" }));
    await waitFor(() => expect(bv.clearQueuedChangesFile).toHaveBeenCalled());
  });
});
