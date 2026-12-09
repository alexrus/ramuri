// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  snaps: {} as Record<number, any>,
  subs: new Set<() => void>(),
  settings: null as any,
  settingsSubs: new Set<() => void>(),
}));
const ipc = vi.hoisted(() => ({
  getWorktreeFiles: vi.fn(),
  getBranchHistory: vi.fn(),
  getFileDiff: vi.fn(),
  stage: vi.fn(),
  unstage: vi.fn(),
  discard: vi.fn(),
  commit: vi.fn(),
  getCommit: vi.fn(),
  detectGenerators: vi.fn(),
  generateCommitMessage: vi.fn(),
  cancelGeneration: vi.fn(),
  on: vi.fn(),
}));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: (id: number) => h.snaps[id] },
  onSnapshotsChanged: (fn: () => void) => {
    h.subs.add(fn);
    return () => h.subs.delete(fn);
  },
}));
vi.mock("../stores/selection.svelte", () => ({
  selection: { repos: [{ id: 1, name: "repo" }] },
}));
vi.mock("../stores/settings.svelte", () => ({
  settings: {
    get value() {
      return h.settings;
    },
  },
  onSettingsChanged: (fn: () => void) => {
    h.settingsSubs.add(fn);
    return () => h.settingsSubs.delete(fn);
  },
}));

import BranchView from "./BranchView.svelte";
import { branchView, closeBranch, openBranch, queueChangesFile } from "../stores/branchView.svelte";
import { changesListWidth, historyListWidth } from "../layout/listWidth.svelte";

const data = (over: any = {}): any => ({
  head: { kind: "branch", name: "feat" },
  operation: { kind: "none" },
  base: null,
  localBranches: [
    { name: "feat", tipSha: "f1", upstream: null },
    { name: "a", tipSha: "a1", upstream: null },
  ],
  remoteBranches: [],
  worktree: { changedPaths: 1 },
  ...over,
});
const wf = (path: string, over: any = {}): any => ({
  path,
  origPath: null,
  status: "modified",
  indexStatus: ".",
  worktreeStatus: "M",
  conflicted: false,
  stagedLines: { added: 0, removed: 0 },
  unstagedLines: { added: 2, removed: 1 },
  binary: false,
  group: 0,
  ...over,
});
let version = 1;
const setSnap = (d: any) => (h.snaps[1] = { repoId: 1, version: ++version, data: d });
const fire = () => h.subs.forEach((f) => f());
const setFiles = (files: any[]) => ipc.getWorktreeFiles.mockResolvedValue({ version: ++version, files });
const list = (side: "changes" | "staged") => screen.getByTestId(`list-${side}`);
const row = (side: "changes" | "staged", path: string) =>
  list(side).querySelector(`[data-path="${CSS.escape(path)}"]`) as HTMLElement;

beforeEach(() => {
  vi.clearAllMocks();
  h.settings = null;
  h.snaps = {};
  setSnap(data());
  ipc.getBranchHistory.mockResolvedValue({ version: 1, groups: [], nextCursor: null });
  ipc.getFileDiff.mockReturnValue(new Promise(() => {}));
  ipc.stage.mockResolvedValue({ exitCode: 0, stdout: "", stderr: "", cancelled: false, timedOut: false });
  ipc.unstage.mockResolvedValue({ exitCode: 0, stdout: "", stderr: "", cancelled: false, timedOut: false });
  ipc.discard.mockResolvedValue({ exitCode: 0, stdout: "", stderr: "", cancelled: false, timedOut: false });
  ipc.detectGenerators.mockResolvedValue({ claude: null, codex: null });
  ipc.on.mockResolvedValue(() => {});
});
afterEach(cleanup);

const twoGroups = (threshold = 10) => ({
  stagedPosition: "below",
  fileGroupsCollapseThreshold: threshold,
  generator: "none",
  fileGroups: [
    { name: "Docs", patterns: [] },
    { name: "Source", patterns: [] },
  ],
});
const groupBox = (side: "changes" | "staged", label: string) =>
  within(list(side)).getByRole("checkbox", { name: label }) as HTMLInputElement;

