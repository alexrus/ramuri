// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  snaps: {} as Record<number, any>,
  subs: new Set<() => void>(),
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
  getRemoteNames: vi.fn(),
  getOperationInfo: vi.fn(),
  getConflictFile: vi.fn(),
  continueRebase: vi.fn(),
  abortOperation: vi.fn(),
  openInEditor: vi.fn(),
  fetchRepo: vi.fn(),
  pullBranch: vi.fn(),
  pushBranch: vi.fn(),
  mergeIntoActive: vi.fn(),
}));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: (id: number) => h.snaps[id] },
  onSnapshotsChanged: (fn: () => void) => {
    h.subs.add(fn);
    return () => h.subs.delete(fn);
  },
}));
const openSettings = vi.hoisted(() => vi.fn(async (_s?: string) => true));
vi.mock("../stores/selection.svelte", () => ({
  openSettings: (s?: string) => openSettings(s),
  selection: { repos: [{ id: 1, name: "repo" }] },
}));
vi.mock("../stores/settings.svelte", () => ({
  settings: {
    get value() {
      return null;
    },
  },
  onSettingsChanged: () => () => {},
}));
vi.mock("../stores/repoStates.svelte", () => ({ repoStates: { get: () => undefined } }));

import BranchPanel from "../remote/BranchPanel.svelte";

