import { describe, expect, it } from "vitest";
import { remoteButtons } from "./availability";

const data = (
  over: any = {},
  upstream: any = { refName: "origin/feat", ahead: 0, behind: 0 },
  upstreamConfigured = upstream != null,
): any => ({
  operation: { kind: "none" },
  localBranches: [{ name: "feat", upstream, upstreamConfigured }],
  ...over,
});

describe("remoteButtons", () => {
  it("push_label_hides_zero", () => {
    const up = (ahead: number) => ({ refName: "origin/feat", ahead, behind: 0 });
    expect(remoteButtons(data({}, up(2)), "feat", ["origin"]).push.label).toEqual({ text: "Push 2", icon: "up" });
    expect(remoteButtons(data({}, up(0)), "feat", ["origin"]).push.label).toEqual({ text: "Push", icon: "up" });
    expect(remoteButtons(data({}, null), "feat", ["origin"]).push.label).toEqual({ text: "Publish", icon: "up" });
  });

  it("pull_label_shows_behind", () => {
    const up = (behind: number) => ({ refName: "origin/feat", ahead: 0, behind });
    expect(remoteButtons(data({}, up(3)), "feat", ["origin"]).pull.label).toEqual({ text: "Pull 3", icon: "down" });
    expect(remoteButtons(data({}, up(0)), "feat", ["origin"]).pull.label).toEqual({ text: "Pull", icon: "down" });
  });

  it("push_disabled_ahead_zero_with_upstream", () => {
    const b = remoteButtons(data(), "feat", ["origin"]);
    expect(b.push.disabled).toBe(true);
  });

  it("pull_disabled_no_upstream", () => {
    const b = remoteButtons(data({}, null), "feat", ["origin"]);
    expect(b.pull).toEqual({ disabled: true, tooltip: "No upstream", label: { text: "Pull", icon: "down" } });
  });

  it("publish_disabled_no_origin", () => {
    const b = remoteButtons(data({}, null), "feat", ["upstream"]);
    expect(b.push).toEqual({ disabled: true, tooltip: "No origin remote", label: { text: "Publish", icon: "up" } });
  });

  it("publish_when_no_upstream", () => {
    const b = remoteButtons(data({}, null), "feat", ["origin"]);
    expect(b.push).toEqual({ disabled: false, tooltip: "Push to origin and set upstream", label: { text: "Publish", icon: "up" } });
  });

  it("publish_enabled_during_operation", () => {
    const b = remoteButtons(data({ operation: { kind: "merge" } }, null), "feat", ["origin"]);
    expect(b.push.disabled).toBe(false);
    expect(b.push.label).toEqual({ text: "Publish", icon: "up" });
  });

  it("gone_upstream_is_push_not_publish", () => {
    // Tracking ref pruned (or local upstream): push follows the config, so it is not a publish.
    const b = remoteButtons(data({}, null, true), "feat", []);
    expect(b.push).toEqual({ disabled: false, tooltip: null, label: { text: "Push", icon: "up" } });
  });

  it("non_origin_upstream_is_push", () => {
    const up = { refName: "refs/remotes/upstream/feat", ahead: 1, behind: 0 };
    expect(remoteButtons(data({}, up), "feat", ["origin", "upstream"]).push.label).toEqual({ text: "Push 1", icon: "up" });
  });

  it("pull_enabled_behind_zero", () => {
    const b = remoteButtons(data(), "feat", ["origin"]);
    expect(b.pull).toEqual({ disabled: false, tooltip: null, label: { text: "Pull", icon: "down" } });
  });

  it("pull_disabled_during_operation_push_enabled", () => {
    const d = data({ operation: { kind: "rebase" } }, { refName: "origin/feat", ahead: 1, behind: 0 });
    const b = remoteButtons(d, "feat", ["origin"]);
    expect(b.pull).toEqual({ disabled: true, tooltip: "A merge or rebase is in progress", label: { text: "Pull", icon: "down" } });
    expect(b.push.disabled).toBe(false);
  });

  it("not_on_a_branch_disables_both", () => {
    // Detached HEAD, or "HEAD" during a rebase: no local branch of that name.
    const b = remoteButtons(data(), "HEAD", ["origin"]);
    expect(b.pull).toEqual({ disabled: true, tooltip: "Not on a branch", label: { text: "Pull", icon: "down" } });
    expect(b.push).toEqual({ disabled: true, tooltip: "Not on a branch", label: { text: "Push", icon: "up" } });
  });
});
