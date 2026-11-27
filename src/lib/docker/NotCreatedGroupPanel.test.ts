// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SvelteMap } from "svelte/reactivity";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { ComposeGroup } from "../generated/ComposeGroup";
import { flush, frame } from "../terminals/testFakes";
import { FakeChannel, resetFakes } from "./testFakes";

const h = vi.hoisted(() => ({
  group: null as ComposeGroup | null,
  live: null as unknown as SvelteMap<string, ComposeGroup>,
  pending: [] as { resolve: () => void; reject: (e: unknown) => void }[],
}));
const ipc = vi.hoisted(() => ({
  groupAction: vi.fn(
    (..._args: unknown[]) =>
      new Promise<void>((resolve, reject) => {
        h.pending.push({ resolve, reject });
      }),
  ),
  containerAction: vi.fn(async (..._args: unknown[]) => {}),
  attachContainerLogs: vi.fn(async (..._args: unknown[]) => "1"),
  detachContainerLogs: vi.fn(async () => {}),
  openInEditor: vi.fn(async (..._args: unknown[]) => {}),
  openTerminalLink: vi.fn(async () => {}),
}));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/containers.svelte", () => ({
  groupBy: () => h.live.get("g") ?? h.group,
  onContainersChanged: () => () => {},
}));
vi.mock("../stores/selection.svelte", () => ({
  select: vi.fn(async () => {}),
  selection: {
    get repos() {
      return [{ id: 1, root: "/w/shop", name: "shop", identity: null, parent: null }];
    },
  },
}));
vi.mock("@tauri-apps/api/core", async () => ({ Channel: (await import("./testFakes")).FakeChannel }));
vi.mock("@xterm/xterm", async () => (await import("./testFakes")).xtermModule);
vi.mock("@xterm/addon-fit", async () => (await import("./testFakes")).fitModule);
vi.mock("@xterm/addon-search", async () => (await import("./testFakes")).searchModule);

import ComposeGroupDetail from "./ComposeGroupDetail.svelte";
import { actionLog, dockerOps, dropActionLog, groupScope } from "./dockerOps.svelte";
import NotCreatedGroupPanel from "./NotCreatedGroupPanel.svelte";

h.live = new SvelteMap();

function setGroup(over: Partial<ComposeGroup> = {}) {
  h.group = {
    repoId: 1,
    project: "shop",
    workingDir: "/w/shop",
    configFiles: ["/w/shop/compose.yml"],
    configFilesMissing: null,
    declaredServices: ["api", "worker"],
    notCreated: true,
    configError: null,
    containers: [],
    running: 0,
    tone: "grey",
    ...over,
  };
}

const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;

beforeEach(() => {
  vi.clearAllMocks();
  resetFakes();
  h.pending = [];
  h.live.clear();
});
afterEach(async () => {
  h.pending.forEach((p) => p.resolve());
  await flush();
  cleanup();
  // The output strip is module state too; `ComposeGroupDetail` drops it, a bare panel does not.
  dropActionLog(groupScope(1, "shop"));
});

