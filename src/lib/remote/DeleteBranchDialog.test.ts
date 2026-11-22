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
});
