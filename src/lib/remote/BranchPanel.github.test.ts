// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  snap: null as any,
  gh: null as any,
  ghState: "ok" as string | null,
  checks: {} as Record<string, string>,
  repos: [{ id: 1, name: "repo", parent: null }] as any[],
  ghIds: new Set<number>(),
  meta: null as any,
}));
const ipc = vi.hoisted(() => ({
  getWorktreeFiles: vi.fn(),
  getRepoGraph: vi.fn(),
  getCommit: vi.fn(),
  getCommitFileDiff: vi.fn(() => new Promise(() => {})),
  getBranchHistory: vi.fn(),
  getFileDiff: vi.fn(() => new Promise(() => {})),
  detectGenerators: vi.fn(async () => ({ claude: null, codex: null })),
  getRemoteNames: vi.fn(async () => ["origin"]),
  getOperationInfo: vi.fn(),
  setGithubInterest: vi.fn(async (_id: number, _i: any) => {}),
  clearGithubInterest: vi.fn(async (_id: number) => {}),
  openGithubUrl: vi.fn(async (_u: string) => {}),
  createPrUrl: vi.fn(async (_id: number, _b: string) => "https://github.com/o/r/compare/main...a?expand=1"),
}));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: () => h.snap },
  onSnapshotsChanged: () => () => {},
}));
vi.mock("../stores/settings.svelte", () => ({
  settings: { value: null },
  onSettingsChanged: () => () => {},
}));
vi.mock("../stores/repoStates.svelte", () => ({ repoStates: { get: () => undefined } }));
vi.mock("../stores/selection.svelte", () => ({
  selection: {
    get repos() {
      return h.repos;
    },
  },
}));
vi.mock("../stores/github.svelte", () => ({
  branchGitHub: (id: number) => (h.ghIds.add(id), h.gh),
  repoGitHubState: (id: number) => (h.ghIds.add(id), h.ghState),
  commitChecks: (id: number, sha: string) => (h.ghIds.add(id), h.checks[sha]),
  githubRepo: (id: number) => (h.ghIds.add(id), h.meta),
}));

import BranchPanel from "./BranchPanel.svelte";
import { branchView, openBranch, setTab } from "../stores/branchView.svelte";

const sha = (s: string) => s.padEnd(40, "0");
const cm = (s: string) => ({ sha: sha(s), parents: [], authorName: "A", authorTime: 1, subject: `subject ${s}` });
const grp = (kind: string, shas: string[]) => ({ kind, total: shas.length, commits: shas.map(cm) });
const pr = (state: string, isDraft = false) => ({
  pr: { number: 12, url: "https://github.com/o/r/pull/12", title: "t", state: { kind: state }, isDraft, headSha: "x", baseRef: "main" },
  checks: "none",
  merged: state === "merged",
});
const snap: any = {
  head: { kind: "branch", name: "feat" },
  operation: { kind: "none" },
  base: null,
  localBranches: [
    { name: "feat", tipSha: "f1", upstream: null },
    { name: "a", tipSha: "a1", upstream: null },
  ],
  remoteBranches: [],
  worktree: { changedPaths: 0 },
};
const groups = [grp("notPushed", ["a1"]), grp("notPulled", ["c1"]), grp("pushed", ["d1", "e1"])];

async function mount(branch = "a") {
  ipc.getBranchHistory.mockResolvedValue({ version: 1, groups, nextCursor: null });
  openBranch(1, branch);
  const r = render(BranchPanel, { repoId: 1, name: branch });
  await waitFor(() => expect(screen.getAllByTestId("group-title").length).toBeGreaterThan(0));
  return r;
}
const dotOf = (s: string) => screen.getByText(`subject ${s}`).closest(".cm")!.querySelector(".dot")!;
const lastInterest = () => ipc.setGithubInterest.mock.calls.at(-1) as any[] | undefined;

beforeEach(() => {
  vi.clearAllMocks();
  h.snap = { repoId: 1, version: 1, data: snap };
  h.gh = null;
  h.ghState = "ok";
  h.checks = {};
  h.repos = [{ id: 1, name: "repo", parent: null }];
  h.ghIds.clear();
  h.meta = null;
  ipc.getWorktreeFiles.mockResolvedValue({ version: 1, files: [] });
});
afterEach(cleanup);

