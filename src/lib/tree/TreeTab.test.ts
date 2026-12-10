// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";

const h = await vi.hoisted(async () => {
  // Reactive box: assigning `h.settings` re-renders readers, like the real store replacing its value.
  const { SvelteMap } = await import("svelte/reactivity");
  const box = new SvelteMap<string, any>();
  return {
    snaps: new Map<number, any>(),
    subs: new Set<() => void>(),
    get settings(): any {
      return box.get("settings") ?? null;
    },
    set settings(v: any) {
      box.set("settings", v);
    },
  };
});
const ipc = vi.hoisted(() => ({
  getRepoGraph: vi.fn(),
  getCommit: vi.fn(),
  getCommitFileDiff: vi.fn(() => new Promise(() => {})),
}));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/settings.svelte", () => ({
  settings: {
    get value() {
      return h.settings;
    },
  },
  onSettingsChanged: () => () => {},
}));
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: (id: number) => h.snaps.get(id) },
  onSnapshotsChanged: (fn: () => void) => {
    h.subs.add(fn);
    return () => h.subs.delete(fn);
  },
}));

import TreeTab from "./TreeTab.svelte";
import { closeTree, openTree, treeCommits } from "../stores/tree.svelte";
import { treeDetailsWidth } from "../layout/listWidth.svelte";
import { laneColor } from "./logic";

const NOW = Math.floor(Date.now() / 1000);
const c = (sha: string, parents: string[] = [], subject = `subject ${sha}`, authorName = "Alex Rus"): any => ({
  sha: sha.padEnd(40, "0"),
  parents: parents.map((p) => p.padEnd(40, "0")),
  authorName,
  authorEmail: "a@x",
  authorTime: NOW - 7200,
  subject,
});
const full = (s: string) => s.padEnd(40, "0");
const ref = (name: string, kind: string, sha: string, extra: any = {}): any => ({
  name, kind, sha: full(sha), isHead: false, upstream: null, ...extra,
});
const first = (commits: any[], refs: any[], extra: any = {}): any => ({
  commits, tips: ["t"], refs, unpushed: [], detachedHead: null, nextOffset: null, ...extra,
});
const flush = () => new Promise((r) => setTimeout(r, 0));

let repo = 100;
async function mount(pageOrError: any, props: any = {}, branch = "main") {
  repo++;
  h.snaps.set(repo, {
    repoId: repo,
    version: 1,
    data: { head: { kind: "branch", name: "main" }, localBranches: [], remoteBranches: [] },
  });
  if (pageOrError instanceof Error) ipc.getRepoGraph.mockRejectedValueOnce(pageOrError);
  else ipc.getRepoGraph.mockResolvedValueOnce(pageOrError);
  openTree(repo, branch);
  const r = render(TreeTab, { repoId: repo, name: branch, ...props });
  await flush();
  await tick();
  return r;
}
const rowOf = (sha: string) => document.querySelector(`[data-sha="${full(sha)}"]`) as HTMLElement;
const circles = (sha: string) => [...rowOf(sha).querySelectorAll("svg.graph circle")];

beforeEach(() => {
  vi.clearAllMocks();
  h.settings = { detailsPosition: "right" };
  ipc.getRepoGraph.mockReset();
  ipc.getCommit.mockImplementation(async (_r: number, sha: string) => ({
    sha, parents: [], authorName: "Alex Rus", authorEmail: "a@x", authorTime: 1, committerTime: 1,
    subject: "the subject", body: "", files: [],
  }));
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
});
afterEach(() => {
  cleanup();
  closeTree();
  vi.restoreAllMocks();
  treeDetailsWidth.value = 335;
});