const data = (kind: string, over: any = {}): any => ({
  head: { kind: "branch", name: "main" },
  operation: { kind },
  base: null,
  localBranches: [{ name: "main", tipSha: "a1", upstream: null }],
  remoteBranches: [],
  worktree: { changedPaths: 2 },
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
const cf = (path: string) =>
  wf(path, { indexStatus: "U", worktreeStatus: "U", conflicted: true, status: "conflicted" });
const info = (over: any = {}): any => ({
  version: 1,
  kind: { kind: "merge" },
  theirName: "feature",
  branch: null,
  ontoName: null,
  mergeMessage: "Merge branch 'feature'",
  conflicted: 2,
  ...over,
});
let version = 1;
const setSnap = (d: any) => (h.snaps[1] = { repoId: 1, version: ++version, data: d });
const fire = () => h.subs.forEach((f) => f());
const setFiles = (files: any[]) => ipc.getWorktreeFiles.mockResolvedValue({ version: ++version, files });
const OK = { exitCode: 0, stdout: "", stderr: "", cancelled: false, timedOut: false };

beforeEach(() => {
  vi.clearAllMocks();
  h.snaps = {};
  setSnap(data("none"));
  setFiles([wf("a.txt")]);
  ipc.getBranchHistory.mockResolvedValue({ version: 1, groups: [], nextCursor: null });
  ipc.getFileDiff.mockReturnValue(new Promise(() => {}));
  ipc.detectGenerators.mockResolvedValue({ claude: null, codex: null });
  ipc.on.mockResolvedValue(() => {});
  ipc.getRemoteNames.mockResolvedValue([]);
  ipc.getOperationInfo.mockResolvedValue(info());
  ipc.getConflictFile.mockReturnValue(new Promise(() => {}));
  ipc.commit.mockResolvedValue(OK);
  ipc.continueRebase.mockResolvedValue(undefined);
  ipc.abortOperation.mockResolvedValue(undefined);
  ipc.openInEditor.mockResolvedValue(undefined);
});
afterEach(cleanup);

const mount = () => render(BranchPanel, { repoId: 1, name: "main" });

describe("conflict state", () => {
  it("merge_banner_shown_in_changes_tab", async () => {
    setSnap(data("merge"));
    setFiles([cf("c.txt"), cf("d.txt")]);
    mount();
    expect(await screen.findByText("Merging feature into main · 2 conflicted files")).toBeTruthy();
  });

  it("commit_merge_prefilled_and_disabled_until_no_conflicts", async () => {
    setSnap(data("merge"));
    setFiles([cf("c.txt"), cf("d.txt")]);
    mount();
    const btn = (await screen.findByRole("button", { name: "Resolve 2 conflicts to commit" })) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
    expect((screen.getByLabelText("Commit message") as HTMLTextAreaElement).value).toBe("Merge branch 'feature'");
    ipc.getOperationInfo.mockResolvedValue(info({ conflicted: 0 }));
    setSnap(data("merge"));
    fire();
    const ok = (await screen.findByRole("button", { name: "Commit merge" })) as HTMLButtonElement;
    expect(ok.disabled).toBe(false);
    await fireEvent.input(screen.getByLabelText("Commit message"), { target: { value: "Merged it" } });
    await fireEvent.click(ok);
    expect(ipc.commit).toHaveBeenCalledWith(1, "Merged it", false);
  });

  it("continue_rebase_disabled_until_no_conflicts", async () => {
    setSnap(data("rebase"));
    ipc.getOperationInfo.mockResolvedValue(
      info({ kind: { kind: "rebase" }, branch: "main", ontoName: "origin/main", conflicted: 1, mergeMessage: null }),
    );
    mount();
    expect(await screen.findByText("Rebasing main onto origin/main · 1 conflicted file")).toBeTruthy();
    const btn = screen.getByRole("button", { name: "Continue rebase" }) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
    ipc.getOperationInfo.mockResolvedValue(
      info({ kind: { kind: "rebase" }, branch: "main", ontoName: "origin/main", conflicted: 0, mergeMessage: null }),
    );
    setSnap(data("rebase"));
    fire();
    await waitFor(() => expect((screen.getByRole("button", { name: "Continue rebase" }) as HTMLButtonElement).disabled).toBe(false));
    await fireEvent.click(screen.getByRole("button", { name: "Continue rebase" }));
    expect(ipc.continueRebase).toHaveBeenCalledWith(1);
  });

  it("abort_requires_confirm", async () => {
    setSnap(data("merge"));
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Abort merge" }));
    expect(screen.getByText("Abort merge? Your conflict resolutions so far are lost.")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(ipc.abortOperation).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Abort merge" }));
    await fireEvent.click(screen.getByRole("button", { name: "Abort" }));
    expect(ipc.abortOperation).toHaveBeenCalledWith(1);
  });

  it("abort_confirm_escape_closes", async () => {
    setSnap(data("merge"));
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Abort merge" }));
    fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(ipc.abortOperation).not.toHaveBeenCalled();
  });

  it("abort_double_click_runs_once", async () => {
    setSnap(data("merge"));
    ipc.abortOperation.mockReturnValue(new Promise(() => {}));
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Abort merge" }));
    const btn = within(screen.getByRole("dialog")).getByRole("button", { name: "Abort" }) as HTMLButtonElement;
    await fireEvent.click(btn);
    await waitFor(() => expect(btn.disabled).toBe(true));
    expect(screen.getByRole("dialog")).toBeTruthy();
    await fireEvent.click(btn);
    expect(ipc.abortOperation).toHaveBeenCalledTimes(1);
  });

  it("abort_success_closes_dialog", async () => {
    setSnap(data("merge"));
    ipc.abortOperation.mockResolvedValue(undefined);
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Abort merge" }));
    await fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Abort" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("abort_failure_shows_one_alert", async () => {
    setSnap(data("merge"));
    ipc.abortOperation.mockRejectedValue({ kind: "other", message: "abort failed", stderr: "", remote: null });
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Abort merge" }));
    await fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Abort" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const alerts = screen.getAllByRole("alert");
    expect(alerts).toHaveLength(1);
    expect(alerts[0].textContent).toBe("abort failed");
  });

  it("cherry_pick_shows_terminal_banner", async () => {
    setSnap(data("cherryPick"));
    ipc.getOperationInfo.mockResolvedValue(info({ kind: { kind: "cherryPick" }, conflicted: 1 }));
    mount();
    expect(await screen.findByText("A cherry-pick is in progress: finish or abort it in a terminal")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Continue rebase" })).toBeNull();
    expect(screen.queryByRole("button", { name: /Commit merge|Resolve/ })).toBeNull();
    expect(screen.getByTestId("commit-btn")).toBeTruthy();
    expect(document.querySelector(".guard")).toBeTruthy();
  });

  it("c_rows_without_operation_no_banner", async () => {
    setFiles([cf("c.txt")]);
    mount();
    await waitFor(() => expect(document.querySelector('[data-path="c.txt"]')).toBeTruthy());
    expect(screen.queryByTestId("conflict-banner")).toBeNull();
    expect(screen.getByTestId("commit-btn")).toBeTruthy();
    expect(ipc.getOperationInfo).not.toHaveBeenCalled();
  });

  it("c_row_has_open_in_editor_no_discard", async () => {
    setSnap(data("merge"));
    setFiles([cf("c.txt")]);
    mount();
    const open = await screen.findByRole("button", { name: "Open in editor" });
    await fireEvent.click(open);
    expect(ipc.openInEditor).toHaveBeenCalledWith(1, "c.txt");
    await fireEvent.contextMenu(document.querySelector('[data-path="c.txt"]') as HTMLElement);
    expect(screen.queryByText("Discard changes…")).toBeNull();
  });

  it("no_editor_opens_settings_tools", async () => {
    setSnap(data("merge"));
    setFiles([cf("c.txt")]);
    ipc.openInEditor.mockRejectedValue("No external editor set");
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Open in editor" }));
    await waitFor(() => expect(openSettings).toHaveBeenCalledWith("tools"));
  });

  it("open_in_editor_error_shown_inline", async () => {
    setSnap(data("merge"));
    setFiles([cf("c.txt")]);
    ipc.openInEditor.mockRejectedValue("Couldn't open Visual Studio Code");
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Open in editor" }));
    expect(await screen.findByText("Couldn't open Visual Studio Code")).toBeTruthy();
    expect(openSettings).not.toHaveBeenCalled();
  });

  it("conflict_diff_tints_regions", async () => {
    setSnap(data("merge"));
    setFiles([cf("c.txt")]);
    const l = (text: string, region: string) => ({ text, region, truncated: false });
    ipc.getConflictFile.mockResolvedValue({
      version: 1,
      tooLarge: false,
      lines: [
        l("before", "common"),
        l("<<<<<<< main", "marker"),
        l("mine", "ours"),
        l("=======", "marker"),
        l("theirs-line", "theirs"),
        l(">>>>>>> feature", "marker"),
      ],
    });
    mount();
    await waitFor(() => expect(document.querySelector('[data-path="c.txt"]')).toBeTruthy());
    await fireEvent.click(document.querySelector('[data-path="c.txt"]') as HTMLElement);
    const mine = await screen.findByText("mine");
    expect(mine.closest(".cl")!.classList.contains("ours")).toBe(true);
    expect(screen.getByText("theirs-line").closest(".cl")!.classList.contains("theirs")).toBe(true);
    expect(screen.getByText("<<<<<<< main").closest(".cl")!.classList.contains("marker")).toBe(true);
    expect(screen.getByText("before").closest(".cl")!.classList.contains("ours")).toBe(false);
    expect(ipc.getConflictFile).toHaveBeenCalledWith(1, "c.txt");
  });

  it("rebase_stop_again_refreshes", async () => {
    setSnap(data("rebase"));
    const rb = (n: number) =>
      info({ kind: { kind: "rebase" }, branch: "main", ontoName: "origin/main", conflicted: n, mergeMessage: null });
    ipc.getOperationInfo.mockResolvedValue(rb(1));
    mount();
    expect(await screen.findByText("Rebasing main onto origin/main · 1 conflicted file")).toBeTruthy();
    const calls = ipc.getOperationInfo.mock.calls.length;
    ipc.getOperationInfo.mockResolvedValue(rb(3));
    setSnap(data("rebase"));
    fire();
    expect(await screen.findByText("Rebasing main onto origin/main · 3 conflicted files")).toBeTruthy();
    expect(ipc.getOperationInfo.mock.calls.length).toBeGreaterThan(calls);
  });

  it("info_failure_keeps_last_info_and_offers_retry", async () => {
    setSnap(data("merge"));
    setFiles([cf("c.txt")]);
    mount();
    expect(await screen.findByText("Merging feature into main · 2 conflicted files")).toBeTruthy();
    ipc.getOperationInfo.mockRejectedValue("boom");
    setSnap(data("merge"));
    fire();
    expect(await screen.findByText("Couldn't read the merge state: boom")).toBeTruthy();
    expect(screen.getByText("Merging feature into main · 2 conflicted files")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Abort merge" })).toBeTruthy();
    ipc.getOperationInfo.mockResolvedValue(info({ conflicted: 1 }));
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("Merging feature into main · 1 conflicted file")).toBeTruthy();
    expect(screen.queryByText(/Couldn't read the merge state/)).toBeNull();
  });

  it("info_failure_without_previous_info_shows_error_and_retry", async () => {
    setSnap(data("merge"));
    ipc.getOperationInfo.mockRejectedValueOnce({ kind: "other", message: "git broke", stderr: "", remote: null });
    mount();
    expect(await screen.findByText("Couldn't read the merge state: git broke")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("Merging feature into main · 2 conflicted files")).toBeTruthy();
  });

  it("info_error_cleared_on_repo_change", async () => {
    setSnap(data("merge"));
    h.snaps[2] = { repoId: 2, version: ++version, data: data("merge") };
    ipc.getOperationInfo.mockRejectedValueOnce({ kind: "other", message: "git broke", stderr: "", remote: null });
    const { rerender } = mount();
    expect(await screen.findByText("Couldn't read the merge state: git broke")).toBeTruthy();
    // Repo 2's info never lands: repo 1's error must not linger.
    ipc.getOperationInfo.mockReturnValue(new Promise(() => {}));
    await rerender({ repoId: 2, name: "main" });
    expect(screen.queryByText("Couldn't read the merge state: git broke")).toBeNull();
  });

  it("continue_rebase_error_shown_inline", async () => {
    setSnap(data("rebase"));
    ipc.getOperationInfo.mockResolvedValue(
      info({ kind: { kind: "rebase" }, branch: "main", ontoName: "origin/main", conflicted: 0, mergeMessage: null }),
    );
    ipc.continueRebase.mockRejectedValue({ kind: "other", message: "rebase failed", stderr: "", remote: null });
    mount();
    const btn = await screen.findByRole("button", { name: "Continue rebase" });
    await waitFor(() => expect((btn as HTMLButtonElement).disabled).toBe(false));
    await fireEvent.click(btn);
    expect(await screen.findByText("rebase failed")).toBeTruthy();
  });

  it("continue_rebase_stopping_again_shows_no_error", async () => {
    setSnap(data("rebase"));
    ipc.getOperationInfo.mockResolvedValue(
      info({ kind: { kind: "rebase" }, branch: "main", ontoName: "origin/main", conflicted: 0, mergeMessage: null }),
    );
    ipc.continueRebase.mockRejectedValue({ kind: "conflicts", message: "Conflicts", stderr: "CONFLICT (content)", remote: null });
    mount();
    const btn = await screen.findByRole("button", { name: "Continue rebase" });
    await waitFor(() => expect((btn as HTMLButtonElement).disabled).toBe(false));
    await fireEvent.click(btn);
    await waitFor(() => expect((btn as HTMLButtonElement).disabled).toBe(false));
    expect(ipc.continueRebase).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Conflicts")).toBeNull();
    expect(screen.queryByText(/CONFLICT/)).toBeNull();
  });

  it("abort_error_shown_inline", async () => {
    setSnap(data("merge"));
    ipc.abortOperation.mockRejectedValue({ kind: "other", message: "abort failed", stderr: "", remote: null });
    mount();
    await fireEvent.click(await screen.findByRole("button", { name: "Abort merge" }));
    await fireEvent.click(screen.getByRole("button", { name: "Abort" }));
    expect(await screen.findByText("abort failed")).toBeTruthy();
  });
});
