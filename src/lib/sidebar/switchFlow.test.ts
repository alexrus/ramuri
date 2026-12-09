// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from "vitest";

const ipc = vi.hoisted(() => ({
  switchBranch: vi.fn(),
  checkoutRemoteBranch: vi.fn(),
  createBranch: vi.fn(),
  getWorktreeFiles: vi.fn(),
}));
vi.mock("../ipc", () => ipc);

import { confirmSwitch, isTyping, isTypingElsewhere, isWrapShortcut, newBranchShortcutTarget, startCheckout, startCreate, startSwitch, type SwitchUi } from "./switchFlow";

const data = (changed: number): any => ({
  head: { kind: "branch", name: "feat" },
  operation: { kind: "none" },
  worktree: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0, linesAdded: 0, linesRemoved: 0, changedPaths: changed },
});
const mkUi = () => ({ open: vi.fn(), close: vi.fn() }) satisfies SwitchUi;

beforeEach(() => {
  vi.clearAllMocks();
  ipc.getWorktreeFiles.mockResolvedValue({ version: 1, files: [{ path: "a.txt", status: "modified" }] });
  ipc.switchBranch.mockResolvedValue(undefined);
  ipc.createBranch.mockResolvedValue(undefined);
  ipc.checkoutRemoteBranch.mockResolvedValue(undefined);
});