describe("TreeTab", () => {
  it("TreeTab renders pills, subject, author and sha per row", async () => {
    await mount(
      first(
        [c("a", ["b"]), c("b")],
        [
          ref("main", "local", "a", { isHead: true, upstream: "origin/main" }),
          ref("origin/main", "remote", "a"),
          ref("v1.0", "tag", "b"),
        ],
      ),
    );
    const a = within(rowOf("a"));
    expect(a.getByText("subject a")).toBeTruthy();
    expect(a.getByText("main")).toBeTruthy();
    expect(a.getByText("⇄ origin")).toBeTruthy();
    expect(a.getByText("Alex Rus")).toBeTruthy();
    expect(a.getByText("AR")).toBeTruthy();
    expect(a.getByText("a000000")).toBeTruthy();
    expect(a.getByText("2 h ago")).toBeTruthy();
    expect(within(rowOf("b")).getByText("v1.0")).toBeTruthy();
    expect(within(rowOf("b")).getByText("b000000")).toBeTruthy();
    expect(rowOf("a").style.height || rowOf("a").parentElement!.style.height).toBe("28px");
    const header = screen.getByTestId("tree-header");
    expect([...header.children].map((e) => e.textContent?.trim())).toEqual([
      "Graph", "Description", "Author", "Date", "Commit",
    ]);
  });

  it("merge row draws a ring node and not-pushed row a hollow node", async () => {
    await mount(
      first([c("a", ["m"]), c("m", ["p", "q"]), c("q", ["p"]), c("p")], [ref("main", "local", "a")], {
        unpushed: [full("a")],
      }),
    );
    // not pushed: one hollow circle
    const a = circles("a");
    expect(a).toHaveLength(1);
    expect(a[0].getAttribute("fill")).toBe("var(--window)");
    expect(a[0].getAttribute("stroke")).toBe(laneColor(0));
    expect(within(rowOf("a")).getByText("↑ not pushed")).toBeTruthy();
    // merge: ring + inner dot
    const m = circles("m");
    expect(m).toHaveLength(2);
    expect(m[0].getAttribute("fill")).toBe("var(--window)");
    expect(m[0].getAttribute("stroke")).toBe(laneColor(0));
    expect(m[1].getAttribute("fill")).toBe(laneColor(0));
    // the second parent leaves the node as a curve into lane 1
    const paths = [...rowOf("m").querySelectorAll("svg.graph path")].map((p) => p.getAttribute("d"));
    expect(paths).toContain("M14,14 C14,21 28,21 28,28");
    expect(paths).toContain("M14,0 L14,14");
    // normal: filled with the lane colour
    const q = circles("q");
    expect(q).toHaveLength(1);
    expect(q[0].getAttribute("fill")).toBe(laneColor(1));
    // pass-through lane 0 is straight in row q
    const qPaths = [...rowOf("q").querySelectorAll("svg.graph path")].map((p) => p.getAttribute("d"));
    expect(qPaths).toContain("M14,0 L14,28");
    // slice width: laneCount 2 × 14 + 14
    expect(rowOf("q").querySelector("svg.graph")!.getAttribute("width")).toBe("42");
  });

  it("pass-through stays in its slot when two slots wait for the same parent", async () => {
    await mount(first([c("a", ["r"]), c("b", ["r"]), c("z"), c("r")], [ref("main", "local", "a")]));
    const paths = [...rowOf("z").querySelectorAll("svg.graph path")].map((p) => p.getAttribute("d"));
    expect(paths).toEqual(["M14,0 L14,28", "M28,0 L28,28"]);
  });

  it("clicking a row selects it in treeCommits and opens three columns", async () => {
    await mount(first([c("a", ["b"]), c("b")], [ref("main", "local", "a")]));
    expect(screen.queryByTestId("commit-details")).toBeNull();
    await fireEvent.click(within(rowOf("b")).getByText("subject b"));
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("b")));
    await tick();
    expect(rowOf("b").classList.contains("selected")).toBe(true);
    expect(rowOf("a").classList.contains("selected")).toBe(false);
    expect(screen.getByTestId("commit-details")).toBeTruthy();
    expect(screen.getByTestId("commit-diff")).toBeTruthy();
  });

  it("header_keeps_author_when_selected", async () => {
    await mount(first([c("a", ["b"]), c("b")], [ref("main", "local", "a")]));
    await fireEvent.click(within(rowOf("b")).getByText("subject b"));
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("b")));
    await tick();
    const header = screen.getByTestId("tree-header");
    expect([...header.children].map((e) => e.textContent?.trim())).toEqual([
      "Graph", "Description", "Author", "Date", "Commit",
    ]);
    expect(rowOf("b").classList.contains("compact")).toBe(false);
    expect(within(rowOf("b")).getByText("Alex Rus")).toBeTruthy();
  });

  it("arrow_down_selects_next_row", async () => {
    await mount(first([c("a", ["b"]), c("b")], [ref("main", "local", "a")]));
    await fireEvent.click(within(rowOf("a")).getByText("subject a"));
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("a")));
    await fireEvent.keyDown(screen.getByTestId("tree-tab"), { key: "ArrowDown" });
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("b")));
  });

  it("row_click_keeps_keys_on_tab", async () => {
    await mount(first([c("a", ["b"]), c("b")], [ref("main", "local", "a")]));
    const root = screen.getByTestId("tree-tab");
    rowOf("a").focus();
    await fireEvent.click(within(rowOf("a")).getByText("subject a"));
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("a")));
    expect(document.activeElement).toBe(root);
    await fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("b")));
    expect(document.activeElement).toBe(root);
  });

  it("arrow_key_moves_focus_from_row_to_tab", async () => {
    await mount(first([c("a", ["b"]), c("b")], [ref("main", "local", "a")]));
    rowOf("a").focus();
    await fireEvent.keyDown(rowOf("a"), { key: "ArrowDown" });
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("a")));
    expect(document.activeElement).toBe(screen.getByTestId("tree-tab"));
  });

  it("step_buttons_select_and_disable_at_ends", async () => {
    await mount(first([c("a", ["b"]), c("b")], [ref("main", "local", "a")]));
    await fireEvent.click(within(rowOf("a")).getByText("subject a"));
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("a")));
    await tick();
    const btn = (name: string) =>
      within(screen.getByTestId("drawer-header")).getByRole("button", { name }) as HTMLButtonElement;
    expect(btn("Previous commit").disabled).toBe(true);
    expect(btn("Next commit").disabled).toBe(false);
    await fireEvent.click(btn("Next commit"));
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("b")));
    await tick();
    expect(document.activeElement).toBe(screen.getByTestId("tree-tab"));
    expect(btn("Next commit").disabled).toBe(true);
    expect(btn("Previous commit").disabled).toBe(false);
    await fireEvent.click(btn("Previous commit"));
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("a")));
  });

  it("header_close_returns_focus_to_tab", async () => {
    await mount(first([c("a", ["b"]), c("b")], [ref("main", "local", "a")]));
    await fireEvent.click(within(rowOf("b")).getByText("subject b"));
    await waitFor(() => expect(screen.queryByTestId("drawer-backdrop")).not.toBeNull());
    const close = within(screen.getByTestId("drawer-header")).getByRole("button", { name: "Close details" });
    close.focus();
    await fireEvent.click(close);
    await tick();
    expect(screen.queryByTestId("commit-drawer")).toBeNull();
    expect(screen.queryByTestId("drawer-backdrop")).toBeNull();
    expect(document.activeElement).toBe(screen.getByTestId("tree-tab"));
  });

  it("drawer_bottom_from_setting", async () => {
    h.settings = { detailsPosition: "bottom" };
    await mount(first([c("a", ["b"]), c("b")], [ref("main", "local", "a")]));
    await fireEvent.click(within(rowOf("b")).getByText("subject b"));
    await waitFor(() => expect(screen.queryByTestId("commit-drawer")).not.toBeNull());
    expect(screen.getByTestId("commit-drawer").classList.contains("bottom")).toBe(true);
  });

  it("focus chip dims rows outside the focus set", async () => {
    await mount(
      first(
        [c("x", ["b"]), c("a", ["b"]), c("b")],
        [ref("main", "local", "a"), ref("dev", "local", "x")],
      ),
    );
    const toolbar = within(screen.getByTestId("tree-toolbar"));
    expect(rowOf("a").classList.contains("dim")).toBe(false);
    await fireEvent.click(toolbar.getByRole("button", { name: "dev" }));
    await tick();
    expect(toolbar.getByRole("button", { name: "dev" }).getAttribute("aria-pressed")).toBe("true");
    expect(rowOf("x").classList.contains("dim")).toBe(false);
    expect(rowOf("b").classList.contains("dim")).toBe(false);
    expect(rowOf("a").classList.contains("dim")).toBe(true);
    // clicking again clears focus
    await fireEvent.click(toolbar.getByRole("button", { name: "dev" }));
    await tick();
    expect(rowOf("a").classList.contains("dim")).toBe(false);
  });

  it("focusing the same branch again scrolls to it again", async () => {
    const commits = [c("x", ["b"]), ...Array.from({ length: 98 }, (_, i) => c(`m${i}`, [i === 97 ? "b" : `m${i + 1}`])), c("b")];
    // dev's tip is row 60
    commits.splice(60, 0, c("d", ["b"]));
    await mount(first(commits, [ref("main", "local", "x"), ref("dev", "local", "d")]));
    const scroller = document.querySelector(".scroller") as HTMLElement;
    const toolbar = within(screen.getByTestId("tree-toolbar"));
    const centered = 60 * 28 - (600 - 28) / 2;
    await fireEvent.click(toolbar.getByRole("button", { name: "dev" }));
    await tick();
    expect(scroller.scrollTop).toBe(centered);
    scroller.scrollTop = 0;
    await fireEvent.scroll(scroller);
    await fireEvent.click(toolbar.getByRole("button", { name: "dev" }));
    await tick();
    await fireEvent.click(toolbar.getByRole("button", { name: "dev" }));
    await tick();
    expect(scroller.scrollTop).toBe(centered);
  });

  it("empty and error states", async () => {
    await mount(first([], []));
    expect(screen.getByText("No commits yet")).toBeTruthy();
    cleanup();
    closeTree();

    await mount(new Error("boom"));
    const alert = screen.getByRole("alert");
    expect(alert.textContent).toContain("boom");
    expect(screen.queryByText("No commits yet")).toBeNull();
    let resolve!: (v: any) => void;
    ipc.getRepoGraph.mockReturnValueOnce(new Promise((r) => (resolve = r)));
    await fireEvent.click(within(alert).getByRole("button", { name: "Retry" }));
    await tick();
    expect(screen.getByText("Loading…")).toBeTruthy();
    resolve(first([c("a")], [ref("main", "local", "a")]));
    await flush();
    await tick();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText("Loading…")).toBeNull();
    expect(within(rowOf("a")).getByText("subject a")).toBeTruthy();
  });

  it("stale graph shows a Refresh line that reloads it", async () => {
    await mount(first([c("a", ["b"]), c("b")], [ref("main", "local", "a")]));
    expect(screen.queryByTestId("tree-stale")).toBeNull();
    await fireEvent.click(within(rowOf("b")).getByText("subject b"));
    await waitFor(() => expect(treeCommits.selectedCommit).toBe(full("b")));
    h.snaps.set(repo, {
      repoId: repo,
      version: 2,
      data: { head: { kind: "branch", name: "main" }, localBranches: [{ name: "main", tipSha: full("n") }], remoteBranches: [] },
    });
    h.subs.forEach((fn) => fn());
    await tick();
    const line = screen.getByTestId("tree-stale");
    expect(line.textContent).toContain("Graph changed");
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(1);
    ipc.getRepoGraph.mockResolvedValueOnce(first([c("n", ["a"]), c("a", ["b"]), c("b")], [ref("main", "local", "n")]));
    await fireEvent.click(within(line).getByRole("button", { name: "Refresh" }));
    await flush();
    await tick();
    expect(ipc.getRepoGraph).toHaveBeenCalledTimes(2);
    expect(screen.queryByTestId("tree-stale")).toBeNull();
    expect(within(rowOf("n")).getByText("subject n")).toBeTruthy();
    expect(treeCommits.selectedCommit).toBe(full("b"));
  });

  it("PR pill shows when prFor returns a number", async () => {
    const prFor = vi.fn((b: string) => (b === "feat" ? 12 : null));
    await mount(
      first(
        [c("a", ["b"]), c("b")],
        [ref("feat", "local", "a", { upstream: "origin/feat" }), ref("origin/feat", "remote", "b"), ref("main", "local", "b")],
      ),
      { prFor },
    );
    const local = within(rowOf("a")).getByText("feat").closest(".ref")!;
    expect(local.nextElementSibling?.textContent?.trim()).toBe("#12 open");
    const remote = within(rowOf("b")).getByText("origin/feat").closest(".ref")!;
    expect(remote.nextElementSibling?.textContent?.trim()).toBe("#12 open");
    expect(within(rowOf("b")).getAllByText("#12 open")).toHaveLength(1);
    expect(prFor).toHaveBeenCalledWith("main");
  });
});
