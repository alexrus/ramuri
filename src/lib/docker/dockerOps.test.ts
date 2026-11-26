import { beforeEach, describe, expect, it, vi } from "vitest";
vi.mock("@tauri-apps/api/core", async () => ({ Channel: (await import("./testFakes")).FakeChannel }));
import { ActionLog, attempt, dockerOps, runAction } from "./dockerOps.svelte";
import { FakeChannel, resetFakes } from "./testFakes";

beforeEach(() => resetFakes());

describe("runAction", () => {
  it("short_action_gets_no_channel_and_keeps_output_hidden", async () => {
    const log = new ActionLog();
    const fn = vi.fn(async (_ch?: unknown) => {});
    await runAction("group:1:a", "start", log, false, fn);
    expect(fn).toHaveBeenCalledWith(undefined);
    expect(log.shown).toBe(false);
    expect(log.open).toBe(false);
  });

  it("streamed_action_gets_a_channel_and_shows_output", async () => {
    const log = new ActionLog();
    const fn = vi.fn(async (_ch?: unknown) => {});
    await runAction("group:1:b", "rebuildUp", log, true, fn);
    expect(fn.mock.calls[0][0]).toBe(FakeChannel.made[0]);
    expect(log.shown).toBe(true);
    expect(log.open).toBe(true);
  });

  it("failure_shows_output_with_prefix", async () => {
    const log = new ActionLog();
    await runAction("group:1:c", "stop", log, false, () => Promise.reject("docker failed (exit 1): boom"), "api: ");
    expect(log.shown).toBe(true);
    expect(log.open).toBe(true);
    expect(log.lines).toEqual(["api: docker failed (exit 1): boom"]);
    expect(dockerOps.error("group:1:c")?.message).toBe("boom");
    dockerOps.dismiss("group:1:c");
  });
});

describe("attempt", () => {
  it("failure_becomes_a_toast", async () => {
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    await attempt("group:1:d", "open_in_editor", () => Promise.reject("nope"));
    expect(dockerOps.error("group:1:d")?.message).toBe("nope");
    expect(spy).toHaveBeenCalled();
    dockerOps.dismiss("group:1:d");
    spy.mockRestore();
  });

  it("returns_this_attempts_error_and_clears_an_old_one", async () => {
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    dockerOps.fail("group:1:e", "old");
    expect(await attempt("group:1:e", "x", async () => {})).toBeNull();
    expect(dockerOps.error("group:1:e")).toBeNull();
    expect((await attempt("group:1:e", "x", () => Promise.reject("boom")))?.message).toBe("boom");
    dockerOps.dismiss("group:1:e");
    spy.mockRestore();
  });
});
