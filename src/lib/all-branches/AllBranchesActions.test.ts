// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { tick } from "svelte";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

const ipc = vi.hoisted(() => ({
  getBranchDetails: vi.fn(),
  getBranchPrs: vi.fn(),
  setSelection: vi.fn(async () => {}),
  openGithubUrl: vi.fn(async () => {}),
  switchBranch: vi.fn(),
  checkoutRemoteBranch: vi.fn(),
  getWorktreeFiles: vi.fn(),
  addWorktree: vi.fn(),
  getDeleteImpact: vi.fn(),
  pullBranch: vi.fn(),
}));
vi.mock("../ipc", async (orig) => ({ ...(await orig<object>()), ...ipc }));
const subs = vi.hoisted(() => new Set<() => void>());
vi.mock("../stores/snapshots.svelte", async (orig) => ({
  ...(await orig<object>()),
  onSnapshotsChanged: (fn: () => void) => {
    subs.add(fn);
    return () => subs.delete(fn);
  },
}));

import { snapshots } from "../stores/snapshots.svelte";
import { githubStatuses } from "../stores/github.svelte";
import { selection, openAllBranches, closeAllBranches, select } from "../stores/selection.svelte";
import { remoteOps } from "../remote/remoteOps.svelte";
import AllBranchesModal from "./AllBranchesModal.svelte";

const NOW = Date.now();
const local = (name: string, i = 0, extra: object = {}) => ({
  name,
  tipSha: `sha-${name}`,
  tipTime: new Date(NOW - (i + 1) * 3_600_000).toISOString(),
  isHead: false,
  upstream: null,
  mergedIntoBase: false,
  checkedOutIn: null,
  ...extra,
});
const remote = (r: string, name: string, i = 0) => ({
  remote: r,
  name,
  tipSha: `sha-${r}-${name}`,
  tipTime: new Date(NOW - (i + 1) * 3_600_000).toISOString(),
  hasLocal: false,
});

function setSnap(over: { locals?: object[]; remotes?: object[]; head?: string; operation?: object; changed?: number }) {
  snapshots.map.set(1, {
    repoId: 1,
    version: 1,
    status: { kind: "fresh" },
    scanning: false,
    scannedAt: null,
    data: {
      head: { kind: "branch", name: over.head ?? "feat" },
      operation: over.operation ?? { kind: "none" },
      base: { name: "main", source: "auto" },
      localBranches: over.locals ?? [local("main", 2), local("feat", 1, { isHead: true }), local("topic", 0)],
      remoteBranches: over.remotes ?? [],
      worktree: { changedPaths: over.changed ?? 0 },
      stashCount: 0,
      linkedWorktrees: [],
    },
  } as never);
}
const emit = () => subs.forEach((f) => f());

beforeEach(async () => {
  vi.clearAllMocks();
  subs.clear();
  ipc.getBranchPrs.mockResolvedValue({});
  ipc.getBranchDetails.mockResolvedValue({ version: 1, commits: {} });
  ipc.switchBranch.mockResolvedValue(undefined);
  ipc.checkoutRemoteBranch.mockResolvedValue(undefined);
  ipc.getWorktreeFiles.mockResolvedValue({ version: 1, files: [{ path: "a.txt", status: "modified" }] });
  delete githubStatuses[1];
  setSnap({});
  await select({ kind: "none" });
  await openAllBranches(1);
});
afterEach(() => cleanup());

function fireCancel(dialog: HTMLElement) {
  const ev = new Event("cancel", { cancelable: true });
  fireEvent(dialog, ev);
  return ev;
}

const row = (c: HTMLElement, key: string) => c.querySelector(`[data-row-key="${key}"]`) as HTMLElement;
const inRow = (c: HTMLElement, key: string, name: string) =>
  [...row(c, key).querySelectorAll("button")].find((b) => b.textContent?.trim() === name) as HTMLButtonElement | undefined;

