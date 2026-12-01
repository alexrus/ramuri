// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const getDeleteImpact = vi.fn();
const deleteBranch = vi.fn();
vi.mock("../ipc", () => ({
  getDeleteImpact: (...a: unknown[]) => getDeleteImpact(...a),
  deleteBranch: (...a: unknown[]) => deleteBranch(...a),
}));

import DeleteBranchDialog from "./DeleteBranchDialog.svelte";

const impact = (o: Partial<{ lostCommits: number; mergedIntoBase: boolean; originExists: boolean }> = {}) => ({
  version: 1,
  lostCommits: 0,
  mergedIntoBase: false,
  originExists: true,
  ...o,
});
const props = (extra = {}) => ({ repoId: 1, branch: "feat/x", base: "main", onClose: vi.fn(), ...extra });

beforeEach(() => {
  getDeleteImpact.mockReset();
  deleteBranch.mockReset();
});
afterEach(cleanup);

describe("DeleteBranchDialog", () => {
  it("delete_text_lost_commits", async () => {
    getDeleteImpact.mockResolvedValue(impact({ lostCommits: 3, originExists: false }));
    render(DeleteBranchDialog, props());
    expect(screen.getByText("Delete branch feat/x?")).toBeTruthy();
    expect(
      await screen.findByText("It has 3 commits that are not in main and not pushed. Deleting it loses them."),
    ).toBeTruthy();
  });

  it("delete_text_stays_on_origin", async () => {
    getDeleteImpact.mockResolvedValue(impact({ lostCommits: 0, mergedIntoBase: false }));
    render(DeleteBranchDialog, props());
    expect(await screen.findByText("Its commits stay on origin/feat/x.")).toBeTruthy();
  });

  it("also_delete_requeries_and_updates_text", async () => {
    getDeleteImpact.mockImplementation(async (_r: string, _b: string, also: boolean) =>
      impact({ lostCommits: also ? 2 : 0 }),
    );
    render(DeleteBranchDialog, props());
    await screen.findByText("Its commits stay on origin/feat/x.");
    await fireEvent.click(screen.getByLabelText("Also delete origin/feat/x"));
    expect(getDeleteImpact).toHaveBeenLastCalledWith(1, "feat/x", true);
    expect(
      await screen.findByText("It has 2 commits that are not in main and not pushed. Deleting it loses them."),
    ).toBeTruthy();
  });

  it("also_delete_hidden_without_origin", async () => {
    getDeleteImpact.mockResolvedValue(impact({ originExists: false }));
    render(DeleteBranchDialog, props());
    await waitFor(() => expect(getDeleteImpact).toHaveBeenCalled());
    await Promise.resolve();
    expect(screen.queryByLabelText("Also delete origin/feat/x")).toBeNull();
  });

  it("delete_calls_ipc_and_closes", async () => {
    getDeleteImpact.mockResolvedValue(impact());
    deleteBranch.mockResolvedValue({ remoteError: null });
    const p = props();
    render(DeleteBranchDialog, p);
    await screen.findByLabelText("Also delete origin/feat/x");
    await fireEvent.click(screen.getByRole("button", { name: "Delete branch" }));
    await waitFor(() => expect(p.onClose).toHaveBeenCalled());
    expect(deleteBranch).toHaveBeenCalledWith(1, "feat/x", false);
  });

  it("remote_failure_shown_separately", async () => {
    getDeleteImpact.mockResolvedValue(impact());
    deleteBranch.mockResolvedValue({
      remoteError: { kind: "network", message: "could not reach origin", stderr: "", remote: "origin" },
    });
    const p = props();
    render(DeleteBranchDialog, p);
    await fireEvent.click(await screen.findByLabelText("Also delete origin/feat/x"));
    await fireEvent.click(screen.getByRole("button", { name: "Delete branch" }));
    expect(
      await screen.findByText("Deleted locally. Couldn't delete origin/feat/x: could not reach origin"),
    ).toBeTruthy();
    expect(p.onClose).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(p.onClose).toHaveBeenCalled();
  });

  it("toggle_shows_checking_until_new_impact_lands", async () => {
    let resolveSecond!: (v: unknown) => void;
    getDeleteImpact
      .mockResolvedValueOnce(impact({ lostCommits: 0 }))
      .mockReturnValueOnce(new Promise((r) => (resolveSecond = r)));
    render(DeleteBranchDialog, props());
    await screen.findByText("Its commits stay on origin/feat/x.");
    await fireEvent.click(screen.getByLabelText("Also delete origin/feat/x"));
    const del = screen.getByRole("button", { name: "Delete branch" }) as HTMLButtonElement;
    expect(screen.getByText("Checking…")).toBeTruthy();
    expect(screen.queryByText("Its commits stay on origin/feat/x.")).toBeNull();
    expect(del.disabled).toBe(true);
    expect(screen.getByLabelText("Also delete origin/feat/x")).toBeTruthy();
    resolveSecond(impact({ lostCommits: 2 }));
    expect(
      await screen.findByText("It has 2 commits that are not in main and not pushed. Deleting it loses them."),
    ).toBeTruthy();
    expect(screen.queryByText("Checking…")).toBeNull();
    expect(del.disabled).toBe(false);
  });

  it("stale_impact_resolving_late_is_ignored", async () => {
    let resolveOn!: (v: unknown) => void;
    let resolveOff!: (v: unknown) => void;
    getDeleteImpact
      .mockResolvedValueOnce(impact({ lostCommits: 0 }))
      .mockReturnValueOnce(new Promise((r) => (resolveOn = r)))
      .mockReturnValueOnce(new Promise((r) => (resolveOff = r)));
    render(DeleteBranchDialog, props());
    await screen.findByText("Its commits stay on origin/feat/x.");
    const box = screen.getByLabelText("Also delete origin/feat/x");
    await fireEvent.click(box);
    await fireEvent.click(box);
    expect(getDeleteImpact).toHaveBeenCalledTimes(3);
    resolveOff(impact({ lostCommits: 1 }));
    expect(
      await screen.findByText("It has 1 commit that is not in main and not pushed. Deleting it loses it."),
    ).toBeTruthy();
    resolveOn(impact({ lostCommits: 5 }));
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.queryByText(/It has 5 commits/)).toBeNull();
    expect(screen.getByText("It has 1 commit that is not in main and not pushed. Deleting it loses it.")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Delete branch" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("escape_ignored_while_deleting", async () => {
    getDeleteImpact.mockResolvedValue(impact());
    let finish!: (v: unknown) => void;
    deleteBranch.mockReturnValue(new Promise((r) => (finish = r)));
    const p = props();
    render(DeleteBranchDialog, p);
    await screen.findByLabelText("Also delete origin/feat/x");
    await fireEvent.click(screen.getByRole("button", { name: "Delete branch" }));
    await fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
    expect(p.onClose).not.toHaveBeenCalled();
    finish({ remoteError: null });
    await waitFor(() => expect(p.onClose).toHaveBeenCalledTimes(1));
  });

  it("first_impact_failure_shows_retry_not_checking", async () => {
    getDeleteImpact.mockRejectedValueOnce({ kind: "git", message: "boom" });
    render(DeleteBranchDialog, props());
    expect((await screen.findByRole("alert")).textContent).toContain("boom");
    expect(screen.queryByText("Checking…")).toBeNull();
    expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy();
    expect((screen.getByRole("button", { name: "Delete branch" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("requery_failure_clears_checking", async () => {
    getDeleteImpact
      .mockResolvedValueOnce(impact())
      .mockRejectedValueOnce({ kind: "git", message: "boom2" });
    render(DeleteBranchDialog, props());
    await screen.findByText("Its commits stay on origin/feat/x.");
    await fireEvent.click(screen.getByLabelText("Also delete origin/feat/x"));
    expect((await screen.findByRole("alert")).textContent).toContain("boom2");
    expect(screen.queryByText("Checking…")).toBeNull();
    expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy();
    expect((screen.getByRole("button", { name: "Delete branch" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("retry_success_enables_delete", async () => {
    getDeleteImpact
      .mockRejectedValueOnce({ kind: "git", message: "boom" })
      .mockResolvedValueOnce(impact({ lostCommits: 2 }));
    render(DeleteBranchDialog, props());
    await fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
    expect(
      await screen.findByText("It has 2 commits that are not in main and not pushed. Deleting it loses them."),
    ).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect((screen.getByRole("button", { name: "Delete branch" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("requery_failure_keeps_checkbox_so_untick_recovers", async () => {
    getDeleteImpact
      .mockResolvedValueOnce(impact())
      .mockRejectedValueOnce({ kind: "git", message: "boom2" })
      .mockResolvedValueOnce(impact());
    render(DeleteBranchDialog, props());
    await screen.findByText("Its commits stay on origin/feat/x.");
    await fireEvent.click(screen.getByLabelText("Also delete origin/feat/x"));
    await screen.findByRole("alert");
    const box = screen.getByLabelText("Also delete origin/feat/x") as HTMLInputElement;
    expect(box.checked).toBe(true);
    expect((screen.getByRole("button", { name: "Delete branch" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(box);
    expect(getDeleteImpact).toHaveBeenLastCalledWith(1, "feat/x", false);
    await waitFor(() =>
      expect((screen.getByRole("button", { name: "Delete branch" }) as HTMLButtonElement).disabled).toBe(false),
    );
  });
});
