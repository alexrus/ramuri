// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const ipc = vi.hoisted(() => ({
  fetchRepo: vi.fn(),
  pullBranch: vi.fn(),
  pushBranch: vi.fn(),
  mergeIntoActive: vi.fn(),
  getWorktreeFiles: vi.fn(),
}));
vi.mock("../ipc", () => ipc);

import OpErrorLine from "./OpErrorLine.svelte";
import { remoteOps } from "./remoteOps.svelte";

const oe = (kind: string, over: any = {}): any => ({ kind, message: "msg", stderr: "raw stderr", remote: "origin", ...over });
beforeEach(() => {
  vi.clearAllMocks();
  remoteOps.dismiss("panel", 1);
});
afterEach(cleanup);

describe("OpErrorLine", () => {
  it("rejected_offers_pull", async () => {
    ipc.pushBranch.mockRejectedValueOnce(oe("rejected", { message: "Remote has new commits" }));
    ipc.pullBranch.mockResolvedValue(undefined);
    await remoteOps.push(1, "feat", "panel");
    render(OpErrorLine, { scope: "panel", repoId: 1 });
    expect(screen.getByText("Remote has new commits")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Pull" }));
    expect(ipc.pullBranch).toHaveBeenCalledWith(1, "feat", false);
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("auth_shows_details_and_dismiss", async () => {
    ipc.pushBranch.mockRejectedValueOnce(oe("auth"));
    await remoteOps.push(1, "feat", "panel");
    render(OpErrorLine, { scope: "panel", repoId: 1 });
    await fireEvent.click(screen.getByRole("button", { name: "Details" }));
    expect(screen.getByText("raw stderr")).toBeTruthy();
    const dismiss = screen.getByRole("button", { name: "Dismiss" });
    expect(dismiss.querySelector("svg")).toBeTruthy();
    expect(dismiss.textContent).not.toContain("×");
    await fireEvent.click(dismiss);
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("panel_error_hidden_on_other_branch", async () => {
    ipc.pushBranch.mockRejectedValueOnce(oe("auth"));
    await remoteOps.push(1, "feat", "panel");
    const { rerender } = render(OpErrorLine, { scope: "panel", repoId: 1, branch: "feat" });
    expect(screen.getByRole("alert")).toBeTruthy();
    await rerender({ scope: "panel", repoId: 1, branch: "main" });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("panel_fetch_error_not_inline", async () => {
    ipc.fetchRepo.mockRejectedValueOnce(oe("network"));
    await remoteOps.fetch(1, "panel");
    render(OpErrorLine, { scope: "panel", repoId: 1, branch: "feat" });
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("renders_nothing_without_error", () => {
    render(OpErrorLine, { scope: "panel", repoId: 1 });
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