describe("AllBranchesModal actions", () => {
  it("current_row_shows_disabled_current", () => {
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const cur = inRow(container, "l:feat", "Current")!;
    expect(cur.disabled).toBe(true);
    expect(inRow(container, "l:feat", "Switch")).toBeUndefined();
    expect(inRow(container, "l:feat", "Delete")).toBeUndefined();
  });

  it("worktree_branch_is_tagged_and_guarded", async () => {
    setSnap({ locals: [local("main", 2), local("feat", 1, { isHead: true }), local("topic", 0, { checkedOutIn: "/w/topic-tree" })] });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    expect(row(container, "l:topic").textContent).toContain("worktree");
    expect(row(container, "l:feat").textContent).not.toContain("worktree");
    for (const name of ["Switch", "Delete"]) {
      const b = inRow(container, "l:topic", name)!;
      expect(b.disabled).toBe(true);
      expect(b.title).toBe("Checked out in worktree topic-tree");
    }
    await fireEvent.dblClick(row(container, "l:topic"));
    expect(ipc.switchBranch).not.toHaveBeenCalled();
  });

  it("delete_hidden_on_base", () => {
    const { container } = render(AllBranchesModal, { repoId: 1 });
    expect(inRow(container, "l:main", "Switch")).toBeTruthy();
    expect(inRow(container, "l:main", "Delete")).toBeUndefined();
    expect(inRow(container, "l:topic", "Delete")).toBeTruthy();
  });

  it("checkout_tooltip_shows_command", () => {
    setSnap({ remotes: [remote("upstream", "main"), remote("upstream", "fresh", 1)] });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    expect(inRow(container, "r:upstream/main", "Checkout")!.title).toBe("git switch -c upstream-main --track upstream/main");
    expect(inRow(container, "r:upstream/fresh", "Checkout")!.title).toBe("git switch --track upstream/fresh");
  });

  it("dirty_tree_checkout_opens_switch_dialog", async () => {
    setSnap({ remotes: [remote("upstream", "main")], changed: 2 });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.click(inRow(container, "r:upstream/main", "Checkout")!);
    const dlg = await screen.findByRole("dialog", { name: "Check out upstream/main as upstream-main" });
    expect(ipc.checkoutRemoteBranch).not.toHaveBeenCalled();
    expect(within(dlg).getByRole("button", { name: "Checkout" })).toBeTruthy();
  });

  it("switch_dialog_busy_while_switch_pending", async () => {
    let resolve!: () => void;
    ipc.switchBranch.mockReturnValue(new Promise<void>((r) => (resolve = r)));
    setSnap({ changed: 2 });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.click(inRow(container, "l:topic", "Switch")!);
    await waitFor(() => expect(screen.getAllByRole("dialog")).toHaveLength(2));
    const dlg = screen.getAllByRole("dialog")[1];
    const confirm = within(dlg).getByRole("button", { name: "Switch" }) as HTMLButtonElement;
    await fireEvent.click(confirm);
    await waitFor(() => expect(confirm.disabled).toBe(true));
    expect((within(dlg).getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(confirm);
    expect(ipc.switchBranch).toHaveBeenCalledTimes(1);
    resolve();
    await waitFor(() => expect(screen.getAllByRole("dialog")).toHaveLength(1));
  });

  it("double_click_runs_primary_action", async () => {
    setSnap({ remotes: [remote("upstream", "main")] });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.dblClick(row(container, "l:feat"));
    expect(ipc.switchBranch).not.toHaveBeenCalled();
    await fireEvent.dblClick(row(container, "l:topic"));
    expect(ipc.switchBranch).toHaveBeenCalledWith(1, "topic", "plain");
    await fireEvent.dblClick(row(container, "r:upstream/main"));
    expect(ipc.checkoutRemoteBranch).toHaveBeenCalledWith(1, "upstream", "main", "upstream-main", "plain");
  });

  it("success_selects_new_branch_after_snapshot", async () => {
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.click(inRow(container, "l:topic", "Switch")!);
    await waitFor(() => expect(ipc.switchBranch).toHaveBeenCalledWith(1, "topic", "plain"));
    await new Promise((r) => setTimeout(r, 20));
    expect(selection.value.kind).toBe("allBranches");
    setSnap({
      head: "topic",
      locals: [local("main", 2), local("feat", 1), local("topic", 0, { isHead: true })],
    });
    emit();
    await waitFor(() => expect(selection.value).toEqual({ kind: "branch", repoId: 1, name: "topic" }));
  });

  it("failure_keeps_modal_open_with_inline_error", async () => {
    ipc.switchBranch.mockRejectedValue({ kind: "git", stderr: "boom", stashed: null });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.click(inRow(container, "l:topic", "Switch")!);
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("boom");
    expect(selection.value.kind).toBe("allBranches");
    expect(screen.getByRole("dialog", { name: "All branches" })).toBeTruthy();
  });

  it("remote_menu_has_three_items", async () => {
    githubStatuses[1] = { state: { kind: "ok" }, branches: {} } as never;
    ipc.getBranchPrs.mockResolvedValue({
      "upstream/main": { number: 9, url: "https://gh/9", state: { kind: "open" }, isDraft: false },
    });
    setSnap({ remotes: [remote("upstream", "main")] });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await waitFor(() => expect(row(container, "r:upstream/main").textContent).toContain("#9"));
    await fireEvent.contextMenu(row(container, "r:upstream/main"));
    const items = screen.getAllByRole("menuitem").map((i) => i.textContent?.trim());
    expect(items).toEqual(["Checkout", "Open PR #9 on GitHub", "Copy name"]);
  });

  it("remote_menu_offers_worktree_without_local_branch", async () => {
    ipc.addWorktree.mockReturnValue(new Promise(() => {}));
    setSnap({ remotes: [remote("upstream", "fresh")] });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.contextMenu(row(container, "r:upstream/fresh"));
    const items = screen.getAllByRole("menuitem").map((i) => i.textContent?.trim());
    expect(items).toEqual(["Checkout", "Check out in new worktree", "Copy name"]);
    await fireEvent.click(screen.getByRole("menuitem", { name: "Check out in new worktree" }));
    await waitFor(() => expect(ipc.addWorktree).toHaveBeenCalledWith(1, { kind: "remote", remote: "upstream", name: "fresh" }));
    expect(selection.value.kind).not.toBe("allBranches");
  });

  it("remote_menu_hides_worktree_with_local_branch", async () => {
    setSnap({ remotes: [remote("upstream", "topic")] });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.contextMenu(row(container, "r:upstream/topic"));
    const items = screen.getAllByRole("menuitem").map((i) => i.textContent?.trim());
    expect(items).not.toContain("Check out in new worktree");
  });

  it("local_menu_checkout_worktree_creates_existing", async () => {
    ipc.addWorktree.mockReturnValue(new Promise(() => {}));
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.contextMenu(row(container, "l:topic"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Check out in new worktree" }));
    await waitFor(() => expect(ipc.addWorktree).toHaveBeenCalledWith(1, { kind: "existing", name: "topic" }));
  });

  it("actions_disabled_during_rebase", () => {
    setSnap({ operation: { kind: "rebase" }, remotes: [remote("upstream", "fresh")] });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    expect(inRow(container, "l:topic", "Switch")!.disabled).toBe(true);
    expect(inRow(container, "r:upstream/fresh", "Checkout")!.disabled).toBe(true);
  });

  it("escape_with_menu_open_closes_menu_only", async () => {
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const modal = screen.getByRole("dialog", { name: "All branches" });
    await fireEvent.contextMenu(row(container, "l:topic"));
    expect(screen.getByRole("menu")).toBeTruthy();
    const first = fireCancel(modal);
    expect(first.defaultPrevented).toBe(true);
    await tick();
    expect(selection.value.kind).toBe("allBranches");
    // The menu prevents the key so the browser does not also fire the dialog's cancel.
    expect(await fireEvent.keyDown(window, { key: "Escape" })).toBe(false);
    expect(screen.queryByRole("menu")).toBeNull();
    expect(selection.value.kind).toBe("allBranches");
    fireCancel(modal);
    await waitFor(() => expect(selection.value.kind).not.toBe("allBranches"));
  });

  it("menu_renders_inside_dialog", async () => {
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.contextMenu(row(container, "l:topic"));
    const modal = screen.getByRole("dialog", { name: "All branches" });
    expect(modal.contains(screen.getByRole("menu"))).toBe(true);
  });

  it("rename_dialog_nested_escape", async () => {
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.contextMenu(row(container, "l:topic"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
    const rename = await screen.findByRole("dialog", { name: "Rename branch topic" });
    fireCancel(rename);
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Rename branch topic" })).toBeNull());
    await tick();
    expect(selection.value.kind).toBe("allBranches");
    expect(screen.getByRole("dialog", { name: "All branches" })).toBeTruthy();
  });

  it("delete_dialog_nested_escape", async () => {
    ipc.getDeleteImpact.mockResolvedValue({ version: 1, lostCommits: 0, mergedIntoBase: false, originExists: false });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.click(inRow(container, "l:topic", "Delete")!);
    const del = await screen.findByRole("dialog", { name: "Delete branch topic?" });
    const ev = fireCancel(del);
    expect(ev.defaultPrevented).toBe(true);
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Delete branch topic?" })).toBeNull());
    await tick();
    expect(selection.value.kind).toBe("allBranches");
    expect(screen.getByRole("dialog", { name: "All branches" })).toBeTruthy();
  });

  it("local_menu_uses_branch_items", async () => {
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.contextMenu(row(container, "l:topic"));
    const items = screen.getAllByRole("menuitem").map((i) => i.textContent?.trim());
    expect(items).toContain("Switch");
    expect(items).toContain("New branch from this…");
    expect(items).toContain("Delete…");
  });

  const behindTopic = () =>
    setSnap({
      locals: [
        local("main", 2),
        local("feat", 1, { isHead: true }),
        local("topic", 0, { upstream: { refName: "refs/remotes/origin/topic", ahead: 0, behind: 2 }, upstreamConfigured: true }),
      ],
    });

  it("modal_pull_error_shows_in_modal_not_card", async () => {
    ipc.pullBranch.mockRejectedValue({ kind: "network", message: "Can't reach origin", stderr: "x", remote: "origin" });
    behindTopic();
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.contextMenu(row(container, "l:topic"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Pull" }));
    const modal = screen.getByRole("dialog", { name: "All branches" });
    await waitFor(() => expect(within(modal).getByRole("alert").textContent).toContain("Can't reach origin"));
    expect(remoteOps.error("card:1", 1)).toBeNull();
    expect(remoteOps.error("allBranches:1", 1)).not.toBeNull();
  });

  it("modal_errors_cleared_on_close", async () => {
    ipc.pullBranch.mockRejectedValue({ kind: "network", message: "Can't reach origin", stderr: "x", remote: "origin" });
    behindTopic();
    const { container, unmount } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.contextMenu(row(container, "l:topic"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Pull" }));
    await waitFor(() => expect(remoteOps.error("allBranches:1", 1)).not.toBeNull());
    unmount();
    expect(remoteOps.error("allBranches:1", 1)).toBeNull();
  });

  it("modal_op_settling_after_close_errors_on_card", async () => {
    let reject!: (e: unknown) => void;
    ipc.pullBranch.mockReturnValue(new Promise((_, r) => (reject = r)));
    behindTopic();
    const { container, unmount } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.contextMenu(row(container, "l:topic"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Pull" }));
    expect(ipc.pullBranch).toHaveBeenCalled();
    unmount();
    await closeAllBranches();
    reject({ kind: "network", message: "Can't reach origin", stderr: "x", remote: "origin" });
    await waitFor(() => expect(remoteOps.error("card:1", 1)?.error.message).toBe("Can't reach origin"));
    expect(remoteOps.error("allBranches:1", 1)).toBeNull();
    remoteOps.dismiss("card:1", 1);
  });

  it("open_pr_failure_shows_in_modal", async () => {
    githubStatuses[1] = { state: { kind: "ok" }, branches: {} } as never;
    ipc.getBranchPrs.mockResolvedValue({
      "upstream/main": { number: 9, url: "https://gh/9", state: { kind: "open" }, isDraft: false },
    });
    ipc.openGithubUrl.mockRejectedValue(new Error("no browser"));
    setSnap({ remotes: [remote("upstream", "main")] });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await waitFor(() => expect(row(container, "r:upstream/main").textContent).toContain("#9"));
    await fireEvent.contextMenu(row(container, "r:upstream/main"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Open PR #9 on GitHub" }));
    const modal = screen.getByRole("dialog", { name: "All branches" });
    await waitFor(() => expect(within(modal).getByText(/Can't open the PR/)).toBeTruthy());
  });

  it("local_open_pr_success_clears_old_error", async () => {
    githubStatuses[1] = {
      state: { kind: "ok" },
      branches: {
        topic: {
          pr: { number: 5, url: "https://gh/5", title: "t", state: { kind: "open" }, isDraft: false, headSha: "s", baseRef: "main" },
          checks: { kind: "none" },
          merged: false,
        },
      },
    } as never;
    ipc.openGithubUrl.mockRejectedValueOnce(new Error("no browser")).mockResolvedValueOnce(undefined);
    setSnap({});
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const modal = screen.getByRole("dialog", { name: "All branches" });
    await fireEvent.contextMenu(row(container, "l:topic"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Open PR #5 on GitHub" }));
    await waitFor(() => expect(within(modal).getByText(/Can't open the PR/)).toBeTruthy());
    await fireEvent.contextMenu(row(container, "l:topic"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Open PR #5 on GitHub" }));
    await waitFor(() => expect(ipc.openGithubUrl).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(within(modal).queryByText(/Can't open the PR/)).toBeNull());
  });

  it("open_pr_object_error_shows_reason", async () => {
    githubStatuses[1] = { state: { kind: "ok" }, branches: {} } as never;
    ipc.getBranchPrs.mockResolvedValue({
      "upstream/main": { number: 9, url: "https://gh/9", state: { kind: "open" }, isDraft: false },
    });
    ipc.openGithubUrl.mockRejectedValue({ kind: "noUpstream", message: "No upstream branch" });
    setSnap({ remotes: [remote("upstream", "main")] });
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await waitFor(() => expect(row(container, "r:upstream/main").textContent).toContain("#9"));
    await fireEvent.contextMenu(row(container, "r:upstream/main"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Open PR #9 on GitHub" }));
    const modal = screen.getByRole("dialog", { name: "All branches" });
    await waitFor(() => expect(within(modal).getByText("Can't open the PR: No upstream branch")).toBeTruthy());
  });
});
