// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

const ipc = vi.hoisted(() => ({ checkBranchName: vi.fn() }));
vi.mock("../ipc", () => ipc);

import NewBranchField from "./NewBranchField.svelte";

const data: any = { localBranches: [{ name: "feature/a" }, { name: "feature/b" }] };
const settle = async (ms = 150) => {
  await vi.advanceTimersByTimeAsync(ms);
};

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  ipc.checkBranchName.mockResolvedValue({ kind: "ok" });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe("NewBranchField", () => {
  it("new_branch_enter_escape", async () => {
    const onSubmit = vi.fn();
    const onCancel = vi.fn();
    render(NewBranchField, { repoId: 1, data, onSubmit, onCancel });
    const input = screen.getByRole("textbox");
    await fireEvent.input(input, { target: { value: "fix-1" } });
    expect(ipc.checkBranchName).not.toHaveBeenCalled(); // debounced
    await settle(149);
    expect(ipc.checkBranchName).not.toHaveBeenCalled();
    await settle(1);
    expect(ipc.checkBranchName).toHaveBeenCalledWith(1, "fix-1");
    await fireEvent.keyDown(input, { key: "Enter" });
    expect(onSubmit).toHaveBeenCalledWith("fix-1");
    await fireEvent.keyDown(input, { key: "Escape" });
    expect(onCancel).toHaveBeenCalled();
  });

  it("blur_keeps_open", async () => {
    const onCancel = vi.fn();
    render(NewBranchField, { repoId: 1, data, onSubmit: vi.fn(), onCancel });
    await fireEvent.blur(screen.getByRole("textbox"));
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("shows_suggestion", async () => {
    ipc.checkBranchName.mockResolvedValue({ kind: "exists", suggestion: "fix-3" });
    const onSubmit = vi.fn();
    render(NewBranchField, { repoId: 1, data, onSubmit, onCancel: vi.fn() });
    const input = screen.getByRole("textbox") as HTMLInputElement;
    await fireEvent.input(input, { target: { value: "fix" } });
    await settle();
    expect(screen.getByText("fix-3")).toBeTruthy();
    await fireEvent.keyDown(input, { key: "Enter" });
    expect(onSubmit).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: /Use/ }));
    expect(input.value).toBe("fix-3");
  });

  it("invalid_shows_reason", async () => {
    ipc.checkBranchName.mockResolvedValue({ kind: "invalid", reason: "no spaces", suggestion: "a-b" });
    render(NewBranchField, { repoId: 1, data, onSubmit: vi.fn(), onCancel: vi.fn() });
    await fireEvent.input(screen.getByRole("textbox"), { target: { value: "a b" } });
    await settle();
    expect(screen.getByText(/no spaces/)).toBeTruthy();
    expect(screen.getByText("a-b")).toBeTruthy();
  });

  it("check_error_still_allows_enter", async () => {
    ipc.checkBranchName.mockRejectedValue(new Error("boom"));
    const onSubmit = vi.fn();
    render(NewBranchField, { repoId: 1, data, onSubmit, onCancel: vi.fn() });
    const input = screen.getByRole("textbox");
    await fireEvent.input(input, { target: { value: "x" } });
    await settle();
    await fireEvent.keyDown(input, { key: "Enter" });
    expect(onSubmit).toHaveBeenCalledWith("x");
  });

  it("trailing_slash_not_checked", async () => {
    render(NewBranchField, { repoId: 1, data, onSubmit: vi.fn(), onCancel: vi.fn() });
    await fireEvent.input(screen.getByRole("textbox"), { target: { value: "feature/" } });
    await settle();
    expect(ipc.checkBranchName).not.toHaveBeenCalled();
  });

  it("prefix_suggestions_fill_input", async () => {
    render(NewBranchField, { repoId: 1, data, onSubmit: vi.fn(), onCancel: vi.fn() });
    const input = screen.getByRole("textbox") as HTMLInputElement;
    await fireEvent.input(input, { target: { value: "fea" } });
    await fireEvent.click(screen.getByRole("button", { name: "feature/" }));
    expect(input.value).toBe("feature/");
  });
});
