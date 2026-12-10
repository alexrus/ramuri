// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  status: { kind: "fresh" } as any,
  data: null as any,
  state: { repoId: 1, stats: null, statsError: null, stashes: { version: 1, stashes: [{ index: 0, sha: "s0", message: "wip", branch: null, fileCount: 1, createdAt: 0 }] }, stashError: null } as any,
}));
const ipc = vi.hoisted(() => ({
  revealRepo: vi.fn(),
  applyStash: vi.fn(),
  dropStash: vi.fn(),
  locateRepo: vi.fn(async (..._a: unknown[]) => ({})),
  rescanRepo: vi.fn(async (_id: number) => {}),
  removeRepo: vi.fn(async (_id: number) => {}),
  openGithubUrl: vi.fn(),
  fetchRepo: vi.fn(),
}));

vi.mock("../ipc", () => ipc);
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: async () => "/new/place" }));
vi.mock("@tauri-apps/api/path", () => ({ homeDir: async () => "/Users/demo" }));
vi.mock("./store.svelte", () => ({ repoDetails: { state: h.state, show: vi.fn(), hide: vi.fn(), reloadStashes: vi.fn() } }));
const openSettings = vi.hoisted(() => vi.fn(async (_s?: string) => true));
vi.mock("../stores/selection.svelte", () => ({
  openSettings: (s?: string) => openSettings(s),
  selection: { get repos() { return [{ id: 1, root: "/w/core", name: "core", identity: null, parent: null }]; } },
}));
vi.mock("../stores/snapshots.svelte", () => ({ snapshots: { get: () => ({ data: h.data, status: h.status }) } }));
vi.mock("../stores/repoStates.svelte", () => ({
  repoStates: { get: () => ({ lastFetch: null, baseOverride: null, autoFetchEnabled: true }) },
  patchRepoState: vi.fn(),
}));
vi.mock("../stores/jobs.svelte", () => ({ jobs: { running: () => null, busy: () => false } }));
vi.mock("../stores/terminals.svelte", () => ({ runningTerminals: () => [] }));
vi.mock("../stores/github.svelte", () => ({
  githubStatuses: new Proxy({}, { get: () => undefined }),
  githubAuth: { get value() { return { kind: "signedOut" }; } },
  openPrs: () => null,
}));

import RepoDetails from "./RepoDetails.svelte";

const data = () => ({
  base: { name: "main", source: { kind: "auto" } },
  operation: { kind: "none" },
  localBranches: [{ name: "main" }],
  remoteBranches: [],
  stashCount: 1,
});
const btn = (name: string | RegExp) => screen.getByRole("button", { name }) as HTMLButtonElement;

beforeEach(() => {
  h.status = { kind: "fresh" };
  h.data = data();
  Object.values(ipc).forEach((f) => f.mockClear());
});
afterEach(cleanup);

describe("repo details error states", () => {
  it("folder_missing_shows_locate_and_remove_only", async () => {
    h.data = null;
    h.status = { kind: "error", errorKind: "folderMissing", message: "" };
    render(RepoDetails, { repoId: 1 });
    expect(screen.getByText("Folder not found")).toBeTruthy();
    expect(screen.getAllByText("/w/core").length).toBeGreaterThan(0);
    expect(screen.queryByText("Repository settings")).toBeNull();
    expect(screen.queryByText("Stashes")).toBeNull();
    await fireEvent.click(btn("Locate…"));
    await waitFor(() => expect(ipc.locateRepo).toHaveBeenCalledWith(1, "/new/place"));
    expect(btn("Remove repository…")).toBeTruthy();
  });

  it("unreadable_disables_fetch_and_stash_actions", async () => {
    h.status = { kind: "error", errorKind: "unreadable", message: "index corrupt" };
    render(RepoDetails, { repoId: 1 });
    expect(screen.getByText("index corrupt")).toBeTruthy();
    expect(btn("Fetch").disabled).toBe(true);
    expect(btn("Apply").disabled).toBe(true);
    expect(btn("Drop").disabled).toBe(true);
    expect(btn("Remove repository…").disabled).toBe(false);
    await fireEvent.click(btn("Retry"));
    expect(ipc.rescanRepo).toHaveBeenCalledWith(1);
  });

  it("first_load_shows_skeletons", () => {
    h.data = null;
    h.status = { kind: "firstLoad" };
    render(RepoDetails, { repoId: 1 });
    expect(screen.getAllByTestId("section-skeleton").length).toBe(4);
  });
});
