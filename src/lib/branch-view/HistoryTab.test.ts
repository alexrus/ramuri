// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { createRawSnippet, tick } from "svelte";

const h = vi.hoisted(() => ({ snap: null as any, settings: null as any }));
const ipc = vi.hoisted(() => ({
  getWorktreeFiles: vi.fn(),
  getBranchHistory: vi.fn(),
  getFileDiff: vi.fn(() => new Promise(() => {})),
  getCommit: vi.fn(),
  getCommitFileDiff: vi.fn(),
  detectGenerators: vi.fn(async () => ({ claude: null, codex: null })),
}));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/snapshots.svelte", () => ({
  snapshots: { get: () => h.snap },
  onSnapshotsChanged: () => () => {},
}));
vi.mock("../stores/settings.svelte", () => ({
  settings: {
    get value() {
      return h.settings;
    },
  },
  onSettingsChanged: () => () => {},
}));
vi.mock("../stores/selection.svelte", () => ({ selection: { repos: [{ id: 1, name: "repo" }] } }));

import HistoryTab from "./HistoryTab.svelte";
import { branchView, commitGroups, openBranch } from "../stores/branchView.svelte";
import { historyDetailsWidth, historyListWidth } from "../layout/listWidth.svelte";

const snapData: any = {
  head: { kind: "branch", name: "feat" },
  base: null,
  localBranches: [{ name: "a", tipSha: "a1", upstream: null }],
  remoteBranches: [],
  worktree: { changedPaths: 0 },
};
const cm = (sha: string, subject = `subject ${sha}`) => ({
  sha: sha.padEnd(40, "0"),
  parents: [],
  authorName: "Alex",
  authorTime: Math.floor(Date.now() / 1000) - 7200,
  subject,
});
const grp = (kind: string, n: number, shas: string[]) => ({
  kind,
  total: n,
  commits: shas.map((s) => cm(s)),
});
const diffOf = (path: string): any => ({
  oldPath: path, newPath: path, status: "M", binary: false, binarySize: null, submodule: null,
  modeChange: null, hunks: [], lineCount: 0, tooLarge: false,
});
/** Files are paths (group 0) or `[path, group]`. */
const info = (sha: string, files: (string | [string, number])[]): any => ({
  sha, parents: ["p".repeat(40)], authorName: "Alex", authorEmail: "a@x", authorTime: 1_700_000_000,
  committerTime: 1_700_000_000, subject: "the subject", body: "the body",
  files: files.map((e) => {
    const [path, group] = typeof e === "string" ? [e, 0] : e;
    return { path, origPath: null, status: "M", added: 1, removed: 0, binary: false, group };
  }),
});
const groupSettings = (threshold: number): any => ({
  fileGroups: ["Unit tests", "Docs", "Source"].map((name) => ({ name, patterns: [] })),
  fileGroupsCollapseThreshold: threshold,
});
const details = () => within(screen.getByTestId("commit-details"));
const headers = () =>
  details()
    .queryAllByRole("button", { expanded: true })
    .concat(details().queryAllByRole("button", { expanded: false }))
    .map((b) => b.textContent!.replace(/\s+/g, " ").trim());
async function openCommit(sha: string, files: (string | [string, number])[]) {
  ipc.getCommit.mockResolvedValue(info(cm(sha).sha, files));
  await fireEvent.click(screen.getByText(`subject ${sha}`));
  await waitFor(() => expect(branchView.commitInfo?.sha).toBe(cm(sha).sha));
  await tick();
}

async function mount(groups: any[], nextCursor: string | null = null, props: any = {}) {
  h.snap = { repoId: 1, version: 1, data: snapData };
  ipc.getBranchHistory.mockResolvedValue({ version: 1, groups, nextCursor });
  openBranch(1, "a");
  const r = render(HistoryTab, { repoId: 1, ...props });
  await waitFor(() => expect(branchView.history).not.toBeNull());
  return r;
}

beforeEach(() => {
  vi.clearAllMocks();
  h.settings = null;
  Object.assign(navigator, { clipboard: { writeText: vi.fn(async () => {}) } });
});
afterEach(() => {
  cleanup();
  historyListWidth.value = 300;
  historyDetailsWidth.value = 335;
});

