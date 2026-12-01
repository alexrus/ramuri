// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  snaps: {} as Record<number, any>,
  subs: new Set<() => void>(),
  settings: null as any,
  settingsSubs: new Set<() => void>(),
  gen: null as null | ((e: any) => void),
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
vi.mock("../stores/selection.svelte", () => ({ selection: { repos: [] } }));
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
import { generate, setAmend } from "../stores/branchView.svelte";

const data = (over: any = {}): any => ({
  head: { kind: "branch", name: "feat" },
  operation: { kind: "none" },
  base: null,
  localBranches: [{ name: "feat", tipSha: "f1", upstream: null }],
  remoteBranches: [],
  worktree: { changedPaths: 1 },
  ...over,
});
const wf = (path: string, over: any = {}): any => ({
  path,
  origPath: null,
  status: "modified",
  indexStatus: "M",
  worktreeStatus: ".",
  conflicted: false,
  stagedLines: { added: 1, removed: 0 },
  unstagedLines: { added: 0, removed: 0 },
  binary: false,
  group: 0,
  ...over,
});
const ok = { exitCode: 0, stdout: "", stderr: "", cancelled: false, timedOut: false };
// Each test uses its own repo id: drafts live for the app run (module state).
let nextRepo = 100;
let repo = 0;
const setup = (over: any = {}, files: any[] = [wf("s.txt")]) => {
  repo = ++nextRepo;
  h.snaps[repo] = { repoId: repo, version: 1, data: data(over) };
  ipc.getWorktreeFiles.mockResolvedValue({ version: 1, files });
  return render(BranchView, { repoId: repo, name: "feat" });
};
const field = () => screen.getByRole("textbox", { name: "Commit message" }) as HTMLTextAreaElement;
const amendBox = () => screen.getByRole("checkbox", { name: "Amend last commit" }) as HTMLInputElement;
const commitBtn = () => screen.getByTestId("commit-btn") as HTMLButtonElement;
const loaded = () => waitFor(() => expect(commitBtn().textContent).toContain("Commit 1 file"));
const genEvent = (jobId: number, phase: any) => h.gen?.({ jobId, repoId: repo, phase });

beforeEach(() => {
  vi.clearAllMocks();
  h.settings = { stagedPosition: "below", fileGroupsCollapseThreshold: 10, generator: "claude", fileGroups: [] };
  ipc.getBranchHistory.mockResolvedValue({ version: 1, groups: [], nextCursor: null });
  ipc.getFileDiff.mockReturnValue(new Promise(() => {}));
  ipc.detectGenerators.mockResolvedValue({ claude: "/usr/local/bin/claude", codex: null });
  ipc.on.mockImplementation(async (_e: string, fn: (e: any) => void) => {
    h.gen = fn;
    return () => {};
  });
  ipc.commit.mockResolvedValue(ok);
  ipc.cancelGeneration.mockResolvedValue(undefined);
});
afterEach(cleanup);

