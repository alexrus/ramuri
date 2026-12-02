// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({ snap: null as any }));
const ipc = vi.hoisted(() => ({ removeWorktree: vi.fn(async (_id: number) => {}) }));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/snapshots.svelte", () => ({ snapshots: { get: () => h.snap } }));
vi.mock("../stores/selection.svelte", () => ({
  selection: { repos: [{ id: 1, name: "shop", root: "/r/shop", parent: null }, { id: 2, name: "login-redirect", root: "/w/login-redirect", parent: 1 }] },
}));

import RemoveWorktreeDialog from "./RemoveWorktreeDialog.svelte";
import { removeWorktreeRequest, requestRemoveWorktree } from "../stores/removeWorktree.svelte";

beforeEach(() => {
  vi.clearAllMocks();
  h.snap = { data: { head: { kind: "branch", name: "fix/login" } } };
  requestRemoveWorktree(2);
});
afterEach(() => {
  cleanup();
  removeWorktreeRequest.value = null;
});

describe("RemoveWorktreeDialog", () => {
  it("remove_confirm_copy", () => {
    render(RemoveWorktreeDialog);
    expect(screen.getByRole("dialog").querySelector("p")?.textContent).toBe(
      "Remove worktree login-redirect? The folder goes to the Trash. The branch fix/login is kept.",
    );
  });

  it("remove_confirm_copy_detached_has_no_branch_sentence", () => {
    h.snap = { data: { head: { kind: "detached", sha: "abc1234" } } };
    render(RemoveWorktreeDialog);
    expect(screen.getByRole("dialog").querySelector("p")?.textContent).toBe(
      "Remove worktree login-redirect? The folder goes to the Trash.",
    );
  });

  it("remove_calls_ipc_and_closes", async () => {
    render(RemoveWorktreeDialog);
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(removeWorktreeRequest.value).toBeNull());
    expect(ipc.removeWorktree).toHaveBeenCalledWith(2);
  });

  it("remove_shows_git_error_inline", async () => {
    ipc.removeWorktree.mockRejectedValueOnce("worktree is locked");
    render(RemoveWorktreeDialog);
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect((await screen.findByRole("alert")).textContent).toContain("worktree is locked");
    expect(removeWorktreeRequest.value).toBe(2);
  });

  it("escape_cancels", async () => {
    render(RemoveWorktreeDialog);
    await fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
    expect(removeWorktreeRequest.value).toBeNull();
  });

  it("renders_nothing_without_request", () => {
    removeWorktreeRequest.value = null;
    render(RemoveWorktreeDialog);
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
