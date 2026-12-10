// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  state: {
    repoId: 1 as number | null,
    stats: null as any,
    statsError: null as string | null,
    stashes: null as any,
    stashError: null as string | null,
  },
  data: null as any,
  status: { kind: "fresh" } as any,
  lastFetch: null as any,
  ghStatus: undefined as any,
  auth: { kind: "signedIn", login: "alex" } as any,
  prs: null as any,
  fetchJob: null as any,
}));
const ipc = vi.hoisted(() => ({
  revealRepo: vi.fn(async (_id: number) => {}),
  applyStash: vi.fn(async (..._a: unknown[]) => {}),
  dropStash: vi.fn(async (..._a: unknown[]) => {}),
  openGithubUrl: vi.fn(async (_u: string) => {}),
  fetchRepo: vi.fn(async () => {}),
  getWorktreeFiles: vi.fn(),
  mergeIntoActive: vi.fn(),
  pullBranch: vi.fn(),
  pushBranch: vi.fn(),
}));
const store = vi.hoisted(() => ({ show: vi.fn(), hide: vi.fn(), reloadStashes: vi.fn() }));

vi.mock("../ipc", () => ipc);
vi.mock("@tauri-apps/api/path", () => ({ homeDir: async () => "/Users/demo" }));
vi.mock("./store.svelte", () => ({ repoDetails: { state: h.state, ...store } }));
const openSettings = vi.hoisted(() => vi.fn(async (_s?: string) => true));
vi.mock("../stores/selection.svelte", () => ({
  openSettings: (s?: string) => openSettings(s),
  selection: {
    get repos() {
      return [{ id: 1, root: "/Users/demo/Work/acme-web", name: "acme-web", identity: null, parent: null }];
    },
  },
}));
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: () => ({ data: h.data, status: h.status }) },
}));
vi.mock("../stores/repoStates.svelte", () => ({
  repoStates: { get: () => ({ lastFetch: h.lastFetch }), },
  patchRepoState: vi.fn(async () => {}),
}));
vi.mock("../stores/jobs.svelte", () => ({ jobs: { running: () => h.fetchJob, busy: () => !!h.fetchJob } }));
vi.mock("../stores/github.svelte", () => ({
  githubStatuses: new Proxy({}, { get: () => h.ghStatus }),
  githubAuth: {
    get value() {
      return h.auth;
    },
  },
  openPrs: () => h.prs,
}));

import RepoDetails from "./RepoDetails.svelte";
import { remoteOps } from "../remote/remoteOps.svelte";

const NOW = Date.parse("2026-11-25T12:00:00Z");
const pr = (number: number, extra: any = {}) => ({
  number,
  url: `https://github.com/o/r/pull/${number}`,
  title: `Title ${number}`,
  authorLogin: "maria",
  headRef: `feat/${number}`,
  baseRef: "main",
  createdAt: "2026-11-25T09:00:00Z",
  isDraft: false,
  reviewRequested: false,
  mine: false,
  status: { kind: "ciFailed" },
  ...extra,
});
const prList = (prs: any[], extra: any = {}) => ({
  fetchedAt: "2026-11-25T11:57:00Z",
  stale: false,
  viewerLogin: "alex",
  prs,
  truncated: false,
  reviewRequestedFailed: false,
  ...extra,
});
const stats = (extra: any = {}) => ({
  version: 1,
  baseCommits: 1284,
  contributors: 7,
  gitSizeBytes: 42 * 1024 * 1024,
  remotes: [],
  ...extra,
});
const stash = (index: number, extra: any = {}) => ({
  index,
  sha: `sha${index}`,
  message: `Stash message ${index}`,
  branch: "feature_1",
  fileCount: 3,
  createdAt: Math.floor(NOW / 1000) - 2 * 3600,
  ...extra,
});
const data = (extra: any = {}) => ({
  base: { name: "main", source: "auto" },
  operation: { kind: "none" },
  localBranches: [{ name: "main" }, { name: "dev" }],
  remoteBranches: [{}, {}, {}],
  stashCount: 1,
  ...extra,
});

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
  vi.setSystemTime(NOW);
  Object.assign(h.state, { repoId: 1, stats: stats(), statsError: null, stashes: { version: 1, stashes: [] }, stashError: null });
  h.data = data();
  h.status = { kind: "fresh" };
  h.lastFetch = null;
  h.ghStatus = { state: { kind: "ok" }, stale: false };
  h.auth = { kind: "signedIn", login: "alex" };
  h.prs = prList([]);
  h.fetchJob = null;
  Object.values(ipc).forEach((f) => f.mockClear());
  Object.values(store).forEach((f) => f.mockClear());
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const mount = () => render(RepoDetails, { repoId: 1 });
const stat = (label: string) => screen.getByText(label).closest(".stat") as HTMLElement;

