// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { ComposeGroup } from "../generated/ComposeGroup";
import type { ContainerInfo } from "../generated/ContainerInfo";
import { flush } from "../terminals/testFakes";
import { resetFakes } from "./testFakes";

const h = vi.hoisted(() => ({
  group: null as ComposeGroup | null,
  pending: [] as { resolve: () => void; reject: (e: unknown) => void }[],
}));
const pend = () =>
  new Promise<void>((resolve, reject) => {
    h.pending.push({ resolve, reject });
  });
const ipc = vi.hoisted(() => ({
  groupAction: vi.fn((..._args: unknown[]) => pend()),
  containerAction: vi.fn((..._args: unknown[]) => pend()),
  attachContainerLogs: vi.fn(async (..._args: unknown[]) => "1"),
  detachContainerLogs: vi.fn(async () => {}),
  openInEditor: vi.fn(async () => {}),
  openTerminalLink: vi.fn(async () => {}),
}));
const sel = vi.hoisted(() => ({ select: vi.fn(async () => {}) }));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/containers.svelte", () => ({
  groupBy: () => h.group,
  onContainersChanged: () => () => {},
}));
vi.mock("../stores/selection.svelte", () => ({
  select: sel.select,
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

import ComposeGroupPanel from "./ComposeGroupPanel.svelte";

const info = (service: string, over: Partial<ContainerInfo> = {}): ContainerInfo => ({
  key: { project: "shop", service, number: 1 },
  id: `id-${service}`,
  name: `shop-${service}-1`,
  display: service,
  state: "running",
  exitCode: null,
  health: null,
  image: `${service}:latest`,
  startedAt: null,
  finishedAt: null,
  firstPort: null,
  ...over,
});

async function show(over: Partial<ComposeGroup> = {}) {
  const containers = over.containers ?? [info("api", { firstPort: 8080 }), info("worker", { state: "stopped" })];
  h.group = {
    repoId: 1,
    project: "shop",
    workingDir: "/w/shop",
    configFiles: ["/w/shop/docker-compose.yml", "/w/shop/docker-compose.override.yml"],
    configFilesMissing: null,
    containers,
    running: containers.filter((c) => c.state === "running").length,
    tone: "yellow",
    ...over,
  };
  render(ComposeGroupPanel, { repoId: 1, project: "shop" });
  await flush();
}

const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
const item = (name: string | RegExp) => screen.getByRole("menuitem", { name }) as HTMLButtonElement;
const openMenu = () => fireEvent.click(button("More actions"));

beforeEach(() => {
  vi.clearAllMocks();
  resetFakes();
  h.pending = [];
});
afterEach(async () => {
  // Actions are module state: settle the ones a test left running.
  h.pending.forEach((p) => p.resolve());
  await flush();
  cleanup();
});

describe("ComposeGroupPanel", () => {
  it("shows_header", async () => {
    await show();
    expect(screen.getByText("1 of 2 running")).toBeTruthy();
    expect(screen.getByText("docker-compose.yml, docker-compose.override.yml")).toBeTruthy();
    expect(screen.getByText("localhost:8080")).toBeTruthy();
  });

  it("down_asks_confirm", async () => {
    await show();
    await openMenu();
    await fireEvent.click(item("Down (remove containers)…"));
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getByText("Down shop?")).toBeTruthy();
    expect(screen.getByText("Removes the containers of shop. Volumes stay.")).toBeTruthy();
    await fireEvent.click(button("Cancel"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.groupAction).not.toHaveBeenCalled();

    await openMenu();
    await fireEvent.click(item("Down (remove containers)…"));
    await fireEvent.click(button("Down"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.groupAction).toHaveBeenCalledWith(1, "shop", "down", undefined);
  });

  it("down_volumes_copy_mentions_data_loss", async () => {
    await show();
    await openMenu();
    await fireEvent.click(item("Down + remove volumes…"));
    expect(screen.getByText("Down shop and remove volumes?")).toBeTruthy();
    expect(screen.getByText("Removes the containers and their volumes. Data in those volumes is lost.")).toBeTruthy();
    expect(ipc.groupAction).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("dialog").querySelector(".danger-fill") as HTMLButtonElement);
    expect(ipc.groupAction).toHaveBeenCalledWith(1, "shop", "downVolumes", undefined);
  });

  it("start_all_no_confirm", async () => {
    await show();
    await fireEvent.click(button("Start all"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.groupAction).toHaveBeenCalledWith(1, "shop", "start", undefined);
    await flush();
    expect(button("Start all").getAttribute("aria-busy")).toBe("true");
    expect(button("Stop all").disabled).toBe(true);
    expect(button("More actions").disabled).toBe(true);
  });

  it("rebuild_streams_output", async () => {
    await show();
    await openMenu();
    await fireEvent.click(item(/Rebuild & up/));
    expect(ipc.groupAction).toHaveBeenCalledWith(1, "shop", "rebuildUp", expect.anything());
    expect(button("Action output").getAttribute("aria-expanded")).toBe("true");
  });

  it("row_click_selects_container", async () => {
    await show();
    await fireEvent.click(screen.getByText("api", { selector: ".nm" }));
    expect(sel.select).toHaveBeenCalledWith({
      kind: "container",
      repoId: 1,
      key: { project: "shop", service: "api", number: 1 },
    });
    sel.select.mockClear();
    // Inline buttons act on their row only, without selecting it.
    await fireEvent.click(button("Stop api"));
    expect(ipc.containerAction).toHaveBeenCalledWith(1, { project: "shop", service: "api", number: 1 }, "stop", undefined);
    await fireEvent.click(button("Start worker"));
    expect(ipc.containerAction).toHaveBeenCalledWith(1, { project: "shop", service: "worker", number: 1 }, "start", undefined);
    await fireEvent.click(screen.getByText("localhost:8080"));
    expect(ipc.openTerminalLink).toHaveBeenCalledWith("http://localhost:8080");
    expect(sel.select).not.toHaveBeenCalled();
  });

  it("compose_actions_disabled_when_file_missing", async () => {
    await show({ configFilesMissing: "/w/shop/docker-compose.yml" });
    await openMenu();
    const tip = "Compose file not found: /w/shop/docker-compose.yml";
    for (const name of [/Rebuild & up/, /Pull & up/, "Down (remove containers)…", "Down + remove volumes…"]) {
      const it = item(name);
      expect(it.getAttribute("aria-disabled")).toBe("true");
      expect(it.title).toBe(tip);
      await fireEvent.click(it);
    }
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.groupAction).not.toHaveBeenCalled();
    await fireEvent.click(button("Restart all"));
    expect(ipc.groupAction).toHaveBeenCalledWith(1, "shop", "restart", undefined);
  });

  it("open_compose_file_relative_and_hidden_outside_repo", async () => {
    await show();
    await openMenu();
    await fireEvent.click(item("Open compose file"));
    expect(ipc.openInEditor).toHaveBeenCalledWith(1, "docker-compose.yml");
    cleanup();
    await show({ configFiles: ["/elsewhere/docker-compose.yml"] });
    await openMenu();
    expect(screen.queryByRole("menuitem", { name: "Open compose file" })).toBeNull();
  });

  it("service_filter_reattaches_logs", async () => {
    await show();
    expect(ipc.attachContainerLogs).toHaveBeenLastCalledWith(
      { kind: "group", repo: 1, project: "shop", service: null },
      expect.anything(),
      expect.anything(),
      expect.anything(),
    );
    const select = screen.getByRole("combobox", { name: "Service" }) as HTMLSelectElement;
    await fireEvent.change(select, { target: { value: "worker" } });
    await flush();
    expect(ipc.attachContainerLogs).toHaveBeenLastCalledWith(
      { kind: "group", repo: 1, project: "shop", service: "worker" },
      expect.anything(),
      expect.anything(),
      expect.anything(),
    );
  });
});
