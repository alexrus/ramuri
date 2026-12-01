// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const ipc = vi.hoisted(() => ({
  getBranchDetails: vi.fn(),
  getBranchPrs: vi.fn(),
  setSelection: vi.fn(async () => {}),
  openGithubUrl: vi.fn(async () => {}),
}));
vi.mock("../ipc", async (orig) => ({ ...(await orig<object>()), ...ipc }));

import { snapshots } from "../stores/snapshots.svelte";
import { githubStatuses } from "../stores/github.svelte";
import { select, selection, openAllBranches } from "../stores/selection.svelte";
import { stopClock } from "../ui/clock.svelte";
import AllBranchesModal from "./AllBranchesModal.svelte";

const NOW = Date.now();
const local = (name: string, i = 0, extra: object = {}) => ({
  name,
  tipSha: `sha-${name}`,
  tipTime: new Date(NOW - (i + 1) * 3_600_000).toISOString(),
  isHead: false,
  upstream: null,
  mergedIntoBase: false,
  checkedOutIn: null,
  ...extra,
});

function setSnap(locals: object[], remotes: object[] = [], status: object = { kind: "fresh" }) {
  snapshots.map.set(1, {
    repoId: 1,
    version: 1,
    status,
    scanning: false,
    scannedAt: null,
    data: {
      head: { kind: "branch", name: "main" },
      operation: { kind: "none" },
      base: { name: "main", source: "auto" },
      localBranches: locals,
      remoteBranches: remotes,
      worktree: { changedPaths: 0 },
      stashCount: 0,
      linkedWorktrees: [],
    },
  } as never);
}

beforeEach(() => {
  ipc.getBranchDetails.mockReset();
  ipc.getBranchPrs.mockReset();
  ipc.getBranchPrs.mockResolvedValue({});
  ipc.getBranchDetails.mockImplementation(async (_i: number, s: string[]) => ({
    version: 1,
    commits: Object.fromEntries(s.map((x) => [x, { authorName: `by ${x}`, authorEmail: "e", subject: "s", authorTime: 1 }])),
  }));
  delete githubStatuses[1];
});
afterEach(() => {
  cleanup();
  stopClock();
  vi.restoreAllMocks();
});

const rowsIn = (c: HTMLElement) => c.querySelectorAll("[data-row-key]");