describe("header", () => {
  it("fetched_label_never_and_minutes", () => {
    mount();
    expect(screen.getByText("Never fetched")).toBeTruthy();
    cleanup();
    h.lastFetch = { at: new Date(NOW - 3 * 60_000).toISOString(), ok: true, auto: false, error: null };
    mount();
    expect(screen.getByText("Fetched 3 min ago")).toBeTruthy();
  });

  it("shows_name_path_and_show_hide_lifecycle", () => {
    const { unmount } = mount();
    expect(screen.getByText("acme-web")).toBeTruthy();
    expect(store.show).toHaveBeenCalledWith(1);
    unmount();
    expect(store.hide).toHaveBeenCalled();
  });

  it("path_is_tilde_shortened", async () => {
    mount();
    expect(await screen.findByText("~/Work/acme-web")).toBeTruthy();
  });

  it("reveal_calls_reveal_repo", async () => {
    mount();
    await fireEvent.click(screen.getByRole("button", { name: /Reveal in Finder/ }));
    expect(ipc.revealRepo).toHaveBeenCalledWith(1);
  });

  it("fetch_uses_panel_scope", async () => {
    const spy = vi.spyOn(remoteOps, "fetch").mockResolvedValue();
    mount();
    await fireEvent.click(screen.getByRole("button", { name: "Fetch" }));
    expect(spy).toHaveBeenCalledWith(1, "panel");
    spy.mockRestore();
  });

  it("failed_manual_fetch_shows_only_the_banner", async () => {
    const error = { kind: "network", message: "Couldn't reach origin", stderr: "boom", remote: "origin" };
    ipc.fetchRepo.mockImplementationOnce(async () => {
      // core writes lastFetch for a manual fetch before the command rejects
      h.lastFetch = { at: new Date(NOW).toISOString(), ok: false, auto: false, error };
      throw error;
    });
    const { rerender } = mount();
    await fireEvent.click(screen.getByRole("button", { name: "Fetch" }));
    await vi.advanceTimersByTimeAsync(0);
    await rerender({ repoId: 1 });
    expect(screen.getByText(/Fetch failed/)).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getAllByText(/Couldn't reach origin/)).toHaveLength(1);
  });

  it("reveal_rejection_is_caught", async () => {
    // an unhandled rejection would fail the vitest run
    ipc.revealRepo.mockRejectedValueOnce(new Error("folder missing"));
    const err = vi.spyOn(console, "error").mockImplementation(() => {});
    mount();
    await fireEvent.click(screen.getByRole("button", { name: /Reveal in Finder/ }));
    await vi.advanceTimersByTimeAsync(0);
    expect(err).toHaveBeenCalledWith("revealRepo failed", expect.any(Error));
    err.mockRestore();
  });

  it("fetch_disabled_while_running_or_unreadable", () => {
    h.fetchJob = { jobId: 1, auto: false, progress: null };
    mount();
    expect((screen.getByRole("button", { name: /Fetch/ }) as HTMLButtonElement).disabled).toBe(true);
    cleanup();
    h.fetchJob = null;
    h.status = { kind: "error", errorKind: "unreadable", message: "x" };
    mount();
    expect((screen.getByRole("button", { name: "Fetch" }) as HTMLButtonElement).disabled).toBe(true);
  });
});

describe("stats", () => {
  it("size_formatted_and_values", () => {
    mount();
    expect(within(stat("Commits on main")).getByText("1,284")).toBeTruthy();
    expect(within(stat("Contributors")).getByText("7")).toBeTruthy();
    expect(within(stat("Local branches")).getByText("2")).toBeTruthy();
    expect(within(stat("Remote branches")).getByText("3")).toBeTruthy();
    expect(within(stat("Stashes")).getByText("1")).toBeTruthy();
    expect(within(stat("Size on disk")).getByText("42 MB")).toBeTruthy();
  });

  it("stats_dash_without_base", () => {
    h.data = data({ base: null });
    h.state.stats = stats({ baseCommits: null, contributors: null });
    mount();
    expect(within(stat("Commits on base")).getByText("—")).toBeTruthy();
    expect(within(stat("Contributors")).getByText("—")).toBeTruthy();
  });

  it("stats_skeleton_while_loading", () => {
    h.state.stats = null;
    mount();
    expect(stat("Commits on main").querySelector(".skeleton")).toBeTruthy();
    expect(stat("Size on disk").querySelector(".skeleton")).toBeTruthy();
    expect(within(stat("Local branches")).getByText("2")).toBeTruthy();
  });
});

describe("pull requests", () => {
  const list = () => prList([pr(1, { reviewRequested: true }), pr(2, { mine: true }), pr(3)]);

  it("pr_tab_defaults_to_review_requested_on_reopen", async () => {
    h.prs = list();
    const first = mount();
    expect(screen.getByRole("button", { name: /Review requested/ }).getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(screen.getByRole("button", { name: /Mine/ }));
    expect(screen.getByRole("button", { name: /Mine/ }).getAttribute("aria-pressed")).toBe("true");
    first.unmount();
    mount();
    expect(screen.getByRole("button", { name: /Review requested/ }).getAttribute("aria-pressed")).toBe("true");
  });

  it("tab_labels_show_counts_and_empty_line", async () => {
    h.prs = prList([pr(2, { mine: true })]);
    mount();
    expect(screen.getByRole("button", { name: /Review requested/ }).textContent).toContain("0");
    expect(screen.getByText("No pull requests waiting for your review")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: /All/ }));
    expect(screen.getByText("#2")).toBeTruthy();
    expect(screen.getByText("feat/2 → main")).toBeTruthy();
    expect(screen.getByText("CI failed")).toBeTruthy();
  });

  it("signed_out_shows_sign_in_link", async () => {
    h.auth = { kind: "signedOut" };
    h.ghStatus = { state: { kind: "signedOut" }, stale: false };
    mount();
    expect(screen.getByText(/Sign in with gh to see pull requests/)).toBeTruthy();
    await fireEvent.click(screen.getByText("Open Settings"));
    expect(openSettings).toHaveBeenCalledWith("github");
  });

  it("no_github_and_unavailable_lines", () => {
    h.ghStatus = { state: { kind: "noGitHubRemote" }, stale: false };
    mount();
    expect(screen.getByText("Not a GitHub repository")).toBeTruthy();
    cleanup();
    h.ghStatus = { state: { kind: "unavailable", message: "Can't access o/r" }, stale: false };
    mount();
    expect(screen.getByText("Can't access o/r with alex's account")).toBeTruthy();
  });

  it("stale_shows_updated_line", () => {
    h.prs = prList([pr(1, { reviewRequested: true })], { stale: true });
    mount();
    expect(screen.getByText("Updated 3 min ago")).toBeTruthy();
  });

  it("truncated_shows_cap_line", () => {
    h.prs = prList([], { truncated: true });
    mount();
    expect(screen.getByText("Showing the 100 most recently updated")).toBeTruthy();
  });

  it("pr_row_click_opens_url", async () => {
    h.prs = prList([pr(7, { reviewRequested: true })]);
    mount();
    await fireEvent.click(screen.getByText("Title 7"));
    expect(ipc.openGithubUrl).toHaveBeenCalledWith("https://github.com/o/r/pull/7");
  });

  it("pr_row_space_and_enter_open_url", async () => {
    h.prs = prList([pr(7, { reviewRequested: true })]);
    mount();
    const row = screen.getByText("Title 7").closest(".pr")!;
    const space = new KeyboardEvent("keydown", { key: " ", bubbles: true, cancelable: true });
    row.dispatchEvent(space);
    expect(ipc.openGithubUrl).toHaveBeenCalledTimes(1);
    expect(ipc.openGithubUrl).toHaveBeenCalledWith("https://github.com/o/r/pull/7");
    expect(space.defaultPrevented).toBe(true);
    await fireEvent.keyDown(row, { key: "Enter" });
    expect(ipc.openGithubUrl).toHaveBeenCalledTimes(2);
    await fireEvent.keyDown(row, { key: "a" });
    expect(ipc.openGithubUrl).toHaveBeenCalledTimes(2);
  });
});

