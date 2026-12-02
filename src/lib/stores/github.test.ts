import { beforeEach, describe, expect, it, vi } from "vitest";
import type { GitHubRepoStatus } from "../generated/GitHubRepoStatus";

const handlers = new Map<string, (e: { payload: unknown }) => void>();
let statusSnapshot: GitHubRepoStatus[] = [];

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, h: (e: { payload: unknown }) => void) => {
    handlers.set(name, h);
    return () => handlers.delete(name);
  }),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn((cmd: string) => {
    if (cmd === "get_github_auth")
      return Promise.resolve({ kind: "signedOut" });
    if (cmd === "get_github_statuses") return Promise.resolve(statusSnapshot);
    if (cmd === "get_github_health")
      return Promise.resolve({
        lastSuccessAt: null,
        lastError: null,
        pausedUntil: null,
      });
    return Promise.resolve(null);
  }),
}));

const branch = (checks: "none" | "passed" | "running" | "failed") => ({
  pr: null,
  checks,
  merged: false,
});
const status = (
  repoId: number,
  state: GitHubRepoStatus["state"],
  branches: GitHubRepoStatus["branches"],
): GitHubRepoStatus => ({
  repoId,
  fetchedAt: null,
  state,
  stale: false,
  repo: null,
  branches,
});
const emit = (name: string, payload: unknown) =>
  handlers.get(name)!({ payload });

describe("github store", () => {
  beforeEach(async () => {
    handlers.clear();
    vi.resetModules();
    const { initGitHub } = await import("./github.svelte");
    await initGitHub();
  });

  it("status_store_replaces_per_repo", async () => {
    const { branchGitHub } = await import("./github.svelte");
    emit(
      "github-status",
      status(1, { kind: "ok" }, { a: branch("passed"), b: branch("failed") }),
    );
    emit("github-status", status(2, { kind: "ok" }, { a: branch("running") }));
    emit("github-status", status(1, { kind: "ok" }, { a: branch("failed") }));
    expect(branchGitHub(1, "a")?.checks).toBe("failed");
    expect(branchGitHub(1, "b")).toBeNull();
    expect(branchGitHub(2, "a")?.checks).toBe("running");
  });

  it("signed_out_clears_branches", async () => {
    const { branchGitHub, repoGitHubState } = await import("./github.svelte");
    emit("github-status", status(3, { kind: "ok" }, { a: branch("passed") }));
    expect(branchGitHub(3, "a")).not.toBeNull();
    emit("github-status", status(3, { kind: "signedOut" }, {}));
    expect(branchGitHub(3, "a")).toBeNull();
    expect(repoGitHubState(3)).toBe("signedOut");
    expect(repoGitHubState(99)).toBeNull();
  });

  it("folder_worst_order", async () => {
    const { folderWorst } = await import("./github.svelte");
    emit(
      "github-status",
      status(
        4,
        { kind: "ok" },
        { p: branch("passed"), r: branch("running"), f: branch("failed") },
      ),
    );
    expect(folderWorst(4, ["p", "r", "f"])).toBe("failed");
    expect(folderWorst(4, ["p", "r"])).toBe("running");
    expect(folderWorst(4, ["p", "missing"])).toBe("passed");
  });

  it("commit_checks_merge_changes", async () => {
    const { commitChecks } = await import("./github.svelte");
    expect(commitChecks(5, "aaa")).toBeUndefined();
    emit("commit-checks", {
      repoId: 5,
      changes: { aaa: "running", bbb: "passed" },
    });
    emit("commit-checks", { repoId: 5, changes: { aaa: "failed" } });
    expect(commitChecks(5, "aaa")).toBe("failed");
    expect(commitChecks(5, "bbb")).toBe("passed");
    expect(commitChecks(6, "bbb")).toBeUndefined();
  });

  it("leaving_signed_in_clears_checks_and_prs", async () => {
    const { commitChecks, openPrs } = await import("./github.svelte");
    emit("github-auth", { kind: "signedIn", login: "me" });
    emit("commit-checks", { repoId: 8, changes: { aaa: "passed" } });
    emit("open-prs", {
      repoId: 8,
      list: {
        fetchedAt: "2026-11-20T10:00:00Z",
        stale: false,
        viewerLogin: "me",
        prs: [],
        truncated: false,
      },
    });
    emit("github-auth", { kind: "signedIn", login: "me" });
    expect(commitChecks(8, "aaa")).toBe("passed");
    expect(openPrs(8)).not.toBeNull();
    emit("github-auth", { kind: "signedOut" });
    expect(commitChecks(8, "aaa")).toBeUndefined();
    expect(openPrs(8)).toBeNull();
  });

  const prList = {
    fetchedAt: "2026-11-20T10:00:00Z",
    stale: false,
    viewerLogin: "me",
    prs: [],
    truncated: false,
  };

  it("account_switch_clears_checks_and_prs", async () => {
    const { commitChecks, openPrs } = await import("./github.svelte");
    emit("github-auth", { kind: "signedIn", login: "me" });
    emit("commit-checks", { repoId: 8, changes: { aaa: "passed" } });
    emit("open-prs", { repoId: 8, list: prList });
    expect(commitChecks(8, "aaa")).toBe("passed");
    emit("github-auth", { kind: "signedIn", login: "other" });
    expect(commitChecks(8, "aaa")).toBeUndefined();
    expect(openPrs(8)).toBeNull();
  });

  it("removed_repo_pruned", async () => {
    const { commitChecks, openPrs, githubStatuses } = await import(
      "./github.svelte"
    );
    emit("github-status", status(1, { kind: "ok" }, {}));
    emit("github-status", status(2, { kind: "ok" }, {}));
    emit("commit-checks", { repoId: 2, changes: { aaa: "passed" } });
    emit("open-prs", { repoId: 2, list: prList });
    emit("repos-changed", [{ id: 1 }, { id: 2 }]);
    emit("repos-changed", [{ id: 1 }]);
    expect(githubStatuses[2]).toBeUndefined();
    expect(commitChecks(2, "aaa")).toBeUndefined();
    expect(openPrs(2)).toBeNull();
    expect(githubStatuses[1]).toBeDefined();
  });

  it("snapshot_repo_pruned_on_first_removal", async () => {
    statusSnapshot = [status(41, { kind: "ok" }, {}), status(42, { kind: "ok" }, {})];
    handlers.clear();
    vi.resetModules();
    const { initGitHub, githubStatuses } = await import("./github.svelte");
    await initGitHub();
    statusSnapshot = [];
    expect(githubStatuses[42]).toBeDefined();
    emit("repos-changed", [{ id: 41 }]);
    expect(githubStatuses[42]).toBeUndefined();
    expect(githubStatuses[41]).toBeDefined();
  });

  it("new_repo_not_pruned_before_listed", async () => {
    const { commitChecks, openPrs, githubStatuses } = await import(
      "./github.svelte"
    );
    emit("repos-changed", [{ id: 30 }]);
    emit("github-status", status(31, { kind: "ok" }, {}));
    emit("commit-checks", { repoId: 31, changes: { aaa: "passed" } });
    emit("open-prs", { repoId: 31, list: prList });
    emit("repos-changed", [{ id: 30 }]);
    expect(githubStatuses[31]).toBeDefined();
    expect(commitChecks(31, "aaa")).toBe("passed");
    expect(openPrs(31)).not.toBeNull();
  });

  it("open_prs_replaced", async () => {
    const { openPrs } = await import("./github.svelte");
    expect(openPrs(7)).toBeNull();
    const list = (n: number) => ({
      fetchedAt: "2026-11-20T10:00:00Z",
      stale: false,
      viewerLogin: "me",
      prs: Array.from({ length: n }, () => ({})),
      truncated: false,
    });
    emit("open-prs", { repoId: 7, list: list(2) });
    emit("open-prs", { repoId: 7, list: list(1) });
    expect(openPrs(7)?.prs).toHaveLength(1);
  });
});

