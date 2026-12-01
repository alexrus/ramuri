// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import StashChangesDialog from "./StashChangesDialog.svelte";

afterEach(cleanup);
const files: any[] = [{ path: "a.txt", status: "modified" }, { path: "b.txt", status: "untracked" }];

describe("StashChangesDialog", () => {
  it("lists_files_and_confirms_pull", async () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    render(StashChangesDialog, { op: "pull", files, onConfirm, onCancel });
    expect(screen.getByText("Your local changes would be overwritten")).toBeTruthy();
    expect(screen.getByText("a.txt")).toBeTruthy();
    expect(screen.getByText("b.txt")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Stash changes and pull" }));
    expect(onConfirm).toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalled();
  });

  it("merge_wording", () => {
    render(StashChangesDialog, { op: "merge", files, onConfirm: vi.fn(), onCancel: vi.fn() });
    expect(screen.getByRole("button", { name: "Stash changes and merge" })).toBeTruthy();
  });

  it("stash_confirm_double_click_runs_once", async () => {
    let release!: () => void;
    const onConfirm = vi.fn(() => new Promise<void>((r) => (release = r)));
    render(StashChangesDialog, { op: "pull", files, onConfirm, onCancel: vi.fn() });
    const btn = screen.getByRole("button", { name: "Stash changes and pull" });
    await fireEvent.click(btn);
    await fireEvent.click(btn);
    expect(onConfirm).toHaveBeenCalledTimes(1);
    release();
  });
});