describe("header PR button", () => {
  // Branch "a" pushed to origin/a; the base is known, so a compare URL can be built.
  const pushed = (upstream: string | null = "refs/remotes/origin/a") => ({
    ...snap,
    base: { name: "main" },
    localBranches: [
      { name: "main", tipSha: "m1", upstream: null },
      { name: "a", tipSha: "a1", upstream: upstream ? { refName: upstream, ahead: 0, behind: 0 } : null },
    ],
  });
  beforeEach(() => {
    h.meta = { owner: "o", name: "r", parent: null };
    h.snap = { repoId: 1, version: 1, data: pushed() };
  });

  it("create_pr_opens_compare_page", async () => {
    await mount();
    await fireEvent.click(screen.getByRole("button", { name: "Create PR" }));
    expect(ipc.createPrUrl).toHaveBeenCalledWith(1, "a");
    await waitFor(() => expect(ipc.openGithubUrl).toHaveBeenCalledWith("https://github.com/o/r/compare/main...a?expand=1"));
  });

  it("create_pr_disabled_until_pushed", async () => {
    h.snap = { repoId: 1, version: 1, data: pushed(null) };
    await mount();
    const b = screen.getByRole("button", { name: "Create PR" }) as HTMLButtonElement;
    expect(b.disabled).toBe(true);
    expect(b.title).toBe("Publish the branch first");
  });

  it("open_pr_replaces_create", async () => {
    h.gh = pr("open");
    await mount();
    expect(screen.queryByRole("button", { name: "Create PR" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "PR #12" }));
    expect(ipc.openGithubUrl).toHaveBeenCalledWith("https://github.com/o/r/pull/12");
  });

  it("hidden_unless_github_ok_or_base_known", async () => {
    h.ghState = "signedOut";
    const r = await mount();
    expect(screen.queryByRole("button", { name: "Create PR" })).toBeNull();
    r.unmount();
    h.ghState = "ok";
    h.snap = { repoId: 1, version: 1, data: { ...pushed(), base: null } };
    await mount();
    expect(screen.queryByRole("button", { name: "Create PR" })).toBeNull();
  });

  it("worktree_creates_pr_on_parent", async () => {
    h.repos = [{ id: 1, name: "repo", parent: null }, { id: 2, name: "wt", parent: 1 }];
    h.snap = { repoId: 2, version: 1, data: pushed() };
    ipc.getBranchHistory.mockResolvedValue({ version: 1, groups, nextCursor: null });
    openBranch(2, "a");
    render(BranchPanel, { repoId: 2, name: "a" });
    await fireEvent.click(await screen.findByRole("button", { name: "Create PR" }));
    expect(ipc.createPrUrl).toHaveBeenCalledWith(1, "a");
  });
});