describe("age tickers", () => {
  it("pr_updated_label_advances_with_time", async () => {
    h.prs = prList([pr(1, { reviewRequested: true })], { stale: true });
    mount();
    expect(screen.getByText("Updated 3 min ago")).toBeTruthy();
    await vi.advanceTimersByTimeAsync(120_000);
    expect(screen.getByText("Updated 5 min ago")).toBeTruthy();
  });

  it("stash_age_advances_with_time", async () => {
    h.state.stashes = { version: 1, stashes: [stash(0)] };
    mount();
    expect(screen.getByText(/2 h ago/)).toBeTruthy();
    await vi.advanceTimersByTimeAsync(60 * 60_000);
    expect(screen.getByText(/3 h ago/)).toBeTruthy();
  });
});

describe("remotes", () => {
  it("remotes_github_badge_and_push_tooltip", () => {
    h.state.stats = stats({
      remotes: [
        { name: "origin", fetchUrl: "git@github.com:o/r.git", pushUrl: "git@github.com:me/r.git", host: "github.com", githubUrl: "https://github.com/o/r" },
        { name: "lab", fetchUrl: "https://gitlab.com/o/r.git", pushUrl: null, host: "gitlab.com", githubUrl: null },
      ],
    });
    mount();
    const origin = screen.getByText("origin").closest(".rem") as HTMLElement;
    expect(within(origin).getByText("GitHub")).toBeTruthy();
    expect(within(origin).getByText("git@github.com:o/r.git").getAttribute("title")).toBe("Push: git@github.com:me/r.git");
    const lab = screen.getByText("lab").closest(".rem") as HTMLElement;
    expect(within(lab).getByText("gitlab.com")).toBeTruthy();
    expect(within(lab).getByText("https://gitlab.com/o/r.git").getAttribute("title")).toBeNull();
  });

  it("no_remotes_line", () => {
    mount();
    expect(screen.getByText("No remotes")).toBeTruthy();
  });
});