describe("HistoryTab", () => {
  it("groups_in_order_empty_hidden", async () => {
    await mount([grp("notPushed", 1, ["a1"]), grp("pushed", 2, ["b1", "b2"])]);
    const titles = screen.getAllByTestId("group-title").map((e) => e.textContent?.replace(/\s+/g, " ").trim());
    expect(titles).toEqual(["Not pushed · 1", "Pushed · 2"]);
    expect(screen.queryByText(/Not pulled/)).toBeNull();
  });

  it("not_pulled_rows_dimmed", async () => {
    await mount([grp("notPulled", 1, ["c1"]), grp("pushed", 1, ["d1"])], null, {
      notPulledAction: createRawSnippet(() => ({ render: () => `<button>Pull</button>` })),
    });
    expect(screen.getByText("subject c1").closest(".cm")!.classList.contains("incoming")).toBe(true);
    expect(screen.getByText("subject d1").closest(".cm")!.classList.contains("incoming")).toBe(false);
    expect(screen.getByRole("button", { name: "Pull" })).toBeTruthy();
  });

  it("loads_next_page_on_scroll_end", async () => {
    ipc.getBranchHistory.mockResolvedValueOnce({ version: 1, groups: [grp("pushed", 3, ["a1"])], nextCursor: "pushed:1" });
    ipc.getBranchHistory.mockResolvedValue({ version: 1, groups: [grp("pushed", 3, ["b1"])], nextCursor: null });
    h.snap = { repoId: 1, version: 1, data: snapData };
    openBranch(1, "a");
    render(HistoryTab, { repoId: 1 });
    await waitFor(() => expect(ipc.getBranchHistory).toHaveBeenCalledWith(1, "a", "pushed:1"));
    const withCursor = ipc.getBranchHistory.mock.calls.filter((c: any[]) => c[2] !== null);
    expect(withCursor).toHaveLength(1);
  });

  it("no_next_page_without_cursor", async () => {
    await mount([grp("pushed", 1, ["a1"])], null);
    await new Promise((r) => setTimeout(r, 20));
    expect(ipc.getBranchHistory.mock.calls.filter((c: any[]) => c[2] !== null)).toHaveLength(0);
  });

  it("all_dots_grey_without_provider", async () => {
    await mount([grp("pushed", 2, ["a1", "b1"])]);
    const dots = document.querySelectorAll(".cm .dot");
    expect(dots).toHaveLength(2);
    for (const d of dots) expect(d.classList.contains("none")).toBe(true);
  });

  it("dot_uses_commit_check_and_pr_separator", async () => {
    await mount([grp("notPushed", 1, ["a1"]), grp("pushed", 1, ["b1"])], null, {
      commitCheck: createRawSnippet((sha: () => string) => ({
        render: () => `<span data-testid="chk">${sha().slice(0, 2)}</span>`,
      })),
      prSeparator: createRawSnippet(() => ({ render: () => `<div data-testid="pr">PR</div>` })),
    });
    expect(screen.getAllByTestId("chk").map((e) => e.textContent)).toEqual(["a1", "b1"]);
    expect(screen.getAllByTestId("pr")).toHaveLength(1);
    expect(document.querySelectorAll(".cm .dot")).toHaveLength(0);
  });

  it("details_selects_first_file", async () => {
    const sha = cm("a1").sha;
    ipc.getCommit.mockResolvedValue(info(sha, ["x.ts", "y.ts"]));
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("x.ts"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    await waitFor(() => expect(ipc.getCommitFileDiff).toHaveBeenCalledWith(1, sha, "x.ts", null, false));
    expect(screen.getByRole("button", { name: /x\.ts/ }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByText("the body")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: /y\.ts/ }));
    await waitFor(() => expect(ipc.getCommitFileDiff).toHaveBeenCalledWith(1, sha, "y.ts", null, false));
  });

  it("file_rows_show_dir_and_counts", async () => {
    const sha = cm("a1").sha;
    const i = info(sha, ["src/lib/x.ts"]);
    i.files[0].added = 3;
    i.files[0].removed = 2;
    ipc.getCommit.mockResolvedValue(i);
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("src/lib/x.ts"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    const row = await screen.findByRole("button", { name: /x\.ts/ });
    expect(row.textContent).toContain("src/lib");
    expect(row.textContent).toContain("+3");
    expect(row.textContent).toContain("−2");
  });

  it("rename_row_shows_old_name", async () => {
    const sha = cm("a1").sha;
    const i = info(sha, ["src/new.ts"]);
    Object.assign(i.files[0], { origPath: "src/old.ts", status: "R" });
    ipc.getCommit.mockResolvedValue(i);
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("src/new.ts"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    const row = await screen.findByRole("button", { name: /new\.ts/ });
    expect(row.textContent).toMatch(/old\.ts\s*→\s*new\.ts/);
    expect(row.getAttribute("title")).toBe("src/old.ts → src/new.ts");
  });

  it("status_letter_carries_status_class", async () => {
    const sha = cm("a1").sha;
    const i = info(sha, ["added.ts"]);
    i.files[0].status = "A";
    ipc.getCommit.mockResolvedValue(i);
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("added.ts"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    const row = await screen.findByRole("button", { name: /added\.ts/ });
    expect(row.querySelector(".st")?.classList.contains("A")).toBe(true);
  });

  it("binary_row_shows_bin", async () => {
    const sha = cm("a1").sha;
    const i = info(sha, ["img.png"]);
    Object.assign(i.files[0], { binary: true, added: 0, removed: 0 });
    ipc.getCommit.mockResolvedValue(i);
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("img.png"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    const row = await screen.findByRole("button", { name: /img\.png/ });
    expect(row.textContent).toContain("bin");
    expect(row.textContent).not.toMatch(/[+−]\d/);
  });

  it("copy_full_hash", async () => {
    const sha = cm("a1").sha;
    ipc.getCommit.mockResolvedValue(info(sha, ["x.ts"]));
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("x.ts"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    await fireEvent.click(await screen.findByRole("button", { name: "Copy hash" }));
    expect(navigator.clipboard.writeText).toHaveBeenCalledWith(sha);
  });

  it("copy_failure_shown", async () => {
    const sha = cm("a1").sha;
    ipc.getCommit.mockResolvedValue(info(sha, ["x.ts"]));
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("x.ts"));
    (navigator.clipboard.writeText as any).mockRejectedValue(new Error("denied"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    await fireEvent.click(await screen.findByRole("button", { name: "Copy hash" }));
    await waitFor(() => expect(screen.getByText("Copy failed")).toBeTruthy());
  });

  it("stale_commit_reply_dropped", async () => {
    const s1 = cm("a1").sha;
    const s2 = cm("b1").sha;
    let res1: (v: any) => void = () => {};
    ipc.getCommit.mockImplementation((_r: number, sha: string) =>
      sha === s1 ? new Promise((r) => (res1 = r)) : Promise.resolve(info(s2, ["two.ts"])),
    );
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("two.ts"));
    await mount([grp("pushed", 2, ["a1", "b1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    await fireEvent.click(screen.getByText("subject b1"));
    await screen.findByRole("button", { name: /two\.ts/ });
    res1(info(s1, ["one.ts"]));
    await new Promise((r) => setTimeout(r, 10));
    expect(screen.queryByRole("button", { name: /one\.ts/ })).toBeNull();
    expect(ipc.getCommitFileDiff).not.toHaveBeenCalledWith(1, s1, "one.ts", null, false);
  });

  it("close_details", async () => {
    ipc.getCommit.mockResolvedValue(info(cm("a1").sha, ["x.ts"]));
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("x.ts"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    const closeBtn = await screen.findByRole("button", { name: "Close details" });
    expect(closeBtn.querySelector("svg")).toBeTruthy();
    expect(closeBtn.textContent!.trim()).toBe("");
    await fireEvent.click(closeBtn);
    expect(screen.queryByRole("button", { name: "Copy hash" })).toBeNull();
  });

  it("commit_diff_error_has_retry", async () => {
    const sha = cm("a1").sha;
    ipc.getCommit.mockResolvedValue(info(sha, ["x.ts"]));
    ipc.getCommitFileDiff.mockRejectedValueOnce("diff boom");
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("x.ts"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    await waitFor(() => expect(screen.getByText("diff boom")).toBeTruthy());
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(ipc.getCommitFileDiff).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.queryByText("diff boom")).toBeNull());
  });

  it("relative_times_tick", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
    try {
      await mount([grp("pushed", 1, ["a1"])]);
      const when = () => document.querySelector(".cm .when")!.textContent;
      expect(when()).toBe("2 h ago");
      await vi.advanceTimersByTimeAsync(60 * 60 * 1000 + 61_000);
      await waitFor(() => expect(when()).toBe("3 h ago"));
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("HistoryTab commit file groups", () => {
  beforeEach(() => {
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("x"));
  });

  it("details_group_files_in_settings_order", async () => {
    h.settings = groupSettings(10);
    await mount([grp("pushed", 1, ["a1"])]);
    await openCommit("a1", [["a.rs", 2], ["t.test.ts", 0]]);
    expect(headers()).toEqual(["Unit tests · 1", "Source · 1"]);
    const rows = [...screen.getByTestId("commit-details").querySelectorAll("[data-path]")].map((e) => e.getAttribute("data-path"));
    expect(rows).toEqual(["t.test.ts", "a.rs"]);
  });

  it("details_group_collapses_over_threshold_and_toggles", async () => {
    h.settings = groupSettings(2);
    await mount([grp("pushed", 1, ["a1"])]);
    await openCommit("a1", ["t1.test.ts", "t2.test.ts", "t3.test.ts", ["a.rs", 2]]);
    const tests = details().getByRole("button", { name: /Unit tests · 3/ });
    expect(tests.getAttribute("aria-expanded")).toBe("false");
    expect(details().queryByRole("button", { name: /t1\.test\.ts/ })).toBeNull();
    await fireEvent.click(tests);
    expect(details().getByRole("button", { name: /t1\.test\.ts/ })).toBeTruthy();
  });

  it("details_select_first_file_of_first_expanded_group", async () => {
    h.settings = groupSettings(2);
    await mount([grp("pushed", 1, ["a1"])]);
    await openCommit("a1", ["t1.test.ts", "t2.test.ts", "t3.test.ts", ["a.rs", 2]]);
    await waitFor(() => expect(ipc.getCommitFileDiff).toHaveBeenCalledWith(1, cm("a1").sha, "a.rs", null, false));
  });

  it("details_all_collapsed_selects_first_in_group_order", async () => {
    h.settings = groupSettings(0);
    await mount([grp("pushed", 1, ["a1"])]);
    await openCommit("a1", [["a.rs", 2], ["t.test.ts", 0]]);
    await waitFor(() => expect(ipc.getCommitFileDiff).toHaveBeenCalledWith(1, cm("a1").sha, "t.test.ts", null, false));
  });

  it("details_collapsing_selected_group_keeps_selection", async () => {
    h.settings = groupSettings(10);
    await mount([grp("pushed", 1, ["a1"])]);
    await openCommit("a1", [["a.rs", 2], ["t.test.ts", 0]]);
    await waitFor(() => expect(branchView.selectedCommitFile).toBe("t.test.ts"));
    const calls = ipc.getCommitFileDiff.mock.calls.length;
    await fireEvent.click(details().getByRole("button", { name: /Unit tests · 1/ }));
    await tick();
    expect(branchView.selectedCommitFile).toBe("t.test.ts");
    expect(ipc.getCommitFileDiff.mock.calls.length).toBe(calls);
  });

  it("details_toggles_reset_on_other_commit", async () => {
    h.settings = groupSettings(2);
    await mount([grp("pushed", 2, ["a1", "b1"])]);
    const files: (string | [string, number])[] = ["t1.test.ts", "t2.test.ts", "t3.test.ts"];
    await openCommit("a1", files);
    await fireEvent.click(details().getByRole("button", { name: /Unit tests · 3/ }));
    expect(details().getByRole("button", { name: /Unit tests · 3/ }).getAttribute("aria-expanded")).toBe("true");
    await openCommit("b1", files);
    expect(details().getByRole("button", { name: /Unit tests · 3/ }).getAttribute("aria-expanded")).toBe("false");
  });

  it("details_keep_group_names_from_when_commit_opened", async () => {
    h.settings = groupSettings(10);
    await mount([grp("pushed", 1, ["a1"])]);
    await openCommit("a1", [["a.rs", 2], ["t.test.ts", 0]]);
    // "Unit tests" deleted while the commit is open: indexes now point elsewhere.
    h.settings = { ...groupSettings(10), fileGroups: [{ name: "Docs", patterns: [] }, { name: "Source", patterns: [] }] };
    expect(commitGroups().map((g) => [g.name, g.files.map((f) => f.path)])).toEqual([
      ["Unit tests", ["t.test.ts"]],
      ["Source", ["a.rs"]],
    ]);
  });

  it("details_empty_commit_no_groups", async () => {
    h.settings = groupSettings(10);
    await mount([grp("pushed", 1, ["a1"])]);
    await openCommit("a1", []);
    expect(headers()).toEqual([]);
    expect(ipc.getCommitFileDiff).not.toHaveBeenCalled();
  });
});

describe("HistoryTab resizable split", () => {
  beforeAll(() => {
    // jsdom has no PointerEvent; MouseEvent carries clientX.
    if (!("PointerEvent" in globalThis)) {
      (globalThis as any).PointerEvent = class extends MouseEvent {
        pointerId: number;
        constructor(type: string, init: any = {}) {
          super(type, init);
          this.pointerId = init.pointerId ?? 1;
        }
      };
    }
  });

  // jsdom has no ResizeObserver; collect callbacks so tests can fire them.
  const roCallbacks: Array<() => void> = [];
  beforeEach(() => {
    roCallbacks.length = 0;
    (globalThis as any).ResizeObserver = class {
      constructor(cb: () => void) {
        roCallbacks.push(cb);
      }
      observe() {}
      disconnect() {}
    };
  });
  afterEach(() => {
    delete (globalThis as any).ResizeObserver;
  });
  const resizeBody = async (w: number) => {
    Object.defineProperty(body(), "clientWidth", { configurable: true, value: w });
    roCallbacks.forEach((cb) => cb());
    await tick();
  };

  const body = () => screen.getByTestId("history-body") as HTMLElement;
  const handle = () => screen.getByRole("separator", { name: "Resize commit list" });
  async function openDetails() {
    const sha = cm("a1").sha;
    ipc.getCommit.mockResolvedValue(info(sha, ["x.ts"]));
    ipc.getCommitFileDiff.mockResolvedValue(diffOf("x.ts"));
    await mount([grp("pushed", 1, ["a1"])]);
    await fireEvent.click(screen.getByText("subject a1"));
    await waitFor(() => expect(screen.queryByRole("separator", { name: "Resize commit list" })).not.toBeNull());
  }

  const inner = () => screen.getByTestId("history-detail-body") as HTMLElement;
  const innerHandle = () => screen.getByRole("separator", { name: "Resize commit details" });

  it("three_columns_when_open", async () => {
    await openDetails();
    expect(inner().style.gridTemplateColumns).toBe("335px 1fr");
    const diff = screen.getByTestId("commit-diff");
    expect(screen.getByTestId("commit-details").contains(diff)).toBe(false);
    expect(inner().contains(diff)).toBe(true);
  });

  it("drag_resizes_middle", async () => {
    await openDetails();
    await fireEvent.pointerDown(innerHandle(), { clientX: 335, pointerId: 1 });
    await fireEvent.pointerMove(innerHandle(), { clientX: 400, pointerId: 1 });
    await fireEvent.pointerUp(innerHandle(), { clientX: 400, pointerId: 1 });
    expect(historyDetailsWidth.value).toBe(400);
    expect(inner().style.gridTemplateColumns).toBe("400px 1fr");
  });

  it("drag_clamps_middle_min_335", async () => {
    await openDetails();
    await fireEvent.pointerDown(innerHandle(), { clientX: 335, pointerId: 1 });
    await fireEvent.pointerMove(innerHandle(), { clientX: 100, pointerId: 1 });
    expect(inner().style.gridTemplateColumns).toBe("335px 1fr");
  });

  it("narrow_window_reserves_middle_and_diff", async () => {
    await openDetails();
    // outer reserve: 335 middle min + 320 diff min = 655
    await resizeBody(1000);
    expect(body().style.gridTemplateColumns).toBe("300px 1fr");
    await resizeBody(800);
    expect(body().style.gridTemplateColumns).toBe("200px 1fr");
    await resizeBody(900);
    expect(body().style.gridTemplateColumns).toBe("245px 1fr");
  });

  it("middle_width_survives_close", async () => {
    await openDetails();
    historyDetailsWidth.value = 380;
    await fireEvent.click(screen.getByRole("button", { name: "Close details" }));
    expect(screen.queryByRole("separator", { name: "Resize commit details" })).toBeNull();
    await fireEvent.click(screen.getByText("subject a1"));
    await waitFor(() => expect(inner().style.gridTemplateColumns).toBe("380px 1fr"));
  });

  it("history_list_default_300", async () => {
    await openDetails();
    expect(body().style.gridTemplateColumns).toBe("300px 1fr");
  });

  it("no_handle_without_details", async () => {
    await mount([grp("pushed", 1, ["a1"])]);
    expect(screen.queryByRole("separator", { name: "Resize commit list" })).toBeNull();
  });

  it("drag_resizes_list", async () => {
    await openDetails();
    await fireEvent.pointerDown(handle(), { clientX: 300, pointerId: 1 });
    await fireEvent.pointerMove(handle(), { clientX: 380, pointerId: 1 });
    expect(body().style.gridTemplateColumns).toBe("380px 1fr");
    await fireEvent.pointerUp(handle(), { clientX: 380, pointerId: 1 });
    expect(historyListWidth.value).toBe(380);
  });

  it("drag_clamps_min_200", async () => {
    await openDetails();
    await fireEvent.pointerDown(handle(), { clientX: 300, pointerId: 1 });
    await fireEvent.pointerMove(handle(), { clientX: 0, pointerId: 1 });
    expect(body().style.gridTemplateColumns).toBe("200px 1fr");
  });

  it("drag_clamps_to_container", async () => {
    await openDetails();
    Object.defineProperty(body(), "clientWidth", { configurable: true, value: 1000 });
    await fireEvent.pointerDown(handle(), { clientX: 300, pointerId: 1 });
    await fireEvent.pointerMove(handle(), { clientX: 1200, pointerId: 1 });
    // 1000 - (335 middle min + 320 diff min)
    expect(body().style.gridTemplateColumns).toBe("345px 1fr");
  });

  it("window_shrink_reclamps_display_only", async () => {
    historyListWidth.value = 600;
    await openDetails();
    await resizeBody(1000);
    expect(body().style.gridTemplateColumns).toBe("345px 1fr");
    expect(historyListWidth.value).toBe(600);
  });

  it("container_resize_without_window_resize_reclamps", async () => {
    // e.g. sidebar drag: .history shrinks, window does not
    historyListWidth.value = 700;
    await openDetails();
    await resizeBody(1400);
    expect(body().style.gridTemplateColumns).toBe("700px 1fr");
    await resizeBody(1000);
    expect(body().style.gridTemplateColumns).toBe("345px 1fr");
    await resizeBody(1400);
    expect(body().style.gridTemplateColumns).toBe("700px 1fr");
  });

  it("click_without_move_keeps_stored_width", async () => {
    historyListWidth.value = 600;
    await openDetails();
    await resizeBody(800);
    await fireEvent.pointerDown(handle(), { clientX: 300, pointerId: 1 });
    await fireEvent.pointerUp(handle(), { clientX: 300, pointerId: 1 });
    expect(historyListWidth.value).toBe(600);
    expect(body().classList.contains("resizing")).toBe(false);
  });

  it("drag_blocks_text_selection_page_wide", async () => {
    await openDetails();
    await fireEvent.pointerDown(handle(), { clientX: 300, pointerId: 1 });
    expect(document.body.style.userSelect).toBe("none");
    await fireEvent.pointerUp(handle(), { clientX: 320, pointerId: 1 });
    expect(document.body.style.userSelect).toBe("");
  });

  it("pointercancel_ends_drag", async () => {
    await openDetails();
    await fireEvent.pointerDown(handle(), { clientX: 300, pointerId: 1 });
    await fireEvent.pointerMove(handle(), { clientX: 340, pointerId: 1 });
    expect(body().classList.contains("resizing")).toBe(true);
    await fireEvent.pointerCancel(handle(), { clientX: 340, pointerId: 1 });
    expect(body().classList.contains("resizing")).toBe(false);
    expect(historyListWidth.value).toBe(340);
  });

  it("dblclick_resets_to_300", async () => {
    historyListWidth.value = 500;
    await openDetails();
    await fireEvent.dblClick(handle());
    expect(body().style.gridTemplateColumns).toBe("300px 1fr");
  });

  it("width_survives_remount", async () => {
    historyListWidth.value = 450;
    await openDetails();
    cleanup();
    await openDetails();
    expect(body().style.gridTemplateColumns).toBe("450px 1fr");
  });
});

describe("HistoryTab empty branch note", () => {
  it("explains_branch_at_base_commit", async () => {
    h.snap = {
      repoId: 1,
      version: 1,
      data: {
        ...snapData,
        base: { name: "main", source: { kind: "auto" } },
        localBranches: [
          { name: "a", tipSha: "m1", upstream: null },
          { name: "main", tipSha: "m1", upstream: null },
        ],
      },
    };
    ipc.getBranchHistory.mockResolvedValue({ version: 1, groups: [], nextCursor: null });
    openBranch(1, "a");
    render(HistoryTab, { repoId: 1, name: "a" });
    const note = await screen.findByTestId("empty-history-note");
    expect(note.textContent).toBe("a is at the same commit as main. No commits of its own yet.");
    expect(note.querySelectorAll("code")).toHaveLength(2);
  });
});
