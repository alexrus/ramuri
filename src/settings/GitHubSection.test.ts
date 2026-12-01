// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

const checkAgain = vi.fn(async () => {});
vi.mock("../lib/ipc", () => ({ githubCheckAgain: () => checkAgain() }));

const { githubAuth, githubHealth } = vi.hoisted(() => ({
  githubAuth: { value: { kind: "ghMissing" } as { kind: string; login?: string } },
  githubHealth: { value: null as unknown },
}));
vi.mock("../lib/stores/github.svelte", () => ({ githubAuth, githubHealth }));

import GitHubSection from "./GitHubSection.svelte";

const NOW = new Date("2026-11-23T12:00:00");
const ago = (min: number) => new Date(NOW.getTime() - min * 60_000).toISOString();

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(NOW);
  githubAuth.value = { kind: "ghMissing" };
  githubHealth.value = null;
  checkAgain.mockClear();
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const codes = () => Array.from(document.querySelectorAll("code")).map((c) => c.textContent);

describe("GitHubSection", () => {
  it("renders_each_auth_state", () => {
    githubAuth.value = { kind: "ghMissing" };
    const r = render(GitHubSection);
    expect(document.body.textContent).toContain("GitHub CLI (gh) not found. Install it with");
    expect(codes()).toEqual(["brew install gh", "gh auth login"]);
    r.unmount();

    githubAuth.value = { kind: "signedOut" };
    const r2 = render(GitHubSection);
    expect(document.body.textContent).toContain("gh is not signed in to github.com. Run");
    expect(codes()).toEqual(["gh auth login"]);
    r2.unmount();

    githubAuth.value = { kind: "tokenRejected" };
    const r3 = render(GitHubSection);
    expect(document.body.textContent).toContain("GitHub rejected gh's token. Run");
    expect(codes()).toEqual(["gh auth refresh", "gh auth login"]);
    r3.unmount();

    githubAuth.value = { kind: "signedIn", login: "alexrus" };
    render(GitHubSection);
    expect(screen.getByText("alexrus")).toBeTruthy();
    expect(screen.getByText("Managed by gh")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Check again" })).toBeNull();
    expect(document.querySelector(".avatar")).toBeNull();
  });

  it("no_sign_out_button", () => {
    for (const a of [{ kind: "ghMissing" }, { kind: "signedOut" }, { kind: "tokenRejected" }, { kind: "signedIn", login: "a" }]) {
      githubAuth.value = a;
      const r = render(GitHubSection);
      expect(document.body.textContent?.toLowerCase()).not.toContain("sign out");
      r.unmount();
    }
  });

  it("check_again_invokes_command", async () => {
    githubAuth.value = { kind: "signedOut" };
    render(GitHubSection);
    await fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    expect(checkAgain).toHaveBeenCalledTimes(1);
  });

  it("copy_button_writes_command", async () => {
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    githubAuth.value = { kind: "ghMissing" };
    render(GitHubSection);
    await fireEvent.click(screen.getByRole("button", { name: "Copy brew install gh" }));
    expect(writeText).toHaveBeenCalledWith("brew install gh");
  });

  it("pause_line_shows_time", () => {
    githubAuth.value = { kind: "signedIn", login: "a" };
    const at = new Date("2026-11-23T14:05:00");
    githubHealth.value = {
      lastSuccessAt: ago(3),
      lastError: { reason: "boom", at: ago(1) },
      pausedUntil: at.toISOString(),
    };
    render(GitHubSection);
    expect(screen.getByText("Paused by GitHub's rate limit until 14:05")).toBeTruthy();
  });

  it("error_line_shows_reason_and_age", async () => {
    githubAuth.value = { kind: "signedIn", login: "a" };
    githubHealth.value = { lastSuccessAt: ago(9), lastError: { reason: "network down", at: ago(4) }, pausedUntil: null };
    render(GitHubSection);
    expect(screen.getByText("Last update failed: network down · 4 min ago")).toBeTruthy();
    await vi.advanceTimersByTimeAsync(60_000);
    expect(screen.getByText("Last update failed: network down · 5 min ago")).toBeTruthy();
  });

  it("last_updated_line", () => {
    githubAuth.value = { kind: "signedIn", login: "a" };
    githubHealth.value = { lastSuccessAt: ago(7), lastError: null, pausedUntil: null };
    render(GitHubSection);
    expect(screen.getByText("Last updated 7 min ago")).toBeTruthy();
  });

  it("checking_shows_neutral_line", () => {
    githubAuth.value = { kind: "checking" };
    githubHealth.value = { lastSuccessAt: null, lastError: { reason: "boom", at: ago(2) }, pausedUntil: null };
    render(GitHubSection);
    expect(screen.getByText("Checking gh…")).toBeTruthy();
    expect(screen.queryByText(/gh is not signed in/)).toBeNull();
    expect(screen.queryByRole("button", { name: "Check again" })).toBeNull();
    expect(screen.getByText("Last update failed: boom · 2 min ago")).toBeTruthy();
  });
});