describe("view on github", () => {
  const ghRemote = { name: "origin", fetchUrl: "git@github.com:o/r.git", pushUrl: null, host: "github.com", githubUrl: "https://github.com/o/r" };
  const labRemote = { name: "lab", fetchUrl: "https://gitlab.com/o/r.git", pushUrl: null, host: "gitlab.com", githubUrl: null };

  it("view_on_github_opens_origin", async () => {
    h.state.stats = stats({ remotes: [ghRemote] });
    mount();
    const btn = screen.getByRole("button", { name: "View on GitHub" });
    expect(btn.getAttribute("title")).toBe("https://github.com/o/r");
    expect(screen.getByRole("button", { name: /Reveal in Finder/ }).nextElementSibling).toBe(btn);
    await fireEvent.click(btn);
    expect(ipc.openGithubUrl).toHaveBeenCalledWith("https://github.com/o/r");
  });

  it("view_on_github_hidden_without_github_remote", () => {
    h.state.stats = stats({ remotes: [labRemote] });
    mount();
    expect(screen.queryByRole("button", { name: "View on GitHub" })).toBeNull();
  });

  it("view_on_github_hidden_while_stats_loading", () => {
    h.state.stats = null;
    mount();
    expect(screen.queryByRole("button", { name: "View on GitHub" })).toBeNull();
  });

  it("view_on_github_logs_open_failure", async () => {
    // an unhandled rejection would fail the vitest run
    h.state.stats = stats({ remotes: [ghRemote] });
    ipc.openGithubUrl.mockRejectedValueOnce("boom");
    const err = vi.spyOn(console, "error").mockImplementation(() => {});
    mount();
    await fireEvent.click(screen.getByRole("button", { name: "View on GitHub" }));
    await vi.advanceTimersByTimeAsync(0);
    expect(err).toHaveBeenCalledWith("openGithubUrl failed", "boom");
    err.mockRestore();
  });
});