describe("AllBranchesModal", () => {
  it("opens_with_filter_focused_and_defaults", async () => {
    setSnap([local("main", 1, { isHead: true }), local("feat", 0)]);
    render(AllBranchesModal, { repoId: 1 });
    const input = screen.getByPlaceholderText("Filter branches");
    await waitFor(() => expect(document.activeElement).toBe(input));
    expect(screen.getByRole("button", { name: "All" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Local only" }).getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByText("Last commit ▾")).toBeTruthy();
    expect(screen.getByText("2 branches")).toBeTruthy();
    expect(screen.getByText("checked out")).toBeTruthy();
    expect(screen.getByText("base")).toBeTruthy();
    // base pinned first, then newest first
    const names = [...document.querySelectorAll("[data-row-key]")].map((e) => e.getAttribute("data-row-key"));
    expect(names).toEqual(["l:main", "l:feat"]);
  });

  it("esc_restores_previous_selection", async () => {
    setSnap([local("feat")]);
    await select({ kind: "branch", repoId: 1, name: "feat" });
    await openAllBranches(1);
    expect(selection.value.kind).toBe("allBranches");
    render(AllBranchesModal, { repoId: 1 });
    await fireEvent(screen.getByRole("dialog", { name: "All branches" }), new Event("cancel", { cancelable: true }));
    await waitFor(() => expect(selection.value).toEqual({ kind: "branch", repoId: 1, name: "feat" }));
  });

  it("authors_loaded_for_visible_rows_only", async () => {
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(320);
    setSnap(Array.from({ length: 500 }, (_, i) => local(`b${i}`, i)));
    render(AllBranchesModal, { repoId: 1 });
    await waitFor(() => expect(ipc.getBranchDetails).toHaveBeenCalled());
    const asked = new Set(ipc.getBranchDetails.mock.calls.flatMap((c) => c[1] as string[]));
    expect(asked.size).toBeGreaterThan(0);
    expect(asked.size).toBeLessThan(60);
    expect(asked.has("sha-b499")).toBe(false);
    await waitFor(() => expect(screen.getByText("by sha-b0")).toBeTruthy());
  });

  it("signed_out_all_pills_dash", async () => {
    ipc.getBranchPrs.mockRejectedValue({ kind: "signedOut" });
    githubStatuses[1] = {
      repoId: 1, fetchedAt: null, state: { kind: "signedOut" }, stale: false, repo: null, branches: {},
    } as never;
    setSnap([local("a"), local("b")], [{ remote: "origin", name: "x", tipSha: "rx", tipTime: new Date(NOW).toISOString(), hasLocal: false }]);
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await waitFor(() => expect(ipc.getBranchPrs).toHaveBeenCalled());
    const cells = container.querySelectorAll("[data-cell='pr']");
    expect(cells.length).toBe(3);
    for (const c of cells) expect(c.textContent?.trim()).toBe("—");
  });

  it("shows_pr_pills_for_local_branches", async () => {
    githubStatuses[1] = {
      repoId: 1, fetchedAt: null, state: { kind: "ok" }, stale: false, repo: null,
      branches: { a: { pr: { number: 48, url: "u", state: { kind: "open" }, isDraft: false }, checks: "passed", merged: false } },
    } as never;
    setSnap([local("a")]);
    render(AllBranchesModal, { repoId: 1 });
    expect(screen.getByText("#48 open")).toBeTruthy();
  });

  it("pr_pill_has_icon", async () => {
    githubStatuses[1] = {
      repoId: 1, fetchedAt: null, state: { kind: "ok" }, stale: false, repo: null,
      branches: { a: { pr: { number: 12, url: "u", state: { kind: "open" }, isDraft: false }, checks: "passed", merged: false } },
    } as never;
    setSnap([local("a")]);
    render(AllBranchesModal, { repoId: 1 });
    const pill = screen.getByText("#12 open");
    expect(pill.querySelector("svg")).toBeTruthy();
  });

  it("no_match_line_shows_filter_text", async () => {
    setSnap([local("main"), local("feat")]);
    render(AllBranchesModal, { repoId: 1 });
    await fireEvent.input(screen.getByPlaceholderText("Filter branches"), { target: { value: "zzz" } });
    expect(screen.getByText("No branches match", { exact: false }).textContent).toContain("zzz");
    expect([...document.querySelectorAll("[data-row-key]")].map((e) => e.getAttribute("data-row-key"))).toEqual(["l:main"]);
  });

  it("base_pinned_first_in_every_scope", async () => {
    setSnap(
      [local("a", 0), local("main", 5, { upstream: { refName: "refs/remotes/origin/main", ahead: 0, behind: 0 } })],
      [{ remote: "origin", name: "x", tipSha: "rx", tipTime: new Date(NOW).toISOString(), hasLocal: false }],
    );
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const keys = () => [...rowsIn(container)].map((e) => e.getAttribute("data-row-key"));
    expect(keys()).toEqual(["l:main", "l:a", "r:origin/x"]);
    expect(screen.queryByText(/^Synced ·/)).toBeNull();
    expect(screen.getByText("base")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Remote only" }));
    expect(keys()).toEqual(["l:main", "r:origin/x"]);
    await fireEvent.click(screen.getByRole("button", { name: "Local only" }));
    expect(keys()).toEqual(["l:main", "l:a"]);
  });

  it("only_base_shows_table_without_message", async () => {
    setSnap([local("main")]);
    const { container } = render(AllBranchesModal, { repoId: 1 });
    expect([...rowsIn(container)].map((e) => e.getAttribute("data-row-key"))).toEqual(["l:main"]);
    expect(screen.queryByText("No branches in this view")).toBeNull();
  });

  it("closes_when_snapshot_errors", async () => {
    setSnap([local("feat")]);
    await select({ kind: "repo", repoId: 1 });
    await openAllBranches(1);
    render(AllBranchesModal, { repoId: 1 });
    expect(selection.value.kind).toBe("allBranches");
    setSnap([local("feat")], [], { kind: "error", errorKind: "other", message: "boom" });
    await waitFor(() => expect(selection.value).toEqual({ kind: "repo", repoId: 1 }));
  });

  it("virtual_list_renders_window_of_5000_rows", async () => {
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
    setSnap(Array.from({ length: 5000 }, (_, i) => local(`b${i}`, i)));
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await waitFor(() => expect(rowsIn(container).length).toBeGreaterThan(10));
    expect(rowsIn(container).length).toBeLessThan(200);
    expect(screen.getByText("5000 branches")).toBeTruthy();
  });

  it("synced_and_local_only_scopes", async () => {
    setSnap([local("a", 0, { upstream: { refName: "refs/remotes/origin/a", ahead: 0, behind: 0 } }), local("b", 1)]);
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const keys = () => [...rowsIn(container)].map((e) => e.getAttribute("data-row-key"));
    expect(screen.getByText("Synced · 1")).toBeTruthy();
    expect(screen.getByText("Local only · 1")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Synced" }));
    expect(keys()).toEqual(["l:a"]);
    await fireEvent.click(screen.getByRole("button", { name: "Local only" }));
    expect(keys()).toEqual(["l:b"]);
  });

  it("base_row_uses_green_house_icon", async () => {
    setSnap([local("main"), local("feat", 1)]);
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const icon = (key: string) => container.querySelector(`[data-row-key="${key}"] svg`)!;
    expect(icon("l:main").getAttribute("data-icon")).toBe("base");
    expect(icon("l:main").classList.contains("passed")).toBe(true);
    expect(icon("l:feat").getAttribute("data-icon")).toBe("branch");
  });

  it("empty_section_without_filter_says_so", async () => {
    setSnap([local("b", 1)]);
    render(AllBranchesModal, { repoId: 1 });
    await fireEvent.click(screen.getByRole("button", { name: "Synced" }));
    expect(screen.getByText("No branches in this view")).toBeTruthy();
    expect(screen.queryByText(/No branches match/)).toBeNull();
  });

  it("synced_row_keeps_local_actions", async () => {
    setSnap([local("a", 0, { upstream: { refName: "refs/remotes/origin/a", ahead: 0, behind: 0 } })]);
    render(AllBranchesModal, { repoId: 1 });
    expect(screen.getByRole("button", { name: "Switch" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Checkout" })).toBeNull();
  });

  it("scope_and_sort_toggle", async () => {
    setSnap([local("b", 1), local("a", 0)], [{ remote: "origin", name: "x", tipSha: "rx", tipTime: new Date(NOW).toISOString(), hasLocal: false }]);
    const { container } = render(AllBranchesModal, { repoId: 1 });
    await fireEvent.click(screen.getByRole("button", { name: "Remote only" }));
    expect([...rowsIn(container)].map((e) => e.getAttribute("data-row-key"))).toEqual(["r:origin/x"]);
    await fireEvent.click(screen.getByRole("button", { name: "All" }));
    await fireEvent.click(screen.getByText("Name"));
    expect([...rowsIn(container)].map((e) => e.getAttribute("data-row-key"))).toEqual(["l:a", "l:b", "r:origin/x"]);
    expect(screen.getByText("Name ▴")).toBeTruthy();
  });

  it("relative_time_ticks", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"] });
    try {
      const t0 = Date.now();
      setSnap([local("a", 0, { tipTime: new Date(t0 - 59_000).toISOString() })]);
      const { container } = render(AllBranchesModal, { repoId: 1 });
      const cell = () => container.querySelector("[data-row-key] .c")?.textContent;
      expect(cell()).toBe("just now");
      await vi.advanceTimersByTimeAsync(30_000);
      await vi.advanceTimersByTimeAsync(30_000);
      expect(cell()).toBe("1 min ago");
    } finally {
      stopClock();
      vi.useRealTimers();
    }
  });

  it("author_sort_applies_after_load", async () => {
    const NAMES: Record<string, string> = { "sha-a": "Zed", "sha-b": "Amy", "sha-c": "Max" };
    const pending: (() => void)[] = [];
    ipc.getBranchDetails.mockImplementation(
      (_i: number, s: string[]) =>
        new Promise((r) =>
          pending.push(() =>
            r({ version: 1, commits: Object.fromEntries(s.map((x) => [x, { authorName: NAMES[x], authorEmail: "e", subject: "s", authorTime: 1 }])) }),
          ),
        ),
    );
    setSnap([local("a", 0), local("b", 1), local("c", 2)]);
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const keys = () => [...rowsIn(container)].map((e) => e.getAttribute("data-row-key"));
    await waitFor(() => expect(pending.length).toBeGreaterThan(0));
    expect(keys()).toEqual(["l:a", "l:b", "l:c"]);
    await fireEvent.click(screen.getByText("Author"));
    expect(screen.getByText("Loading…")).toBeTruthy();
    expect(keys()).toEqual(["l:a", "l:b", "l:c"]);
    for (const release of pending.splice(0)) release();
    await waitFor(() => expect(keys()).toEqual(["l:b", "l:c", "l:a"]));
    expect(screen.queryByText("Loading…")).toBeNull();
  });

  it("author_sort_with_failure_sorts_partial_and_offers_retry", async () => {
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(320);
    // Author of bN is `n(99-N)`: author order is the reverse of the time order.
    const answer = (s: string[]) => ({
      version: 1,
      commits: Object.fromEntries(s.map((x) => [x, { authorName: `n${99 - Number(x.slice(5))}`, authorEmail: "e", subject: "s", authorTime: 1 }])),
    });
    let broken = true;
    ipc.getBranchDetails.mockImplementation(async (_i: number, s: string[]) => {
      if (broken && s.includes("sha-b29")) throw new Error("boom");
      return answer(s);
    });
    setSnap(Array.from({ length: 30 }, (_, i) => local(`b${i}`, i)));
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const keys = () => [...rowsIn(container)].map((e) => e.getAttribute("data-row-key"));
    await waitFor(() => expect(screen.getByText("n99")).toBeTruthy());
    const onMount = new Set(ipc.getBranchDetails.mock.calls.flatMap((c) => c[1] as string[]));
    expect(onMount.has("sha-b2")).toBe(true);
    expect(onMount.has("sha-b29")).toBe(false);
    await fireEvent.click(screen.getByText("Author"));
    await waitFor(() => expect(screen.getByRole("button", { name: "Retry" })).toBeTruthy());
    expect(screen.queryByText("Loading…")).toBeNull();
    expect(screen.getByText("Author ▴")).toBeTruthy();
    // b2 has an author; b20..b29 sit in the failed chunk and sort last, by name.
    await fireEvent.input(screen.getByPlaceholderText("Filter branches"), { target: { value: "b2" } });
    await waitFor(() =>
      expect(keys()).toEqual(["l:b2", ...Array.from({ length: 10 }, (_, i) => `l:b2${i}`)]),
    );
    broken = false;
    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    // n70 (b29) < n71 (b28) < ... < n97 (b2)
    await waitFor(() => expect(keys()[0]).toBe("l:b29"));
    expect(keys().at(-1)).toBe("l:b2");
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull();
  });

  it("author_sort_places_rows_added_later", async () => {
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(320);
    // Rows added later have authors that sort first ("A …" < "by …").
    ipc.getBranchDetails.mockImplementation(async (_i: number, s: string[]) => ({
      version: 1,
      commits: Object.fromEntries(
        s.map((x) => [x, { authorName: x.startsWith("sha-new") ? `A ${x}` : `by ${x}`, authorEmail: "e", subject: "s", authorTime: 1 }]),
      ),
    }));
    const old = Array.from({ length: 30 }, (_, i) => local(`b${i}`, i + 5));
    setSnap(old);
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const keys = () => [...rowsIn(container)].map((e) => e.getAttribute("data-row-key"));
    await fireEvent.click(screen.getByText("Author"));
    await waitFor(() => expect(screen.getByText("Author ▴")).toBeTruthy());
    await waitFor(() => expect(screen.queryByText("Loading…")).toBeNull());
    // A fetch adds branches: their authors are not loaded yet and they sit out of the rendered window.
    setSnap([...old, ...Array.from({ length: 5 }, (_, i) => local(`new${i}`, i))]);
    await waitFor(() => expect(keys()[0]).toBe("l:new0"));
    expect(screen.queryByText("Loading…")).toBeNull();
  });

  it("row_title_omitted_for_bad_tip_time", async () => {
    setSnap([local("a", 0, { tipTime: "" }), local("b", 1)]);
    const { container } = render(AllBranchesModal, { repoId: 1 });
    const title = (key: string) => container.querySelector(`[data-row-key='${key}'] .c`)?.getAttribute("title");
    expect(title("l:a")).toBeNull();
    expect(title("l:b")).toBeTruthy();
    expect(container.innerHTML).not.toContain("Invalid Date");
  });
});