describe("BranchPanel github", () => {
  it("child_uses_parent_github_data", async () => {
    h.repos = [{ id: 1, name: "repo", parent: null }, { id: 2, name: "wt", parent: 1 }];
    h.snap = { repoId: 2, version: 1, data: snap };
    h.gh = pr("open");
    ipc.getBranchHistory.mockResolvedValue({ version: 1, groups, nextCursor: null });
    openBranch(2, "a");
    render(BranchPanel, { repoId: 2, name: "a" });
    await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalled());
    expect(lastInterest()![0]).toBe(1);
    expect([...h.ghIds]).toEqual([1]);
  });

  it("history_dots_only_remote_groups", async () => {
    // The Not pushed SHA is never asked, so the store has no state for it.
    h.checks = { [sha("d1")]: "passed", [sha("c1")]: "failed", [sha("e1")]: "running" };
    await mount();
    expect(dotOf("a1").classList.contains("ci-none")).toBe(true);
    expect(dotOf("c1").classList.contains("ci-fail")).toBe(true);
    expect(dotOf("d1").classList.contains("ci-pass")).toBe(true);
    expect(dotOf("e1").classList.contains("ci-run")).toBe(true);
    await waitFor(() => expect(lastInterest()?.[1].history.shas).toHaveLength(3));
    expect(lastInterest()![1]).toEqual({
      history: { branch: "a", shas: [sha("c1"), sha("d1"), sha("e1")] },
      repoDetails: false,
    });
  });

  it("separator_only_for_open_pr", async () => {
    h.gh = pr("open");
    const r = await mount();
    const openBtn = screen.getByRole("button", { name: "#12 open" });
    expect(openBtn.querySelectorAll("svg").length).toBe(2);
    expect(openBtn.textContent).not.toContain("↗");
    r.unmount();
    h.gh = pr("open", true);
    const r2 = await mount();
    await fireEvent.click(screen.getByRole("button", { name: "#12 draft" }));
    expect(ipc.openGithubUrl).toHaveBeenCalledWith("https://github.com/o/r/pull/12");
    r2.unmount();
    h.gh = pr("merged");
    await mount();
    expect(screen.queryByRole("button", { name: /#12/ })).toBeNull();
  });

  it("interest_set_and_cleared_on_selection_change", async () => {
    const r = await mount("feat");
    await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalled());
    expect(lastInterest()![0]).toBe(1);
    ipc.clearGithubInterest.mockClear();
    setTab("changes");
    await waitFor(() => expect(ipc.clearGithubInterest).toHaveBeenCalledWith(1));
    ipc.setGithubInterest.mockClear();
    setTab("history");
    await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalled());
    ipc.clearGithubInterest.mockClear();
    r.unmount();
    expect(ipc.clearGithubInterest).toHaveBeenCalledWith(1);
  });

  it("history_dots_grey_unless_repo_state_ok", async () => {
    h.checks = { [sha("d1")]: "passed", [sha("c1")]: "failed" };
    h.ghState = "signedOut";
    await mount();
    expect(dotOf("c1").classList.contains("ci-none")).toBe(true);
    expect(dotOf("d1").classList.contains("ci-none")).toBe(true);
  });

  it("no_interest_unless_repo_state_ok", async () => {
    h.ghState = "signedOut";
    await mount();
    expect(ipc.setGithubInterest).not.toHaveBeenCalled();
  });

  describe("stable interest", () => {
    // Re-opening the branch nulls the history and reloads it (like a page load).
    it("same_shas_reload_does_not_flap", async () => {
      await mount();
      await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalledTimes(1));
      ipc.getBranchHistory.mockResolvedValue({ version: 1, groups: structuredClone(groups), nextCursor: null });
      openBranch(1, "a");
      await new Promise((r) => setTimeout(r, 20));
      expect(ipc.getBranchHistory.mock.calls.length).toBeGreaterThan(1);
      expect(ipc.setGithubInterest).toHaveBeenCalledTimes(1);
      expect(ipc.clearGithubInterest).not.toHaveBeenCalled();
    });

    it("history_for_tracks_loaded_branch", async () => {
      await mount("a");
      expect(branchView.historyFor).toEqual({ repoId: 1, name: "a" });
      let release!: (v: unknown) => void;
      ipc.getBranchHistory.mockReturnValue(new Promise((res) => (release = res)));
      openBranch(1, "feat");
      expect(branchView.historyFor).toBeNull();
      release({ version: 1, groups, nextCursor: null });
      await waitFor(() => expect(branchView.historyFor).toEqual({ repoId: 1, name: "feat" }));
    });

    it("history_interest_waits_for_matching_branch", async () => {
      h.snap = {
        repoId: 1,
        version: 1,
        data: { ...snap, localBranches: [...snap.localBranches, { name: "b", tipSha: "b1", upstream: null }] },
      };
      const r = await mount("a");
      await waitFor(() => expect(lastInterest()?.[1].history.branch).toBe("a"));
      const aShas = new Set(lastInterest()![1].history.shas as string[]);
      let release!: (v: unknown) => void;
      ipc.getBranchHistory.mockReturnValue(new Promise((res) => (release = res)));
      // The prop can change before the store reopens: history still belongs to "a".
      await r.rerender({ repoId: 1, name: "b" });
      await new Promise((res) => setTimeout(res, 10));
      openBranch(1, "b");
      await new Promise((res) => setTimeout(res, 10));
      const forB = () => ipc.setGithubInterest.mock.calls.filter((c: any[]) => c[1].history.branch === "b");
      expect(forB()).toHaveLength(0);
      release({ version: 1, groups: [grp("pushed", ["b1"])], nextCursor: null });
      await waitFor(() => expect(forB()).toHaveLength(1));
      expect(forB()[0][1].history.shas).toEqual([sha("b1")]);
      for (const c of forB()) for (const s of c[1].history.shas) expect(aShas.has(s)).toBe(false);
    });

    it("changed_shas_set_once_no_clear", async () => {
      await mount();
      await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalledTimes(1));
      ipc.getBranchHistory.mockResolvedValue({
        version: 1,
        groups: [grp("pushed", ["z9"])],
        nextCursor: null,
      });
      openBranch(1, "a");
      await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalledTimes(2));
      expect(lastInterest()![1].history.shas).toEqual([sha("z9")]);
      expect(ipc.clearGithubInterest).not.toHaveBeenCalled();
    });

    it("unmount_and_tab_change_clear_once", async () => {
      const r = await mount("feat");
      await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalledTimes(1));
      setTab("changes");
      await waitFor(() => expect(ipc.clearGithubInterest).toHaveBeenCalledTimes(1));
      r.unmount();
      expect(ipc.clearGithubInterest).toHaveBeenCalledTimes(1);
    });

    it("unmount_clears_once", async () => {
      const r = await mount();
      await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalledTimes(1));
      r.unmount();
      expect(ipc.clearGithubInterest).toHaveBeenCalledTimes(1);
    });

    it("repo_switch_clears_once", async () => {
      const r = await mount();
      await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalledTimes(1));
      await r.rerender({ repoId: 2, name: "a" });
      await waitFor(() => expect(ipc.clearGithubInterest).toHaveBeenCalledTimes(1));
      expect(ipc.clearGithubInterest).toHaveBeenCalledWith(1);
    });
  });
});