describe("queueChangesFile", () => {
  afterEach(closeBranch);

  it("next openBranch of the same key opens Changes on that file, once", async () => {
    setSnap(data({ head: { kind: "branch", name: "a" } }));
    setFiles([wf("a.md"), wf("b.md")]);
    queueChangesFile(1, "feat", "b.md", "changes");
    openBranch(1, "feat");
    expect(branchView.tab).toBe("changes");
    expect(branchView.selectedFile).toEqual({ path: "b.md", side: "changes" });
    openBranch(1, "feat");
    expect(branchView.selectedFile).toBeNull();
  });

  it("is dropped by openBranch of another key", () => {
    queueChangesFile(1, "feat", "b.md", "staged");
    openBranch(1, "a");
    openBranch(1, "feat");
    expect(branchView.selectedFile).toBeNull();
  });
});

describe("ChangesTab", () => {
  it("group_stage_changes_side", async () => {
    h.settings = twoGroups();
    setFiles([wf("a.md"), wf("b.md"), wf("main.rs", { group: 1 })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "a.md")).toBeTruthy());
    const box = groupBox("changes", "Stage group Docs");
    await fireEvent.click(box);
    expect(ipc.stage).toHaveBeenCalledTimes(1);
    expect(ipc.stage).toHaveBeenCalledWith(1, ["a.md", "b.md"]);
    expect(box.checked).toBe(false);
  });

  it("group_unstage_staged_side", async () => {
    h.settings = twoGroups();
    setFiles([
      wf("a.md", { indexStatus: "M", worktreeStatus: "." }),
      wf("new.md", { origPath: "old.md", indexStatus: "R", worktreeStatus: "." }),
    ]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("staged", "a.md")).toBeTruthy());
    const box = groupBox("staged", "Unstage group Docs");
    expect(box.checked).toBe(true);
    await fireEvent.click(box);
    expect(ipc.unstage).toHaveBeenCalledTimes(1);
    expect(ipc.unstage).toHaveBeenCalledWith(1, ["a.md", "new.md", "old.md"]);
  });

  it("group_header_chevron_rotates_when_collapsed", async () => {
    h.settings = twoGroups(1);
    setFiles([wf("a.md"), wf("b.md")]);
    render(BranchView, { repoId: 1, name: "feat" });
    const header = await screen.findByRole("button", { name: /Docs · 2/ });
    const chev = () => header.querySelector("svg")!;
    expect(chev()).toBeTruthy();
    expect(chev().classList.contains("shut")).toBe(true);
    await fireEvent.click(header);
    expect(header.getAttribute("aria-expanded")).toBe("true");
    expect(chev().classList.contains("shut")).toBe(false);
  });

  it("group_stage_collapsed_group", async () => {
    h.settings = twoGroups(1);
    setFiles([wf("a.md"), wf("b.md")]);
    render(BranchView, { repoId: 1, name: "feat" });
    const header = await screen.findByRole("button", { name: /Docs · 2/ });
    expect(header.getAttribute("aria-expanded")).toBe("false");
    expect(row("changes", "a.md")).toBeNull();
    await fireEvent.click(groupBox("changes", "Stage group Docs"));
    expect(ipc.stage).toHaveBeenCalledWith(1, ["a.md", "b.md"]);
  });

  it("group_check_does_not_toggle_collapse", async () => {
    h.settings = twoGroups();
    setFiles([wf("a.md")]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "a.md")).toBeTruthy());
    await fireEvent.click(groupBox("changes", "Stage group Docs"));
    expect(screen.getByRole("button", { name: /Docs · 1/ }).getAttribute("aria-expanded")).toBe("true");
    expect(row("changes", "a.md")).toBeTruthy();
  });

  it("group_stage_skips_conflicted", async () => {
    h.settings = twoGroups();
    setFiles([wf("a.md"), wf("c.md", { conflicted: true, worktreeStatus: "U", indexStatus: "U" })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "a.md")).toBeTruthy());
    await fireEvent.click(groupBox("changes", "Stage group Docs"));
    expect(ipc.stage).toHaveBeenCalledWith(1, ["a.md"]);
    cleanup();
    setFiles([wf("c.md", { conflicted: true, worktreeStatus: "U", indexStatus: "U" })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "c.md")).toBeTruthy());
    expect(groupBox("changes", "Stage group Docs").disabled).toBe(true);
  });

  it("file_groups_change_reloads_files", async () => {
    const s = (names: string[]) => ({
      stagedPosition: "below",
      fileGroupsCollapseThreshold: 10,
      generator: "none",
      fileGroups: names.map((name) => ({ name, patterns: [`${name}/**`] })),
    });
    h.settings = s(["docs"]);
    setFiles([wf("a.txt")]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "a.txt")).toBeTruthy());
    const calls = ipc.getWorktreeFiles.mock.calls.length;
    // same groups by value: no reload
    h.settings = s(["docs"]);
    h.settingsSubs.forEach((f) => f());
    await Promise.resolve();
    expect(ipc.getWorktreeFiles).toHaveBeenCalledTimes(calls);
    h.settings = s(["docs", "tests"]);
    h.settingsSubs.forEach((f) => f());
    await waitFor(() => expect(ipc.getWorktreeFiles).toHaveBeenCalledTimes(calls + 1));
  });

  it("unmount_stops_queries", async () => {
    setFiles([wf("a.txt")]);
    const view = render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "a.txt")).toBeTruthy());
    view.unmount();
    ipc.getWorktreeFiles.mockClear();
    ipc.getBranchHistory.mockClear();
    setSnap(data({ worktree: { changedPaths: 2 } }));
    fire();
    await Promise.resolve();
    expect(ipc.getWorktreeFiles).not.toHaveBeenCalled();
    expect(ipc.getBranchHistory).not.toHaveBeenCalled();
  });

  it("partially_staged_in_both_lists", async () => {
    setFiles([wf("p.txt", { indexStatus: "M", worktreeStatus: "M" })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "p.txt")).toBeTruthy());
    expect(row("staged", "p.txt")).toBeTruthy();
    await fireEvent.click(within(row("changes", "p.txt")).getByRole("checkbox"));
    expect(ipc.stage).toHaveBeenCalledWith(1, ["p.txt"]);
    await fireEvent.click(within(row("staged", "p.txt")).getByRole("checkbox"));
    expect(ipc.unstage).toHaveBeenCalledWith(1, ["p.txt"]);
  });

  it("rename_stage_sends_new_path_unstage_both", async () => {
    setFiles([
      wf("new.txt", { origPath: "old.txt", indexStatus: "R", worktreeStatus: "M" }),
    ]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "new.txt")).toBeTruthy());
    await fireEvent.click(within(row("changes", "new.txt")).getByRole("checkbox"));
    expect(ipc.stage).toHaveBeenCalledWith(1, ["new.txt"]);
    await fireEvent.click(within(row("staged", "new.txt")).getByRole("checkbox"));
    expect(ipc.unstage).toHaveBeenCalledWith(1, ["new.txt", "old.txt"]);
  });

  it("stage_all_hidden_on_empty_list", async () => {
    setFiles([wf("a.txt"), wf("b.txt", { origPath: "old.txt" })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "a.txt")).toBeTruthy());
    expect(screen.queryByRole("button", { name: "Unstage all" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Stage all" }));
    expect(ipc.stage).toHaveBeenCalledWith(1, ["a.txt", "b.txt"]);
  });

  it("groups_collapse_over_threshold_keep_toggle", async () => {
    h.settings = {
      stagedPosition: "below",
      fileGroupsCollapseThreshold: 10,
      generator: "none",
      fileGroups: [
        { name: "Unit tests", patterns: [] },
        { name: "Source", patterns: [] },
      ],
    };
    const files = [...Array.from({ length: 11 }, (_, i) => wf(`t${i}_test.rs`)), wf("main.rs", { group: 1 })];
    setFiles(files);
    render(BranchView, { repoId: 1, name: "feat" });
    const header = await screen.findByRole("button", { name: /Unit tests · 11/ });
    expect(header.getAttribute("aria-expanded")).toBe("false");
    expect(row("changes", "t0_test.rs")).toBeNull();
    expect(screen.getByRole("button", { name: /Source · 1/ }).getAttribute("aria-expanded")).toBe("true");
    await fireEvent.click(header);
    expect(row("changes", "t0_test.rs")).toBeTruthy();
    // a refresh keeps the hand-toggled state
    setFiles(files);
    setSnap(data());
    fire();
    await waitFor(() => expect(ipc.getWorktreeFiles).toHaveBeenCalledTimes(2));
    await Promise.resolve();
    expect(screen.getByRole("button", { name: /Unit tests · 11/ }).getAttribute("aria-expanded")).toBe("true");
    // a branch change resets it
    openBranch(1, "a");
    openBranch(1, "feat");
    await waitFor(() =>
      expect(screen.getByRole("button", { name: /Unit tests · 11/ }).getAttribute("aria-expanded")).toBe("false"),
    );
  });

  it("staged_position_above", async () => {
    h.settings = { stagedPosition: "above", fileGroupsCollapseThreshold: 10, generator: "none", fileGroups: [] };
    setFiles([wf("p.txt", { indexStatus: "M", worktreeStatus: "M" })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "p.txt")).toBeTruthy());
    const pos = list("staged").compareDocumentPosition(list("changes"));
    expect(pos & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("staged_position_below_default", async () => {
    setFiles([wf("p.txt", { indexStatus: "M", worktreeStatus: "M" })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "p.txt")).toBeTruthy());
    const pos = list("changes").compareDocumentPosition(list("staged"));
    expect(pos & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("selection_follows_staged_file", async () => {
    setFiles([wf("a.txt"), wf("u.txt", { indexStatus: "?", worktreeStatus: "?", status: "untracked" })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "a.txt")?.getAttribute("aria-selected")).toBe("true"));
    expect(ipc.getFileDiff).toHaveBeenLastCalledWith(1, "a.txt", null, "unstaged", false);
    await fireEvent.click(row("changes", "u.txt"));
    expect(row("changes", "u.txt").getAttribute("aria-selected")).toBe("true");
    expect(ipc.getFileDiff).toHaveBeenLastCalledWith(1, "u.txt", null, "untracked", false);
    // u.txt staged from elsewhere: the selection follows it to Staged
    setFiles([wf("a.txt"), wf("u.txt", { indexStatus: "A", worktreeStatus: "." })]);
    setSnap(data());
    fire();
    await waitFor(() => expect(row("staged", "u.txt")?.getAttribute("aria-selected")).toBe("true"));
    expect(ipc.getFileDiff).toHaveBeenLastCalledWith(1, "u.txt", null, "staged", false);
  });

  it("conflicted_row_no_discard", async () => {
    setSnap(data({ operation: { kind: "merge" } }));
    setFiles([wf("c.txt", { indexStatus: "U", worktreeStatus: "U", conflicted: true, status: "conflicted" })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "c.txt")).toBeTruthy());
    expect(row("changes", "c.txt").querySelector(".st")?.textContent).toBe("C");
    await fireEvent.contextMenu(row("changes", "c.txt"));
    expect(screen.queryByRole("menuitem", { name: "Discard changes…" })).toBeNull();
    await fireEvent.click(within(row("changes", "c.txt")).getByRole("checkbox"));
    expect(ipc.stage).toHaveBeenCalledWith(1, ["c.txt"]);
  });

  it("discard_dialog_confirms_before_call", async () => {
    setFiles([wf("u.txt", { indexStatus: "?", worktreeStatus: "?", status: "untracked" })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "u.txt")).toBeTruthy());
    await fireEvent.contextMenu(row("changes", "u.txt"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Discard changes…" }));
    const dlg = screen.getByRole("dialog");
    expect(dlg.textContent).toContain("u.txt");
    expect(dlg.textContent).toContain("moved to the Trash");
    await fireEvent.click(within(dlg).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.discard).not.toHaveBeenCalled();
    await fireEvent.contextMenu(row("changes", "u.txt"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Discard changes…" }));
    await fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Discard" }));
    expect(ipc.discard).toHaveBeenCalledWith(1, "u.txt", null, "changes");
  });

  it("discard_from_staged_names_whole_file", async () => {
    setFiles([wf("m.txt", { indexStatus: "M", worktreeStatus: "." })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("staged", "m.txt")).toBeTruthy());
    await fireEvent.contextMenu(row("staged", "m.txt"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Discard changes…" }));
    expect(screen.getByRole("dialog").textContent).toContain("staged and unstaged");
    await fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Discard" }));
    expect(ipc.discard).toHaveBeenCalledWith(1, "m.txt", null, "staged");
  });

  it("write_error_shown_inline", async () => {
    setFiles([wf("c.txt")]);
    ipc.stage.mockRejectedValueOnce("index.lock exists");
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "c.txt")).toBeTruthy());
    await fireEvent.click(within(row("changes", "c.txt")).getByRole("checkbox"));
    await waitFor(() => expect(screen.getByTestId("action-error").textContent).toContain("index.lock exists"));
  });

  it("diff_error_has_retry", async () => {
    setFiles([wf("c.txt")]);
    ipc.getFileDiff.mockReset();
    ipc.getFileDiff.mockRejectedValueOnce("boom");
    ipc.getFileDiff.mockReturnValue(new Promise(() => {}));
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(screen.getByTestId("diff-error").textContent).toContain("boom"));
    await fireEvent.click(within(screen.getByTestId("diff-error")).getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(ipc.getFileDiff).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.queryByTestId("diff-error")).toBeNull());
  });

  it("context_menu_clamped_to_viewport", async () => {
    setFiles([wf("c.txt")]);
    const spy = vi
      .spyOn(HTMLElement.prototype, "getBoundingClientRect")
      .mockReturnValue({ width: 200, height: 80, x: 0, y: 0, top: 0, left: 0, right: 200, bottom: 80, toJSON() {} } as DOMRect);
    try {
      render(BranchView, { repoId: 1, name: "feat" });
      await waitFor(() => expect(row("changes", "c.txt")).toBeTruthy());
      await fireEvent.contextMenu(row("changes", "c.txt"), {
        clientX: window.innerWidth - 5,
        clientY: window.innerHeight - 5,
      });
      const menu = screen.getByRole("menu");
      await waitFor(() => {
        expect(menu.style.left).toBe(`${window.innerWidth - 200 - 8}px`);
        expect(menu.style.top).toBe(`${window.innerHeight - 80 - 8}px`);
      });
    } finally {
      spy.mockRestore();
    }
  });

  it("default_selection_in_expanded_group", async () => {
    h.settings = {
      stagedPosition: "below",
      fileGroupsCollapseThreshold: 2,
      generator: "none",
      fileGroups: [
        { name: "Tests", patterns: [] },
        { name: "Source", patterns: [] },
      ],
    };
    setFiles([...Array.from({ length: 3 }, (_, i) => wf(`t${i}.test.ts`)), wf("main.rs", { group: 1 })]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(ipc.getFileDiff).toHaveBeenCalled());
    expect(ipc.getFileDiff.mock.calls[0][1]).toBe("main.rs");
  });
});

describe("ChangesTab resizable split", () => {
  beforeAll(() => {
    // jsdom has no PointerEvent; MouseEvent carries clientX.
    if (!("PointerEvent" in globalThis)) {
      (globalThis as any).PointerEvent = class extends MouseEvent {
        pointerId: number;
        constructor(type: string, init: any = {}) {
          super(type, init);
          this.pointerId = init.pointerId ?? 1;
        }
      };
    }
  });
  afterEach(() => {
    changesListWidth.value = 340;
    historyListWidth.value = 300;
  });

  const body = () => screen.getByTestId("changes-body") as HTMLElement;
  const handle = () => screen.getByRole("separator", { name: "Resize file list" });
  async function mountChanges() {
    setFiles([wf("a.txt")]);
    render(BranchView, { repoId: 1, name: "feat" });
    await waitFor(() => expect(row("changes", "a.txt")).toBeTruthy());
  }

  it("changes_list_default_340", async () => {
    await mountChanges();
    expect(body().style.gridTemplateColumns).toBe("340px 1fr");
  });

  it("changes_drag_resizes_list", async () => {
    await mountChanges();
    await fireEvent.pointerDown(handle(), { clientX: 340, pointerId: 1 });
    await fireEvent.pointerMove(handle(), { clientX: 500, pointerId: 1 });
    expect(body().style.gridTemplateColumns).toBe("500px 1fr");
    await fireEvent.pointerUp(handle(), { clientX: 500, pointerId: 1 });
    expect(changesListWidth.value).toBe(500);
    expect(historyListWidth.value).toBe(300);
  });

  it("changes_drag_clamps_min_270", async () => {
    await mountChanges();
    await fireEvent.pointerDown(handle(), { clientX: 340, pointerId: 1 });
    await fireEvent.pointerMove(handle(), { clientX: 0, pointerId: 1 });
    expect(body().style.gridTemplateColumns).toBe("270px 1fr");
  });

  it("changes_dblclick_resets_to_340", async () => {
    changesListWidth.value = 520;
    await mountChanges();
    expect(body().style.gridTemplateColumns).toBe("520px 1fr");
    await fireEvent.dblClick(handle());
    expect(body().style.gridTemplateColumns).toBe("340px 1fr");
  });
});
