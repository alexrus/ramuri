// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { ComposeGroup } from "../generated/ComposeGroup";
import type { ContainerDetails } from "../generated/ContainerDetails";
import type { ContainerInfo } from "../generated/ContainerInfo";
import { flush } from "../terminals/testFakes";
import { resetFakes } from "./testFakes";

const h = vi.hoisted(() => ({
  container: null as ContainerInfo | null,
  group: null as ComposeGroup | null,
  changed: new Set<() => void>(),
  pending: null as null | { resolve: () => void; reject: (e: unknown) => void },
}));
const ipc = vi.hoisted(() => ({
  containerAction: vi.fn(
    (..._args: unknown[]) =>
      new Promise<void>((resolve, reject) => {
        h.pending = { resolve, reject };
      }),
  ),
  attachContainerLogs: vi.fn(async () => "1"),
  detachContainerLogs: vi.fn(async () => {}),
  containerDetails: vi.fn(async (): Promise<ContainerDetails> => ({
    ports: [{ container: "8080/tcp", hostPort: 8080 }],
    image: "shop-api:latest",
    command: "node dist/server.js",
    health: null,
    restartPolicy: "unless-stopped",
    restartCount: 0,
    env: [
      ["NODE_ENV", "development"],
      ["STRIPE_KEY", "sk_live_123"],
    ],
    mounts: [],
    networks: [],
  })),
  containerStats: vi.fn(async () => ({ cpuPercent: 2.4, memUsed: "184MiB", memLimit: "512MiB", netIo: "3MB / 1MB" })),
  openContainerShell: vi.fn(async () => "9"),
  openTerminalLink: vi.fn(async () => {}),
}));
const sel = vi.hoisted(() => ({ select: vi.fn(async () => {}) }));
vi.mock("../ipc", () => ipc);
vi.mock("../stores/containers.svelte", () => ({
  containerByKey: () => h.container,
  groupBy: () => h.group,
  onContainersChanged: (fn: () => void) => {
    h.changed.add(fn);
    return () => h.changed.delete(fn);
  },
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

import ContainerPanel from "./ContainerPanel.svelte";

const key = { project: "shop", service: "api", number: 1 };
const info = (over: Partial<ContainerInfo> = {}): ContainerInfo => ({
  key,
  id: "abc123",
  name: "shop-api-1",
  display: "api",
  state: "running",
  exitCode: null,
  health: null,
  image: "postgres:16",
  startedAt: null,
  finishedAt: null,
  firstPort: null,
  ...over,
});

async function show(c: ContainerInfo = info()) {
  h.container = c;
  h.group = {
    repoId: 1,
    project: "shop",
    workingDir: "/w/shop",
    configFiles: [],
    configFilesMissing: null,
    declaredServices: [],
    notCreated: false,
    configError: null,
    containers: [c],
    running: 1,
    tone: "green",
  };
  render(ContainerPanel, { repoId: 1, key });
  await flush();
}

const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;

async function openMenu() {
  await fireEvent.click(button("More actions"));
}

beforeEach(() => {
  vi.clearAllMocks();
  resetFakes();
  h.pending = null;
  h.changed.clear();
});
afterEach(async () => {
  // Actions are module state: settle the one a test left running.
  h.pending?.resolve();
  await flush();
  cleanup();
});

describe("ContainerPanel", () => {
  it("shows_header", async () => {
    await show();
    expect(screen.getByText("api")).toBeTruthy();
    expect(screen.getByText("shop-api-1")).toBeTruthy();
    expect(screen.getByText("running")).toBeTruthy();
    expect(document.querySelector(".crumb")?.textContent).toBe("shop / api");
  });

  it("remove_asks_confirm", async () => {
    await show();
    await openMenu();
    await fireEvent.click(screen.getByRole("menuitem", { name: "Remove container" }));
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getByText("Remove api?")).toBeTruthy();
    expect(screen.getByText("The container is deleted. Its image and volumes stay.")).toBeTruthy();
    expect(document.activeElement).toBe(button("Cancel"));
    await fireEvent.click(button("Cancel"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.containerAction).not.toHaveBeenCalled();

    await openMenu();
    await fireEvent.click(screen.getByRole("menuitem", { name: "Remove container" }));
    await fireEvent.click(button("Remove"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.containerAction).toHaveBeenCalledWith(1, key, "remove", undefined);
  });

  it("escape_cancels_remove", async () => {
    await show();
    await openMenu();
    await fireEvent.click(screen.getByRole("menuitem", { name: "Remove container" }));
    await fireEvent(screen.getByRole("dialog"), new Event("cancel", { cancelable: true }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.containerAction).not.toHaveBeenCalled();
  });

  it("stop_needs_no_confirm", async () => {
    await show();
    await fireEvent.click(button("Stop"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(ipc.containerAction).toHaveBeenCalledWith(1, key, "stop", undefined);
  });

  it("start_when_stopped", async () => {
    await show(info({ state: "stopped" }));
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
    await fireEvent.click(button("Start"));
    expect(ipc.containerAction).toHaveBeenCalledWith(1, key, "start", undefined);
  });

  it("paused_shows_restart_and_unpause", async () => {
    await show(info({ state: "paused" }));
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
    expect(button("Restart")).toBeTruthy();
    await fireEvent.click(button("Unpause"));
    expect(ipc.containerAction).toHaveBeenCalledWith(1, key, "unpause", undefined);
  });

  it("buttons_disabled_while_action_runs", async () => {
    await show();
    await fireEvent.click(button("Stop"));
    await flush();
    expect(button("Stop").getAttribute("aria-busy")).toBe("true");
    expect(button("Restart").disabled).toBe(true);
    expect(button("More actions").disabled).toBe(true);
    h.pending!.resolve();
    await flush();
    expect(button("Restart").disabled).toBe(false);
    expect(button("Stop").getAttribute("aria-busy")).toBeNull();
  });

  it("failure_shows_toast_with_first_stderr_line", async () => {
    await show();
    await fireEvent.click(button("Restart"));
    h.pending!.reject("docker failed (exit 1): Error response from daemon: boom\nmore detail");
    await flush();
    expect(screen.getByRole("alert").textContent).toContain("Error response from daemon: boom");
    expect(screen.getByRole("alert").textContent).not.toContain("more detail");
    // The strip opens by itself on a failure.
    expect(button("Action output").getAttribute("aria-expanded")).toBe("true");
    expect(screen.getByText(/more detail/)).toBeTruthy();
  });

  it("recreate_streams_output", async () => {
    await show();
    await openMenu();
    await fireEvent.click(screen.getByRole("menuitem", { name: /Recreate/ }));
    expect(ipc.containerAction).toHaveBeenCalledWith(1, key, "recreate", expect.anything());
    expect(button("Action output").getAttribute("aria-expanded")).toBe("true");
  });

  it("open_shell_selects_the_terminal", async () => {
    await show();
    await fireEvent.click(button("Shell"));
    await flush();
    expect(ipc.openContainerShell).toHaveBeenCalledWith(1, key);
    expect(sel.select).toHaveBeenCalledWith({ kind: "terminal", repoId: 1, terminalId: "9" });
  });

  it("shell_button_disabled_when_stopped", async () => {
    await show(info({ state: "stopped" }));
    expect(button("Shell").disabled).toBe(true);
    expect(button("Shell").title).toBe("Container is not running");
  });

  it("shell_not_in_menu", async () => {
    await show();
    await openMenu();
    expect(screen.queryByRole("menuitem", { name: /shell/i })).toBeNull();
  });

  it("env_masked_until_reveal", async () => {
    await show();
    await fireEvent.click(screen.getByRole("tab", { name: "Inspect" }));
    await flush();
    expect(ipc.containerDetails).toHaveBeenCalledWith(1, key);
    expect(screen.queryByText("sk_live_123")).toBeNull();
    expect(screen.getAllByText("••••••••").length).toBe(2);
    await fireEvent.click(button("Reveal values"));
    expect(screen.getByText("sk_live_123")).toBeTruthy();
    expect(screen.getByText("development")).toBeTruthy();
    await fireEvent.click(button("Hide values"));
    expect(screen.queryByText("sk_live_123")).toBeNull();
  });

  it("inspect_refreshes_when_state_changes", async () => {
    await show();
    await fireEvent.click(screen.getByRole("tab", { name: "Inspect" }));
    await flush();
    expect(ipc.containerDetails).toHaveBeenCalledTimes(1);
    h.changed.forEach((fn) => fn());
    await flush();
    expect(ipc.containerDetails).toHaveBeenCalledTimes(1);
    h.container = info({ state: "stopped" });
    h.changed.forEach((fn) => fn());
    await flush();
    expect(ipc.containerDetails).toHaveBeenCalledTimes(2);
  });

  it("port_opens_in_browser", async () => {
    await show();
    await fireEvent.click(screen.getByRole("tab", { name: "Inspect" }));
    await flush();
    await fireEvent.click(screen.getByText("localhost:8080"));
    expect(ipc.openTerminalLink).toHaveBeenCalledWith("http://localhost:8080");
  });
});
