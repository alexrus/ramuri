import { describe, expect, it } from "vitest";
import type { ComposeGroup } from "../generated/ComposeGroup";
import type { ContainerInfo } from "../generated/ContainerInfo";
import { headerButtons, menuItems, shellDisabled, since } from "./headerView";

const c = (over: Partial<ContainerInfo> = {}): ContainerInfo => ({
  key: { project: "shop", service: "api", number: 1 },
  id: "abc",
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

const g = (over: Partial<ComposeGroup> = {}): ComposeGroup => ({
  repoId: 1,
  project: "shop",
  workingDir: "/w/shop",
  configFiles: ["/w/shop/compose.yaml"],
  configFilesMissing: null,
  declaredServices: [],
  notCreated: false,
  configError: null,
  containers: [],
  running: 1,
  tone: "green",
  ...over,
});

const ids = (items: { id: string }[]) => items.map((i) => i.id);

describe("headerButtons", () => {
  it("not_running_shows_start", () => {
    expect(headerButtons(c({ state: "stopped" }))).toEqual(["start"]);
    expect(headerButtons(c({ state: "error", exitCode: 1 }))).toEqual(["start"]);
  });
  it("paused_shows_restart_and_unpause", () => {
    expect(headerButtons(c({ state: "paused" }))).toEqual(["restart", "unpause"]);
  });
  it("running_states_show_restart_and_stop", () => {
    for (const state of ["running", "unhealthy", "starting"] as const) {
      expect(headerButtons(c({ state }))).toEqual(["restart", "stop"]);
    }
  });
});

describe("shellDisabled", () => {
  it("shell_disabled_unless_running", () => {
    expect(shellDisabled(c())).toBeUndefined();
    expect(shellDisabled(c({ state: "stopped" }))).toBe("Container is not running");
    expect(shellDisabled(c({ state: "paused" }))).toBe("Container is not running");
  });
});

describe("menuItems", () => {
  it("running_container_has_every_item_but_rebuild_for_a_pulled_image", () => {
    expect(ids(menuItems(c(), g()))).toEqual(["pause", "recreate", "copyId", "copyExec", "remove"]);
    expect(menuItems(c(), g()).every((i) => i.disabled === undefined)).toBe(true);
  });
  it("rebuild_shown_for_a_locally_built_image", () => {
    expect(ids(menuItems(c({ image: "shop-api" }), g()))).toContain("rebuild");
    expect(ids(menuItems(c({ image: "shop_api:latest" }), g()))).toContain("rebuild");
    expect(ids(menuItems(c({ image: "other-api" }), g()))).not.toContain("rebuild");
  });
  it("pause_hidden_when_not_running", () => {
    const items = menuItems(c({ state: "stopped" }), g());
    expect(ids(items)).not.toContain("pause");
    expect(ids(items)).not.toContain("shell");
  });
  it("menu_disables_compose_actions_when_file_missing", () => {
    const items = menuItems(c({ image: "shop-api" }), g({ configFilesMissing: "/w/shop/compose.yaml" }));
    expect(items.find((i) => i.id === "recreate")?.disabled).toBe("Compose file not found: /w/shop/compose.yaml");
    expect(items.find((i) => i.id === "rebuild")?.disabled).toBe("Compose file not found: /w/shop/compose.yaml");
    expect(items.find((i) => i.id === "remove")?.disabled).toBeUndefined();
  });
});

describe("since", () => {
  const now = Date.parse("2026-11-26T12:00:00Z");
  it("uptime_hours_and_minutes", () => {
    expect(since(c({ startedAt: "2026-11-26T09:46:00Z" }), now)).toBe("up 2h 14m");
  });
  it("uptime_short_and_long", () => {
    expect(since(c({ startedAt: "2026-11-26T11:59:20Z" }), now)).toBe("up 40s");
    expect(since(c({ startedAt: "2026-11-26T11:35:00Z" }), now)).toBe("up 25m");
    expect(since(c({ startedAt: "2026-11-24T09:00:00Z" }), now)).toBe("up 2d 3h");
  });
  it("stopped_minutes_ago", () => {
    expect(since(c({ state: "stopped", finishedAt: "2026-11-26T11:54:00Z" }), now)).toBe("stopped 6 min ago");
    expect(since(c({ state: "error", finishedAt: "2026-11-26T09:00:00Z" }), now)).toBe("stopped 3 h ago");
  });
  it("empty_without_a_time", () => {
    expect(since(c({ state: "stopped" }), now)).toBe("");
    expect(since(c(), now)).toBe("");
  });
});