describe("stashes", () => {
  beforeEach(() => {
    h.state.stashes = { version: 1, stashes: [stash(0), stash(1, { branch: null, fileCount: 1 })] };
  });
  const row = (n: number) => screen.getByText(`Stash message ${n}`).closest(".stash") as HTMLElement;

  it("rows_show_details_and_none_line", () => {
    mount();
    expect(within(row(0)).getByText(/stash@\{0\}/).parentElement!.textContent).toBe("stash@{0} · feature_1 · 3 files · 2 h ago");
    expect(row(1).textContent).toContain("stash@{1} · 1 file ·");
    cleanup();
    h.state.stashes = { version: 1, stashes: [] };
    mount();
    expect(screen.getByText("No stashes")).toBeTruthy();
  });

  it("apply_reloads_list", async () => {
    mount();
    await fireEvent.click(within(row(0)).getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(store.reloadStashes).toHaveBeenCalled());
    expect(ipc.applyStash).toHaveBeenCalledWith(1, 0, "sha0");
  });

  it("apply_error_inline", async () => {
    ipc.applyStash.mockRejectedValueOnce({ kind: "localChanges", message: "Commit or stash your changes first", stderr: "", remote: null });
    mount();
    await fireEvent.click(within(row(0)).getByRole("button", { name: "Apply" }));
    expect(await within(row(0)).findByText("Commit or stash your changes first")).toBeTruthy();
  });

  it("drop_confirm_then_drop_stash", async () => {
    mount();
    await fireEvent.click(within(row(1)).getByRole("button", { name: "Drop" }));
    expect(screen.getByText("Drop `Stash message 1`? Its changes are lost.")).toBeTruthy();
    expect(ipc.dropStash).not.toHaveBeenCalled();
    const dialog = screen.getByRole("dialog");
    await fireEvent.click(within(dialog).getByRole("button", { name: "Drop" }));
    await waitFor(() => expect(ipc.dropStash).toHaveBeenCalledWith(1, 1, "sha1"));
    expect(store.reloadStashes).toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("drop_confirm_focuses_cancel", async () => {
    mount();
    await fireEvent.click(within(row(1)).getByRole("button", { name: "Drop" }));
    const cancel = within(screen.getByRole("dialog")).getByRole("button", { name: "Cancel" });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
  });

  it("drop_cancel_does_nothing", async () => {
    mount();
    await fireEvent.click(within(row(1)).getByRole("button", { name: "Drop" }));
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(ipc.dropStash).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("drop_stash_list_changed_error_inline", async () => {
    ipc.dropStash.mockRejectedValueOnce({ kind: "other", message: "Stash list changed", stderr: "", remote: null });
    mount();
    await fireEvent.click(within(row(1)).getByRole("button", { name: "Drop" }));
    await fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Drop" }));
    expect(await within(row(1)).findByText("Stash list changed")).toBeTruthy();
    expect(store.reloadStashes).toHaveBeenCalled();
  });

  it("stash_actions_disabled_during_merge", () => {
    h.data = data({ operation: { kind: "merge" } });
    mount();
    for (const name of ["Apply", "Drop"]) {
      const b = within(row(0)).getByRole("button", { name }) as HTMLButtonElement;
      expect(b.disabled).toBe(true);
      expect(b.title).toBe("A merge or rebase is in progress");
    }
  });
});