describe("initGitHub", () => {
  it("init_github_is_idempotent", async () => {
    handlers.clear();
    vi.resetModules();
    const { listen } = await import("@tauri-apps/api/event");
    const { initGitHub } = await import("./github.svelte");
    vi.mocked(listen).mockClear();
    const p1 = initGitHub();
    const p2 = initGitHub();
    expect(p2).toBe(p1);
    await Promise.all([p1, p2]);
    await initGitHub();
    const auth = vi.mocked(listen).mock.calls.filter(([name]) => name === "github-auth");
    expect(auth).toHaveLength(1);
  });
});

describe("seedOpenPrs", () => {
  it("seed_open_prs_never_overwrites_event_list", async () => {
    handlers.clear();
    vi.resetModules();
    const { initGitHub, openPrs, seedOpenPrs } = await import("./github.svelte");
    await initGitHub();
    const list = (n: number) => ({ fetchedAt: null, stale: false, viewerLogin: "a", prs: [], truncated: false, n });
    seedOpenPrs(9, list(1) as never);
    expect((openPrs(9) as never as { n: number }).n).toBe(1);
    emit("open-prs", { repoId: 9, list: list(2) });
    seedOpenPrs(9, list(3) as never);
    expect((openPrs(9) as never as { n: number }).n).toBe(2);
    seedOpenPrs(10, null);
    expect(openPrs(10)).toBeNull();
  });
});
