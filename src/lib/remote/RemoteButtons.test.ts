// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({ handlers: {} as Record<string, (p: any) => void> }));
const ipc = vi.hoisted(() => ({
  fetchRepo: vi.fn(),
  pullBranch: vi.fn(),
  pushBranch: vi.fn(),
  mergeIntoActive: vi.fn(),
  cancelGitJob: vi.fn(),
  getWorktreeFiles: vi.fn(),
  on: vi.fn(),
}));
vi.mock("../ipc", () => ipc);

import RemoteButtons from "./RemoteButtons.svelte";
import { initJobs } from "../stores/jobs.svelte";

const data: any = {
  operation: { kind: "none" },
  localBranches: [{ name: "feat", upstream: { refName: "origin/feat", ahead: 2, behind: 0 } }],
};
const emit = (phase: any, jobId = 7, kind = "fetch") =>
  h.handlers["git-job"]({ jobId, repoId: 1, kind, auto: false, phase });

beforeEach(async () => {
  vi.clearAllMocks();
  ipc.on.mockImplementation(async (ev: string, fn: any) => {
    h.handlers[ev] = fn;
    return () => {};
  });
  await initJobs();
});
afterEach(cleanup);

describe("RemoteButtons", () => {
  it("renders_push_count_and_calls_ops", async () => {
    ipc.pushBranch.mockResolvedValue(undefined);
    render(RemoteButtons, { repoId: 1, branch: "feat", data, remotes: ["origin"] });
    await fireEvent.click(screen.getByRole("button", { name: "Push 2" }));
    expect(ipc.pushBranch).toHaveBeenCalledWith(1, "feat");
  });

  it("fetch_has_icon_and_keeps_name", () => {
    render(RemoteButtons, { repoId: 1, branch: "feat", data, remotes: ["origin"] });
    const btn = screen.getByRole("button", { name: "Fetch" });
    expect(btn.querySelector("svg")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Push 2" }).querySelector("svg")).toBeTruthy();
  });

  it("busy_from_jobs_store", async () => {
    render(RemoteButtons, { repoId: 1, branch: "feat", data, remotes: ["origin"] });
    emit({ kind: "started" });
    emit({ kind: "progress", line: "Receiving objects: 40%" });
    const btn = await screen.findByRole("button", { name: /Fetch/ });
    await waitFor(() => expect(btn.getAttribute("title")).toBe("Receiving objects: 40%"));
    expect(screen.getByTestId("spinner-fetch")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel fetch" }));
    expect(ipc.cancelGitJob).toHaveBeenCalledWith(1, 7);
    emit({ kind: "finished", exitCode: 0, cancelled: false });
    await waitFor(() => expect(screen.queryByTestId("spinner-fetch")).toBeNull());
  });

  it("cancel_sits_inside_running_group", async () => {
    render(RemoteButtons, { repoId: 1, branch: "feat", data, remotes: ["origin"] });
    emit({ kind: "started" });
    const cancel = await screen.findByRole("button", { name: "Cancel fetch" });
    const grp = cancel.closest(".grp")!;
    expect(grp.classList.contains("running")).toBe(true);
    expect(grp.contains(screen.getByTestId("spinner-fetch"))).toBe(true);
    emit({ kind: "finished", exitCode: 0, cancelled: false });
    await waitFor(() => expect(screen.queryByRole("button", { name: "Cancel fetch" })).toBeNull());
    expect(document.querySelector(".grp.running")).toBeNull();
  });

  it("two_running_groups_each_own_cancel", async () => {
    render(RemoteButtons, { repoId: 1, branch: "feat", data, remotes: ["origin"] });
    emit({ kind: "started" }, 7, "fetch");
    emit({ kind: "started" }, 8, "push");
    const cf = await screen.findByRole("button", { name: "Cancel fetch" });
    const cp = await screen.findByRole("button", { name: "Cancel push" });
    expect(cf.closest(".grp")).not.toBe(cp.closest(".grp"));
    expect(document.querySelectorAll(".grp.running").length).toBe(2);
    await fireEvent.click(cp);
    expect(ipc.cancelGitJob).toHaveBeenCalledWith(1, 8);
  });
});
