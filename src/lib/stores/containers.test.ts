import { beforeEach, describe, expect, it, vi } from "vitest";

const h = vi.hoisted(() => ({ handler: null as null | ((l: any) => void), list: { rev: 0, groups: [] } as any }));
vi.mock("../ipc", () => ({
  on: async (_e: string, fn: (l: any) => void) => {
    h.handler = fn;
    return () => {};
  },
  listContainers: async () => h.list,
}));

import { containerByKey, groupBy, groupsFor, initContainers, onContainersChanged, runningContainerLabels } from "./containers.svelte";

const ct = (service: string, state = "running", display = service) => ({
  key: { project: "shop", service, number: 1 },
  display,
  state,
});
const grp = (repoId: number, project: string, containers: any[]) => ({ repoId, project, containers });

describe("containers store", () => {
  beforeEach(async () => {
    h.list = { rev: 5, groups: [grp(1, "shop", [ct("api"), ct("db", "stopped")]), grp(2, "other", [])] };
    await initContainers();
  });

  it("groupsFor_filters_by_repo", () => {
    expect(groupsFor(1).map((g) => g.project)).toEqual(["shop"]);
    expect(groupsFor(2).map((g) => g.project)).toEqual(["other"]);
    expect(groupsFor(3)).toEqual([]);
  });

  it("older_rev_ignored", () => {
    const seen = vi.fn();
    onContainersChanged(seen);
    h.handler!({ rev: 4, groups: [] });
    expect(groupsFor(1)).toHaveLength(1);
    expect(seen).not.toHaveBeenCalled();
    h.handler!({ rev: 6, groups: [] });
    expect(groupsFor(1)).toHaveLength(0);
    expect(seen).toHaveBeenCalledTimes(1);
  });

  it("lookups_and_labels", () => {
    h.handler!({ rev: 10, groups: [grp(1, "shop", [ct("api"), ct("db", "stopped"), ct("web", "unhealthy"), ct("w", "paused")])] });
    expect(groupBy(1, "shop")?.project).toBe("shop");
    expect(groupBy(2, "shop")).toBeNull();
    expect(containerByKey(1, { project: "shop", service: "db", number: 1 })?.state).toBe("stopped");
    expect(containerByKey(1, { project: "shop", service: "zz", number: 1 })).toBeNull();
    expect(runningContainerLabels(1)).toEqual(["api (shop)", "web (shop)"]);
  });
});
