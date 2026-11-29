// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const checkBranchName = vi.fn();
const renameBranch = vi.fn();
vi.mock("../ipc", () => ({
  checkBranchName: (...a: unknown[]) => checkBranchName(...a),
  renameBranch: (...a: unknown[]) => renameBranch(...a),
}));

import RenameBranchDialog from "./RenameBranchDialog.svelte";

const props = (extra = {}) => ({
  repoId: 1,
  branch: "feat/x",
  upstream: null,
  prNumber: null,
  onClose: vi.fn(),
  onRenamed: vi.fn(),
  ...extra,
});
const input = () => screen.getByLabelText("New name") as HTMLInputElement;
const renameBtn = () => screen.getByRole("button", { name: "Rename" }) as HTMLButtonElement;
const type = (v: string) => fireEvent.input(input(), { target: { value: v } });

beforeEach(() => {
  checkBranchName.mockReset();
  renameBranch.mockReset();
  checkBranchName.mockResolvedValue({ kind: "ok" });
});
afterEach(cleanup);

describe("RenameBranchDialog", () => {
  it("title_and_prefill", () => {
    render(RenameBranchDialog, props());
    expect(screen.getByText("Rename branch feat/x")).toBeTruthy();
    expect(input().value).toBe("feat/x");
    expect(renameBtn().disabled).toBe(true);
  });

  it("same_name_disabled", async () => {
    render(RenameBranchDialog, props());
    await type("feat/y");
    await waitFor(() => expect(renameBtn().disabled).toBe(false));
    await type("feat/x");
    await new Promise((r) => setTimeout(r, 0));
    expect(renameBtn().disabled).toBe(true);
  });

  it("invalid_name", async () => {
    checkBranchName.mockResolvedValue({ kind: "invalid", reason: "spaces are not allowed", suggestion: "a-b" });
    render(RenameBranchDialog, props());
    await type("a b");
    expect(await screen.findByText(/Invalid name: spaces are not allowed\./)).toBeTruthy();
    expect(renameBtn().disabled).toBe(true);
  });

  it("existing_name", async () => {
    checkBranchName.mockResolvedValue({ kind: "exists", suggestion: "y-2" });
    render(RenameBranchDialog, props());
    await type("y");
    expect(await screen.findByText(/A branch with this name already exists\./)).toBeTruthy();
    expect(renameBtn().disabled).toBe(true);
  });

  it("stale_check_ignored", async () => {
    let resolveA!: (v: unknown) => void;
    checkBranchName
      .mockReturnValueOnce(new Promise((r) => (resolveA = r)))
      .mockResolvedValueOnce({ kind: "ok" });
    render(RenameBranchDialog, props());
    await type("a");
    await type("ab");
    await waitFor(() => expect(renameBtn().disabled).toBe(false));
    resolveA({ kind: "invalid", reason: "bad", suggestion: "c" });
    await new Promise((r) => setTimeout(r, 0));
    expect(renameBtn().disabled).toBe(false);
    expect(screen.queryByText(/Invalid name/)).toBeNull();
  });

  it("upstream_warning", () => {
    render(RenameBranchDialog, props({ upstream: "origin/feat/x" }));
    expect(
      screen.getByText("origin/feat/x is not renamed. The branch keeps tracking origin/feat/x."),
    ).toBeTruthy();
    cleanup();
    render(RenameBranchDialog, props());
    expect(screen.queryByText(/is not renamed/)).toBeNull();
  });

  it("pr_warning", () => {
    render(RenameBranchDialog, props({ prNumber: 12 }));
    expect(screen.getByText("PR #12 stays on feat/x.")).toBeTruthy();
    cleanup();
    render(RenameBranchDialog, props());
    expect(screen.queryByText(/stays on/)).toBeNull();
  });

  it("confirm_calls_rename", async () => {
    renameBranch.mockResolvedValue(undefined);
    const p = props();
    render(RenameBranchDialog, p);
    await type("feat/y");
    await waitFor(() => expect(renameBtn().disabled).toBe(false));
    await fireEvent.click(renameBtn());
    await waitFor(() => expect(p.onClose).toHaveBeenCalled());
    expect(renameBranch).toHaveBeenCalledWith(1, "feat/x", "feat/y");
    expect(p.onRenamed).toHaveBeenCalledWith("feat/y");
  });

  it("enter_on_cancel_does_not_rename", async () => {
    const p = props();
    render(RenameBranchDialog, p);
    await type("feat/y");
    await waitFor(() => expect(renameBtn().disabled).toBe(false));
    const cancel = screen.getByRole("button", { name: "Cancel" });
    await fireEvent.keyDown(cancel, { key: "Enter" });
    expect(renameBranch).not.toHaveBeenCalled();
  });

  it("enter_in_input_renames", async () => {
    renameBranch.mockResolvedValue(undefined);
    const p = props();
    render(RenameBranchDialog, p);
    await type("feat/y");
    await waitFor(() => expect(renameBtn().disabled).toBe(false));
    await fireEvent.keyDown(input(), { key: "Enter" });
    await waitFor(() => expect(p.onClose).toHaveBeenCalled());
    expect(renameBranch).toHaveBeenCalledWith(1, "feat/x", "feat/y");
  });

  it("git_error_inline", async () => {
    renameBranch.mockRejectedValue({ message: "boom" });
    const p = props();
    render(RenameBranchDialog, p);
    await type("feat/y");
    await waitFor(() => expect(renameBtn().disabled).toBe(false));
    await fireEvent.click(renameBtn());
    expect((await screen.findByRole("alert")).textContent).toBe("boom");
    expect(p.onClose).not.toHaveBeenCalled();
  });
});
