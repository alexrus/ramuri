// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

const ipc = vi.hoisted(() => ({
  fetchRepo: vi.fn(),
  pullBranch: vi.fn(),
  pushBranch: vi.fn(),
  mergeIntoActive: vi.fn(),
  getWorktreeFiles: vi.fn(),
}));
vi.mock("../ipc", () => ipc);

import FetchBanner from "./FetchBanner.svelte";

const lf = (at: string, over: any = {}): any => ({
  at,
  ok: false,
  auto: true,
  error: { kind: "auth", message: "Authentication failed for origin", stderr: "Permission denied (publickey)" },
  ...over,
});
const t = new Date().toISOString();

beforeEach(() => {
  vi.clearAllMocks();
  ipc.fetchRepo.mockResolvedValue(undefined);
});
afterEach(cleanup);

describe("FetchBanner", () => {
  it("shows_text_retry_and_details", async () => {
    render(FetchBanner, { repoId: 10, lastFetch: lf(t) });
    expect(screen.getByText(/Auto-fetch failed/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Details" }));
    expect(screen.getByText(/Permission denied \(publickey\)/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(ipc.fetchRepo).toHaveBeenCalledWith(10);
  });

  it("hidden_when_ok", () => {
    render(FetchBanner, { repoId: 11, lastFetch: lf(t, { ok: true, error: null }) });
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("banner_dismiss_until_next_failure", async () => {
    const { rerender } = render(FetchBanner, { repoId: 12, lastFetch: lf("2026-11-19T10:00:00Z") });
    const dismiss = screen.getByRole("button", { name: "Dismiss" });
    expect(dismiss.querySelector("svg")).toBeTruthy();
    expect(dismiss.textContent).not.toContain("×");
    await fireEvent.click(dismiss);
    expect(screen.queryByRole("status")).toBeNull();
    await rerender({ repoId: 12, lastFetch: lf("2026-11-19T10:05:00Z") });
    expect(screen.getByRole("status")).toBeTruthy();
  });
});