describe("CommitArea", () => {
  it("commit_disabled_nothing_staged_unless_amend", async () => {
    setup({}, [wf("w.txt", { indexStatus: ".", worktreeStatus: "M" })]);
    await waitFor(() => expect(commitBtn().textContent).toContain("Nothing staged"));
    await fireEvent.input(field(), { target: { value: "msg" } });
    expect(commitBtn().disabled).toBe(true);
    expect((await screen.findByRole("button", { name: "Generate" }) as HTMLButtonElement).disabled).toBe(true);
    ipc.getCommit.mockResolvedValue({ subject: "s", body: "" });
    await fireEvent.click(amendBox());
    expect(commitBtn().disabled).toBe(false);
  });

  it("commit_disabled_empty_message", async () => {
    setup();
    await loaded();
    expect(commitBtn().disabled).toBe(true);
    await fireEvent.input(field(), { target: { value: "fix: x" } });
    expect(commitBtn().disabled).toBe(false);
  });

  it("amend_disabled_when_head_pushed", async () => {
    setup({
      localBranches: [{ name: "feat", tipSha: "f1", upstream: { refName: "refs/remotes/origin/feat", ahead: 0, behind: 0 } }],
    });
    await loaded();
    expect(amendBox().disabled).toBe(true);
    expect(amendBox().closest("label")?.getAttribute("title")).toBe("Last commit is pushed");
  });

  it("amend_disabled_on_unborn", async () => {
    setup({ head: { kind: "unborn", name: "feat" } });
    await loaded();
    expect(amendBox().disabled).toBe(true);
  });

  it("amend_fills_and_restores_message", async () => {
    setup();
    await loaded();
    ipc.getCommit.mockResolvedValue({ subject: "feat: head", body: "line 1\nline 2" });
    await fireEvent.click(amendBox());
    await waitFor(() => expect(field().value).toBe("feat: head\n\nline 1\nline 2"));
    // HEAD's sha from the snapshot: the core only takes hex ids
    expect(ipc.getCommit).toHaveBeenCalledWith(repo, "f1");
    await fireEvent.click(amendBox());
    expect(field().value).toBe("");
    // a non-empty field is kept as is
    await fireEvent.input(field(), { target: { value: "mine" } });
    ipc.getCommit.mockClear();
    await fireEvent.click(amendBox());
    expect(field().value).toBe("mine");
    expect(ipc.getCommit).not.toHaveBeenCalled();
    await fireEvent.input(field(), { target: { value: "edited" } });
    await fireEvent.click(amendBox());
    expect(field().value).toBe("mine");
  });

  it("amend_detached_uses_head_sha", async () => {
    repo = ++nextRepo;
    h.snaps[repo] = { repoId: repo, version: 1, data: data({ head: { kind: "detached", sha: "d3adbeef" } }) };
    ipc.getWorktreeFiles.mockResolvedValue({ version: 1, files: [wf("s.txt")] });
    render(BranchView, { repoId: repo, name: "HEAD" });
    await loaded();
    ipc.getCommit.mockResolvedValue({ subject: "detached head", body: "" });
    await fireEvent.click(amendBox());
    await waitFor(() => expect(field().value).toBe("detached head"));
    expect(ipc.getCommit).toHaveBeenCalledWith(repo, "d3adbeef");
  });

  it("merge_guard_disables_commit_amend_generate", async () => {
    setup({ operation: { kind: "merge" } });
    await loaded();
    await fireEvent.input(field(), { target: { value: "msg" } });
    expect(screen.getByText("Merge in progress: finish or abort it in a terminal")).toBeTruthy();
    expect(commitBtn().disabled).toBe(true);
    expect(amendBox().disabled).toBe(true);
    expect((await screen.findByRole("button", { name: "Generate" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("draft_kept_per_repo", async () => {
    const view = setup();
    await loaded();
    const first = repo;
    await fireEvent.input(field(), { target: { value: "draft one" } });
    const second = ++nextRepo;
    h.snaps[second] = { repoId: second, version: 1, data: data() };
    await view.rerender({ repoId: second, name: "feat" });
    await waitFor(() => expect(field().value).toBe(""));
    await view.rerender({ repoId: first, name: "feat" });
    await waitFor(() => expect(field().value).toBe("draft one"));
  });

  it("generate_replaces_field_on_finished", async () => {
    setup();
    await loaded();
    await fireEvent.input(field(), { target: { value: "old" } });
    ipc.generateCommitMessage.mockResolvedValue(7);
    const gen = await screen.findByRole("button", { name: "Generate" });
    expect(gen.querySelector("svg")).toBeTruthy();
    expect(commitBtn().querySelector("svg")).toBeTruthy();
    await fireEvent.click(gen);
    await waitFor(() => expect(ipc.generateCommitMessage).toHaveBeenCalledWith(repo, false));
    await waitFor(() => expect(field().readOnly).toBe(true));
    expect(screen.getByText(/Generating with Claude CLI from 1 staged file/)).toBeTruthy();
    genEvent(7, { kind: "started" });
    genEvent(7, { kind: "finished", message: "feat: generated" });
    await waitFor(() => expect(field().value).toBe("feat: generated"));
    expect(field().readOnly).toBe(false);
  });

  it("generate_event_before_job_id_is_applied", async () => {
    setup();
    await loaded();
    ipc.generateCommitMessage.mockImplementation(async () => {
      genEvent(8, { kind: "failed", failKind: "notFound", stderr: "" });
      return 8;
    });
    await fireEvent.click(await screen.findByRole("button", { name: "Generate" }));
    await waitFor(() => expect(screen.getByText(/`claude` was not found on your PATH/)).toBeTruthy());
  });

  it("generate_failure_restores_field", async () => {
    setup();
    await loaded();
    await fireEvent.input(field(), { target: { value: "before" } });
    ipc.generateCommitMessage.mockResolvedValue(9);
    await fireEvent.click(await screen.findByRole("button", { name: "Generate" }));
    await waitFor(() => expect(field().readOnly).toBe(true));
    genEvent(9, { kind: "failed", failKind: "exit", stderr: "not logged in" });
    await waitFor(() => expect(screen.getByText(/Run `claude` once in a terminal to log in/)).toBeTruthy());
    expect(field().value).toBe("before");
    expect(field().readOnly).toBe(false);
    ipc.generateCommitMessage.mockResolvedValue(10);
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(ipc.generateCommitMessage).toHaveBeenCalledTimes(2));
    genEvent(10, { kind: "finished", message: "ok" });
    await waitFor(() => expect(field().value).toBe("ok"));
  });

  it("generate_cancel_no_error", async () => {
    setup();
    await loaded();
    await fireEvent.input(field(), { target: { value: "keep" } });
    ipc.generateCommitMessage.mockResolvedValue(11);
    await fireEvent.click(await screen.findByRole("button", { name: "Generate" }));
    await waitFor(() => expect(field().readOnly).toBe(true));
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(ipc.cancelGeneration).toHaveBeenCalledWith(11);
    genEvent(11, { kind: "failed", failKind: "cancelled", stderr: "" });
    await waitFor(() => expect(field().readOnly).toBe(false));
    expect(field().value).toBe("keep");
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  });

  it("amend_locked_while_generating", async () => {
    setup();
    await loaded();
    ipc.getCommit.mockResolvedValue({ subject: "feat: head", body: "" });
    ipc.generateCommitMessage.mockResolvedValue(12);
    await fireEvent.click(await screen.findByRole("button", { name: "Generate" }));
    await waitFor(() => expect(field().readOnly).toBe(true));
    expect(amendBox().disabled).toBe(true);
    await setAmend(true);
    expect(ipc.getCommit).not.toHaveBeenCalled();
    expect(amendBox().checked).toBe(false);
    genEvent(12, { kind: "finished", message: "feat: generated" });
    await waitFor(() => expect(field().value).toBe("feat: generated"));
    expect(amendBox().checked).toBe(false);
    expect(amendBox().disabled).toBe(false);
  });

  it("retry_respects_merge_guard", async () => {
    setup();
    await loaded();
    ipc.generateCommitMessage.mockResolvedValue(13);
    await fireEvent.click(await screen.findByRole("button", { name: "Generate" }));
    await waitFor(() => expect(field().readOnly).toBe(true));
    genEvent(13, { kind: "failed", failKind: "exit", stderr: "" });
    await screen.findByRole("button", { name: "Retry" });
    ipc.generateCommitMessage.mockClear();
    // a merge starts: the panel reopens on the new snapshot
    cleanup();
    h.snaps[repo] = { repoId: repo, version: 2, data: data({ operation: { kind: "merge" } }) };
    render(BranchView, { repoId: repo, name: "feat" });
    await loaded();
    expect(screen.getByText(/Run `claude` once in a terminal to log in/)).toBeTruthy();
    const retry = screen.queryByRole("button", { name: "Retry" }) as HTMLButtonElement | null;
    if (retry) {
      expect(retry.disabled).toBe(true);
      await fireEvent.click(retry);
    }
    await generate();
    expect(ipc.generateCommitMessage).not.toHaveBeenCalled();
  });

  it("generate_refuses_nothing_staged_without_amend", async () => {
    setup({}, [wf("w.txt", { indexStatus: ".", worktreeStatus: "M" })]);
    await waitFor(() => expect(commitBtn().textContent).toContain("Nothing staged"));
    await generate();
    expect(ipc.generateCommitMessage).not.toHaveBeenCalled();
  });

  it("generate_hidden_when_none_or_missing", async () => {
    h.settings = { ...h.settings, generator: "none" };
    setup();
    await loaded();
    await Promise.resolve();
    expect(screen.queryByRole("button", { name: "Generate" })).toBeNull();
    cleanup();
    h.settings = { ...h.settings, generator: "codex" };
    setup();
    await loaded();
    await waitFor(() => expect(ipc.detectGenerators).toHaveBeenCalled());
    await Promise.resolve();
    expect(screen.queryByRole("button", { name: "Generate" })).toBeNull();
  });

  it("commit_error_keeps_message", async () => {
    setup();
    await loaded();
    await fireEvent.input(field(), { target: { value: "wip" } });
    ipc.commit.mockResolvedValue({ ...ok, exitCode: 1, stderr: "pre-commit hook failed" });
    await fireEvent.click(commitBtn());
    await waitFor(() => expect(screen.getByTestId("commit-error").textContent).toContain("pre-commit hook failed"));
    expect(ipc.commit).toHaveBeenCalledWith(repo, "wip", false);
    expect(field().value).toBe("wip");
  });

  it("commit_error_kept_per_repo", async () => {
    const view = setup();
    await loaded();
    const first = repo;
    await fireEvent.input(field(), { target: { value: "wip" } });
    let finish!: (r: any) => void;
    ipc.commit.mockReturnValueOnce(new Promise((r) => (finish = r)));
    await fireEvent.click(commitBtn());
    expect(commitBtn().disabled).toBe(true);
    // switch to another repo while the commit (and its hooks) run
    const second = ++nextRepo;
    h.snaps[second] = { repoId: second, version: 1, data: data() };
    await view.rerender({ repoId: second, name: "feat" });
    await loaded();
    await fireEvent.input(field(), { target: { value: "other" } });
    expect(commitBtn().disabled).toBe(false);
    finish({ ...ok, exitCode: 1, stderr: "lint hook failed" });
    await Promise.resolve();
    await Promise.resolve();
    expect(screen.queryByTestId("commit-error")).toBeNull();
    expect(commitBtn().disabled).toBe(false);
    await view.rerender({ repoId: first, name: "feat" });
    await waitFor(() => expect(screen.getByTestId("commit-error").textContent).toContain("lint hook failed"));
    expect(field().value).toBe("wip");
  });

  it("commit_success_keeps_text_typed_meanwhile", async () => {
    setup();
    await loaded();
    await fireEvent.input(field(), { target: { value: "first" } });
    let finish!: (r: any) => void;
    ipc.commit.mockReturnValueOnce(new Promise((r) => (finish = r)));
    await fireEvent.click(commitBtn());
    await fireEvent.input(field(), { target: { value: "next one" } });
    finish(ok);
    await waitFor(() => expect(ipc.commit).toHaveBeenCalledTimes(1));
    await Promise.resolve();
    await Promise.resolve();
    expect(field().value).toBe("next one");
  });

  it("amend_forced_off_restores_previous_text", async () => {
    setup();
    await loaded();
    await fireEvent.input(field(), { target: { value: "" } });
    ipc.getCommit.mockResolvedValue({ subject: "feat: head", body: "" });
    await fireEvent.click(amendBox());
    await waitFor(() => expect(field().value).toBe("feat: head"));
    // HEAD lands in its upstream: Amend is no longer allowed
    h.snaps[repo] = {
      repoId: repo,
      version: 2,
      data: data({
        localBranches: [
          { name: "feat", tipSha: "f1", upstream: { refName: "refs/remotes/origin/feat", ahead: 0, behind: 0 } },
        ],
      }),
    };
    h.subs.forEach((f) => f());
    await waitFor(() => expect(field().value).toBe(""));
    expect(amendBox().checked).toBe(false);
    // the upstream moves on again: Amend stays off, the field untouched
    h.snaps[repo] = { repoId: repo, version: 3, data: data() };
    h.subs.forEach((f) => f());
    await Promise.resolve();
    expect(amendBox().checked).toBe(false);
    expect(field().value).toBe("");
  });

  it("commit_success_resets", async () => {
    setup();
    await loaded();
    ipc.getCommit.mockResolvedValue({ subject: "s", body: "" });
    await fireEvent.input(field(), { target: { value: "reword" } });
    await fireEvent.click(amendBox());
    await fireEvent.click(commitBtn());
    expect(ipc.commit).toHaveBeenCalledWith(repo, "reword", true);
    await waitFor(() => expect(field().value).toBe(""));
    expect(amendBox().checked).toBe(false);
    expect(screen.queryByTestId("commit-error")).toBeNull();
  });

  it("cancel_error_surfaced", async () => {
    setup();
    await loaded();
    ipc.generateCommitMessage.mockResolvedValue(12);
    ipc.cancelGeneration.mockRejectedValueOnce("cancel failed");
    await fireEvent.click(await screen.findByRole("button", { name: "Generate" }));
    await waitFor(() => expect(field().readOnly).toBe(true));
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.getByTestId("action-error").textContent).toContain("cancel failed"));
  });

  it("detection_error_surfaced", async () => {
    ipc.detectGenerators.mockRejectedValue("detect failed");
    setup();
    await waitFor(() => expect(screen.getByTestId("action-error").textContent).toContain("detect failed"));
  });

  it("commit_label_amend_with_nothing_staged", async () => {
    setup({}, []);
    await waitFor(() => expect(commitBtn().textContent).toContain("Nothing staged"));
    await fireEvent.click(amendBox());
    await waitFor(() => expect(commitBtn().textContent).toBe("Amend last commit"));
  });
});
