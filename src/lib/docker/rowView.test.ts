import { describe, expect, it } from "vitest";
import type { ComposeGroup } from "../generated/ComposeGroup";
import type { ContainerInfo } from "../generated/ContainerInfo";
import { configErrorSummary, containerRowView, groupRowView, statePill } from "./rowView";

const c = (over: Partial<ContainerInfo> = {}): ContainerInfo => ({
  key: { project: "shop", service: "api", number: 1 },
  id: "abc",
  name: "shop-api-1",
  display: "api",
  state: "running",
  exitCode: null,
  health: null,
  image: "img",
  startedAt: null,
  finishedAt: null,
  firstPort: null,
  ...over,
});

describe("containerRowView", () => {
  it("running", () => {
    expect(containerRowView(c())).toEqual({
      icon: "box",
      tone: "running",
      text: "api",
      title: "shop-api-1 — api",
    });
  });
  it("unhealthy", () => {
    const v = containerRowView(c({ display: "grafana", name: "g-1", state: "unhealthy" }));
    expect(v).toMatchObject({ icon: "warn", tone: "warn", text: "grafana · unhealthy", title: "g-1 — grafana · unhealthy" });
  });
  it("starting_restarting", () => {
    const v = containerRowView(c({ display: "prometheus", state: "starting" }));
    expect(v).toMatchObject({ icon: "spin", tone: "busy", text: "prometheus · restarting" });
  });
  it("starting_by_health", () => {
    const v = containerRowView(c({ display: "prometheus", state: "starting", health: "starting" }));
    expect(v.text).toBe("prometheus · starting");
  });
  it("paused", () => {
    const v = containerRowView(c({ display: "loki", state: "paused" }));
    expect(v).toMatchObject({ icon: "pause", tone: "muted", text: "loki · paused" });
  });
  it("stopped", () => {
    const v = containerRowView(c({ display: "mysql", state: "stopped" }));
    expect(v).toMatchObject({ icon: "box", tone: "stopped", text: "mysql · stopped" });
  });
  it("error_with_code", () => {
    const v = containerRowView(c({ display: "worker", state: "error", exitCode: 1 }));
    expect(v).toMatchObject({ icon: "boxX", tone: "error", text: "worker · exited 1" });
  });
  it("error_dead_without_code", () => {
    const v = containerRowView(c({ display: "worker", state: "error", exitCode: null }));
    expect(v.text).toBe("worker · exited");
  });
});

describe("groupRowView", () => {
  const g = (tone: ComposeGroup["tone"], running: number, total: number): ComposeGroup => ({
    repoId: 1,
    project: "shop",
    workingDir: "/r",
    configFiles: [],
    configFilesMissing: null,
    declaredServices: [],
    notCreated: false,
    configError: null,
    containers: Array.from({ length: total }, () => c()),
    running,
    tone,
  });
  it("tones_and_count", () => {
    expect(groupRowView(g("red", 1, 4))).toEqual({ tone: "red", count: "1/4" });
    expect(groupRowView(g("yellow", 2, 4)).tone).toBe("yellow");
    expect(groupRowView(g("green", 4, 4))).toEqual({ tone: "green", count: "4/4" });
    expect(groupRowView(g("grey", 0, 2))).toEqual({ tone: "grey", count: "0/2" });
  });
  it("not_created", () => {
    expect(groupRowView({ ...g("grey", 0, 0), notCreated: true, declaredServices: ["a"] })).toEqual({
      tone: "notCreated",
      count: "not created",
    });
  });
  it("invalid_compose", () => {
    expect(groupRowView({ ...g("grey", 0, 0), notCreated: true, configError: "boom" })).toEqual({
      tone: "invalid",
      count: "invalid compose",
    });
  });
});

describe("configErrorSummary", () => {
  it("skips_warning_lines", () => {
    const err = "WARN[0000] /r/compose.yaml: the attribute `version` is obsolete\nservices.api.image must be a string";
    expect(configErrorSummary(err)).toBe("services.api.image must be a string");
    expect(configErrorSummary('time="x" level=warning msg="old"\n\nyaml: bad')).toBe("yaml: bad");
  });
  it("falls_back_to_first_line", () => {
    expect(configErrorSummary("WARN[0000] only a warning\nWARN again")).toBe("WARN[0000] only a warning");
    expect(configErrorSummary("boom")).toBe("boom");
  });
});

describe("statePill", () => {
  it("running_is_green", () => {
    expect(statePill(c())).toEqual({ text: "running", tone: "green" });
  });
  it("unhealthy_and_starting_are_yellow", () => {
    expect(statePill(c({ state: "unhealthy" }))).toEqual({ text: "unhealthy", tone: "yellow" });
    expect(statePill(c({ state: "starting" }))).toEqual({ text: "starting", tone: "yellow" });
  });
  it("paused_and_stopped_are_grey", () => {
    expect(statePill(c({ state: "paused" }))).toEqual({ text: "paused", tone: "grey" });
    expect(statePill(c({ state: "stopped" }))).toEqual({ text: "stopped", tone: "grey" });
  });
  it("error_shows_exit_code_when_known", () => {
    expect(statePill(c({ state: "error", exitCode: 1 }))).toEqual({ text: "exited 1", tone: "red" });
    expect(statePill(c({ state: "error" }))).toEqual({ text: "exited", tone: "red" });
  });
});
