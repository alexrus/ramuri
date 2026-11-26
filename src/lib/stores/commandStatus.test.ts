import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../ipc", () => ({ on: async () => () => {} }));

import { commandStatus, commandText, HOLD_MS, onCommand, resetCommandStatus } from "./commandStatus.svelte";
import type { CommandEvent } from "../generated/CommandEvent";

const started = (id: number, args: string[] = ["push", "origin", "x"], program = "git"): CommandEvent => ({
  id,
  repoId: 1,
  program,
  args,
  phase: { kind: "started" },
});
const finished = (id: number, ok = true, args: string[] = ["push", "origin", "x"]): CommandEvent => ({
  id,
  repoId: 1,
  program: "git",
  args,
  phase: { kind: "finished", ok },
});

describe("commandStatus", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    resetCommandStatus();
  });
  afterEach(() => vi.useRealTimers());

  it("shows running command on start", () => {
    onCommand(started(1));
    expect(commandStatus.current).toEqual({ id: 1, text: "git push origin x", state: "running" });
  });

  it("marks ok and clears after 60s", () => {
    expect(HOLD_MS).toBe(60_000);
    onCommand(started(1));
    onCommand(finished(1));
    expect(commandStatus.current?.state).toBe("ok");
    vi.advanceTimersByTime(59_999);
    expect(commandStatus.current?.id).toBe(1);
    vi.advanceTimersByTime(1);
    expect(commandStatus.current).toBeNull();
  });

  it("failed finish shows failed", () => {
    onCommand(started(1));
    onCommand(finished(1, false));
    expect(commandStatus.current?.state).toBe("failed");
  });

  it("new command replaces old within hold", () => {
    onCommand(started(1));
    onCommand(finished(1));
    vi.advanceTimersByTime(10_000);
    onCommand(started(2, ["fetch"]));
    expect(commandStatus.current).toEqual({ id: 2, text: "git fetch", state: "running" });
  });

  it("stale finish ignored", () => {
    onCommand(started(1));
    onCommand(started(2, ["fetch"]));
    onCommand(finished(1));
    expect(commandStatus.current).toEqual({ id: 2, text: "git fetch", state: "running" });
  });

  it("old timer does not clear newer running command", () => {
    onCommand(started(1));
    onCommand(finished(1));
    onCommand(started(2, ["fetch"]));
    vi.advanceTimersByTime(70_000);
    expect(commandStatus.current).toEqual({ id: 2, text: "git fetch", state: "running" });
  });

  it("commandText quotes args with spaces", () => {
    expect(commandText("git", ["checkout", "my branch"])).toBe("git checkout 'my branch'");
    expect(commandText("docker", ["compose", "-p", "web", "restart"])).toBe("docker compose -p web restart");
  });
});