describe("NotCreatedGroupPanel", () => {
  it("shows_services_and_up", async () => {
    setGroup();
    render(NotCreatedGroupPanel, { repoId: 1, project: "shop" });
    await flush();
    expect(screen.getByText("Not created")).toBeTruthy();
    expect(screen.getByText("api")).toBeTruthy();
    expect(screen.getByText("worker")).toBeTruthy();
    expect(screen.getByText("compose.yml")).toBeTruthy();
    expect(screen.getByText("Not started yet. Up creates and starts the containers.")).toBeTruthy();
    expect(button("Up")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Start all" })).toBeNull();
  });

  it("up_calls_group_action_up", async () => {
    setGroup();
    render(NotCreatedGroupPanel, { repoId: 1, project: "shop" });
    await flush();
    await fireEvent.click(button("Up"));
    expect(ipc.groupAction).toHaveBeenCalledWith(1, "shop", "up", expect.anything());
  });

  it("open_compose_file_in_menu", async () => {
    setGroup();
    render(NotCreatedGroupPanel, { repoId: 1, project: "shop" });
    await flush();
    await fireEvent.click(button("More actions"));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Open compose file" }));
    expect(ipc.openInEditor).toHaveBeenCalledWith(1, "compose.yml");
  });

  it("invalid_shows_error", async () => {
    setGroup({ configError: "services.api.image must be a string\n" });
    render(NotCreatedGroupPanel, { repoId: 1, project: "shop" });
    await flush();
    expect(screen.getByText("Invalid compose")).toBeTruthy();
    expect(screen.queryByText("Not created")).toBeNull();
    expect(screen.getByText("services.api.image must be a string")).toBeTruthy();
    expect(document.querySelector("pre")?.textContent).toBe("services.api.image must be a string");
    expect(screen.queryByText("Not started yet. Up creates and starts the containers.")).toBeNull();
    expect(button("Up").disabled).toBe(false);
  });

  it("invalid_pill_is_warning_and_keeps_full_stderr", async () => {
    setGroup({ configError: "WARN[0000] the attribute `version` is obsolete\nservices.api.image must be a string" });
    render(NotCreatedGroupPanel, { repoId: 1, project: "shop" });
    await flush();
    const pill = screen.getByText("Invalid compose");
    expect(pill.classList.contains("yellow")).toBe(true);
    expect(pill.classList.contains("red")).toBe(false);
    expect(pill.getAttribute("title")).toBe("services.api.image must be a string");
    expect(document.querySelector("pre")?.textContent).toBe(
      "WARN[0000] the attribute `version` is obsolete\nservices.api.image must be a string",
    );
  });

  it("switches_to_group_panel_when_created", async () => {
    setGroup();
    h.live.set("g", h.group!);
    render(ComposeGroupDetail, { repoId: 1, project: "shop" });
    await flush();
    expect(screen.getByText("Not created")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Start all" })).toBeNull();
    setGroup({
      notCreated: false,
      declaredServices: [],
      running: 1,
      tone: "green",
      containers: [
        {
          key: { project: "shop", service: "api", number: 1 },
          id: "id-api",
          name: "shop-api-1",
          display: "api",
          state: "running",
          exitCode: null,
          health: null,
          image: "api:latest",
          startedAt: null,
          finishedAt: null,
          firstPort: null,
        },
      ],
    });
    h.live.set("g", h.group!);
    await flush();
    expect(button("Start all")).toBeTruthy();
    expect(screen.queryByText("Not created")).toBeNull();
  });

  const created = (): ComposeGroup => ({
    ...h.group!,
    notCreated: false,
    declaredServices: [],
    running: 1,
    tone: "green",
    containers: [
      {
        key: { project: "shop", service: "api", number: 1 },
        id: "id-api",
        name: "shop-api-1",
        display: "api",
        state: "running",
        exitCode: null,
        health: null,
        image: "api:latest",
        startedAt: null,
        finishedAt: null,
        firstPort: null,
      },
    ],
  });
  const strip = () => document.querySelector("pre")?.textContent ?? "";

  it("up_output_continues_in_group_panel", async () => {
    setGroup();
    h.live.set("g", h.group!);
    render(ComposeGroupDetail, { repoId: 1, project: "shop" });
    await flush();
    await fireEvent.click(button("Up"));
    FakeChannel.made[0].onmessage(frame(0, "Pulling api\nContainer shop-api-1 Created\n"));
    await flush();
    expect(strip()).toContain("Container shop-api-1 Created");
    // `up -d` created the containers: the re-list flips the group mid-run.
    h.live.set("g", created());
    await flush();
    expect(button("Start all")).toBeTruthy();
    expect(strip()).toContain("Pulling api");
    expect(strip()).toContain("Container shop-api-1 Created");
    FakeChannel.made[0].onmessage(frame(36, "Container shop-api-1 Starting\n"));
    h.pending[0].reject(new Error("docker failed (exit 1): port is already allocated"));
    await flush();
    expect(strip()).toContain("Container shop-api-1 Starting");
    expect(strip()).toContain("port is already allocated");
  });

  it("leaving_the_panel_drops_its_output", async () => {
    setGroup();
    h.live.set("g", h.group!);
    const r = render(ComposeGroupDetail, { repoId: 1, project: "shop" });
    await flush();
    await fireEvent.click(button("Up"));
    FakeChannel.made[0].onmessage(frame(0, "Pulling api\n"));
    await flush();
    expect(actionLog(groupScope(1, "shop")).shown).toBe(true);
    r.unmount();
    await flush();
    expect(actionLog(groupScope(1, "shop")).shown).toBe(false);
    expect(actionLog(groupScope(1, "shop")).lines).toEqual([]);
  });

  it("failed_up_after_switch_keeps_error", async () => {
    setGroup();
    h.live.set("g", h.group!);
    render(ComposeGroupDetail, { repoId: 1, project: "shop" });
    await flush();
    await fireEvent.click(button("Up"));
    expect(dockerOps.running(groupScope(1, "shop"))).toBe("up");
    h.live.set("g", { ...h.group!, notCreated: false, declaredServices: [], containers: [] });
    await flush();
    expect(screen.queryByText("Not created")).toBeNull();
    expect(dockerOps.running(groupScope(1, "shop"))).toBe("up");
    h.pending[0].reject(new Error("docker failed (exit 1): pull access denied"));
    await flush();
    expect(dockerOps.running(groupScope(1, "shop"))).toBeNull();
    expect(screen.getByRole("alert").textContent).toContain("pull access denied");
  });
});