describe("switchFlow", () => {
  it("clean_switches_plain", async () => {
    const ui = mkUi();
    await startSwitch(1, "main", data(0), ui);
    expect(ipc.switchBranch).toHaveBeenCalledWith(1, "main", "plain");
    expect(ui.open).not.toHaveBeenCalled();
    expect(ui.close).toHaveBeenCalled();
  });

  it("dirty_opens_dialog", async () => {
    const ui = mkUi();
    await startSwitch(1, "main", data(2), ui);
    expect(ipc.switchBranch).not.toHaveBeenCalled();
    expect(ui.open).toHaveBeenCalledWith(
      expect.objectContaining({ target: "main", current: "feat", files: [{ path: "a.txt", status: "modified" }], error: null }),
    );
  });

  it("plain_dirty_reply_opens_dialog", async () => {
    ipc.switchBranch.mockRejectedValue({ kind: "dirty" });
    const ui = mkUi();
    await startSwitch(1, "main", data(0), ui);
    expect(ipc.switchBranch).toHaveBeenCalledWith(1, "main", "plain");
    expect(ui.open).toHaveBeenCalledWith(expect.objectContaining({ target: "main", error: null }));
    expect(ui.close).not.toHaveBeenCalled();
  });

  it("bring_along_error_shows_stderr", async () => {
    ipc.switchBranch.mockRejectedValue({ kind: "git", stderr: "would be overwritten", stashed: "stash@{0}" });
    const ui = mkUi();
    await startSwitch(1, "main", data(2), ui);
    const req = ui.open.mock.calls[0][0];
    await confirmSwitch(req, "bringAlong", ui);
    expect(ipc.switchBranch).toHaveBeenCalledWith(1, "main", "bringAlong");
    expect(ui.open).toHaveBeenLastCalledWith(
      expect.objectContaining({ error: { text: "would be overwritten", stashed: "stash@{0}" } }),
    );
  });

  it("create_from_active_is_plain_without_dialog", async () => {
    const ui = mkUi();
    await startCreate(1, "new", null, data(3), ui);
    expect(ipc.createBranch).toHaveBeenCalledWith(1, "new", null, "plain");
    expect(ui.open).not.toHaveBeenCalled();
  });

  it("create_from_other_dirty_opens_dialog_then_stashes", async () => {
    const ui = mkUi();
    await startCreate(1, "new", "main", data(3), ui);
    expect(ipc.createBranch).not.toHaveBeenCalled();
    await confirmSwitch(ui.open.mock.calls[0][0], "stash", ui);
    expect(ipc.createBranch).toHaveBeenCalledWith(1, "new", "main", "stash");
    expect(ui.close).toHaveBeenCalled();
  });

  it("second_switch_while_in_flight_is_ignored", async () => {
    let release!: () => void;
    ipc.switchBranch.mockReturnValue(new Promise<void>((r) => (release = r)));
    const ui = mkUi();
    const first = startSwitch(1, "main", data(0), ui);
    const second = await startSwitch(1, "main", data(0), ui);
    expect(second).toBe(false);
    release();
    await first;
    expect(ipc.switchBranch).toHaveBeenCalledTimes(1);
  });

  it("non_dirty_error_has_no_files", async () => {
    ipc.switchBranch.mockRejectedValue({ kind: "operationInProgress" });
    ipc.getWorktreeFiles.mockResolvedValue({ version: 1, files: [] });
    const ui = mkUi();
    await startSwitch(1, "main", data(0), ui);
    expect(ui.open).toHaveBeenCalledWith(expect.objectContaining({ files: [], error: expect.objectContaining({ text: expect.any(String) }) }));
  });

  it("shortcut_ignored_on_detached", () => {
    expect(newBranchShortcutTarget({ kind: "repo", repoId: 1 }, { head: { kind: "detached", sha: "a" } } as any)).toBeNull();
  });

  it("shortcut_guard_ignores_other_inputs", () => {
    const a = document.createElement("input");
    const wrap = document.createElement("div");
    wrap.className = "newb";
    const b = document.createElement("input");
    wrap.appendChild(b);
    expect(isTypingElsewhere(a)).toBe(true);
    expect(isTypingElsewhere(b)).toBe(false);
    expect(isTypingElsewhere(document.createElement("div"))).toBe(false);
    expect(isTypingElsewhere(null)).toBe(false);
  });

  it("shortcut_ignored_on_inactive_repo", () => {
    const sel = { kind: "repo", repoId: 4 } as const;
    expect(newBranchShortcutTarget(sel, null, { kind: "inactive" })).toBeNull();
    expect(newBranchShortcutTarget(sel, null, { kind: "active", reasons: ["manual"], until: null })).toEqual({
      repoId: 4,
      from: null,
    });
    expect(newBranchShortcutTarget(sel, null, undefined)).toEqual({ repoId: 4, from: null });
  });

  it("shortcut_targets_selected_repo", () => {
    expect(newBranchShortcutTarget({ kind: "branch", repoId: 4, name: "x" })).toEqual({ repoId: 4, from: null });
    expect(newBranchShortcutTarget({ kind: "terminal", repoId: 5, terminalId: "t" })).toEqual({ repoId: 5, from: null });
    expect(newBranchShortcutTarget({ kind: "none" })).toBeNull();
  });

  it("start_checkout_clean_runs_plain", async () => {
    const ui = mkUi();
    const ok = await startCheckout(1, "upstream", "main", "upstream-main", data(0), ui);
    expect(ok).toBe(true);
    expect(ipc.checkoutRemoteBranch).toHaveBeenCalledWith(1, "upstream", "main", "upstream-main", "plain");
    expect(ui.open).not.toHaveBeenCalled();
    expect(ui.close).toHaveBeenCalled();
  });

  it("start_checkout_dirty_opens_dialog", async () => {
    const ui = mkUi();
    const ok = await startCheckout(1, "upstream", "main", "upstream-main", data(2), ui);
    expect(ok).toBe(false);
    expect(ipc.checkoutRemoteBranch).not.toHaveBeenCalled();
    expect(ui.open).toHaveBeenCalledWith(
      expect.objectContaining({
        kind: "checkout",
        target: "upstream-main",
        remote: { remote: "upstream", name: "main" },
        current: "feat",
        error: null,
      }),
    );
  });

  it("confirm_checkout_passes_mode", async () => {
    const ui = mkUi();
    await startCheckout(1, "upstream", "main", "upstream-main", data(2), ui);
    await confirmSwitch(ui.open.mock.calls[0][0], "stash", ui);
    expect(ipc.checkoutRemoteBranch).toHaveBeenCalledWith(1, "upstream", "main", "upstream-main", "stash");
    expect(ui.close).toHaveBeenCalled();
  });
});

describe("isWrapShortcut", () => {
  const base = { code: "KeyZ", altKey: true, metaKey: false, shiftKey: false, ctrlKey: false };

  it("matches Option+Z", () => {
    expect(isWrapShortcut(base)).toBe(true);
  });

  it("rejects extra modifiers", () => {
    expect(isWrapShortcut({ ...base, shiftKey: true })).toBe(false);
    expect(isWrapShortcut({ ...base, metaKey: true })).toBe(false);
    expect(isWrapShortcut({ ...base, ctrlKey: true })).toBe(false);
    expect(isWrapShortcut({ ...base, altKey: false })).toBe(false);
    expect(isWrapShortcut({ ...base, code: "KeyX" })).toBe(false);
  });

  it("ignored while typing (terminal textarea)", () => {
    expect(isTypingElsewhere(document.createElement("textarea"))).toBe(true);
  });
});

describe("isTyping", () => {
  it("counts the new-branch field as typing", () => {
    const wrap = document.createElement("div");
    wrap.className = "newb";
    const input = document.createElement("input");
    wrap.appendChild(input);
    expect(isTyping(input)).toBe(true);
    expect(isTyping(document.createElement("div"))).toBe(false);
  });
});