describe("tree tab github", () => {
  const full = (s: string) => sha(s);
  const tc = (s: string, parents: string[] = []) => ({
    sha: full(s),
    parents: parents.map(full),
    authorName: "A",
    authorEmail: "a@x",
    authorTime: 1,
    subject: `subject ${s}`,
  });
  const page = () => ({
    commits: [tc("a1", ["c1"]), tc("c1", ["d1"]), tc("d1")],
    tips: ["t"],
    refs: [{ name: "a", kind: "local", sha: full("a1"), isHead: false, upstream: null }],
    unpushed: [full("a1")],
    detachedHead: null,
    nextOffset: null,
  });
  async function mountTree(branch = "a") {
    ipc.getRepoGraph.mockResolvedValue(page());
    openBranch(1, branch);
    setTab("tree");
    const r = render(BranchPanel, { repoId: 1, name: branch });
    await waitFor(() => expect(screen.getByText("subject d1")).toBeTruthy());
    return r;
  }
  beforeEach(() => {
    ipc.getRepoGraph.mockReset();
    ipc.getCommit.mockImplementation(async (_r: number, s: string) => ({
      sha: s, parents: [], authorName: "A", authorEmail: "a@x", authorTime: 1, committerTime: 1, subject: "x", body: "", files: [],
    }));
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
  });

  it("tree tab sets interest for visible remote shas only", async () => {
    await mountTree();
    await waitFor(() => expect(lastInterest()?.[1].history.shas.length).toBeGreaterThan(0));
    expect(lastInterest()![0]).toBe(1);
    expect(lastInterest()![1]).toEqual({
      history: { branch: "a", shas: [full("c1"), full("d1")] },
      repoDetails: false,
    });
  });

  it("leaving tree clears the interest", async () => {
    await mountTree("feat");
    await waitFor(() => expect(ipc.setGithubInterest).toHaveBeenCalled());
    ipc.clearGithubInterest.mockClear();
    setTab("changes");
    await waitFor(() => expect(ipc.clearGithubInterest).toHaveBeenCalledWith(1));
  });

  it("prFor returns the open PR number", async () => {
    h.gh = pr("open");
    await mountTree();
    await waitFor(() => expect(screen.getAllByText("#12 open").length).toBeGreaterThan(0));
  });
});
