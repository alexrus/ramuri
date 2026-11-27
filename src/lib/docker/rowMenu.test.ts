import { describe, expect, it } from "vitest";
import type { ContainerInfo } from "../generated/ContainerInfo";
import { containerMenuItems, groupMenuItems, notCreatedGroupMenuItems } from "./rowMenu";

const c = (over: Partial<ContainerInfo> = {}): ContainerInfo => ({
  key: { project: "shop", service: "api", number: 1 },
  id: "abc",
  name: "shop-api-1",
  display: "api",
  state: "running",
  exitCode: null,
  health: null,
  image: "shop-api",
  startedAt: null,
  finishedAt: null,
  firstPort: null,
  ...over,
});

const ids = (items: { id: string }[]) => items.map((i) => i.id);
const shell = (items: { id: string; disabled?: boolean; tooltip?: string }[]) => items.find((i) => i.id === "shell");

describe("containerMenuItems", () => {
  it("stopped_offers_start_restart_and_disabled_shell", () => {
    const items = containerMenuItems(c({ state: "stopped" }));
    expect(ids(items)).toEqual(["start", "restart", "shell"]);
    expect(shell(items)).toMatchObject({ disabled: true, tooltip: "Container is not running" });
  });

  it("running_offers_stop_restart_pause_shell", () => {
    const items = containerMenuItems(c());
    expect(ids(items)).toEqual(["stop", "restart", "pause", "shell"]);
    expect(items.map((i) => i.label)).toEqual(["Stop", "Restart", "Pause", "Shell"]);
    expect(shell(items)?.disabled).toBeFalsy();
  });

  it("paused_offers_unpause_not_pause_or_stop", () => {
    const items = containerMenuItems(c({ state: "paused" }));
    expect(ids(items)).toEqual(["restart", "unpause", "shell"]);
    expect(shell(items)?.disabled).toBe(true);
  });

  it("never_offers_destructive_items", () => {
    for (const state of ["running", "stopped", "paused", "error"] as const) {
      const got = ids(containerMenuItems(c({ state })));
      for (const bad of ["remove", "recreate", "rebuild"]) expect(got).not.toContain(bad);
    }
  });
});

describe("groupMenuItems", () => {
  it("group_items", () => {
    expect(groupMenuItems().map((i) => i.label)).toEqual(["Start all", "Stop all", "Restart all"]);
    expect(ids(groupMenuItems())).toEqual(["start", "stop", "restart"]);
  });
});

describe("notCreatedGroupMenuItems", () => {
  it("up_and_open_only", () => {
    expect(notCreatedGroupMenuItems()).toEqual([
      { id: "up", label: "Up" },
      { id: "open", label: "Open compose file" },
    ]);
  });
});
