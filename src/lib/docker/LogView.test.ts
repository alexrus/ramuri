// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { LogTarget } from "../generated/LogTarget";
import { frame, flush } from "../terminals/testFakes";
import { FakeChannel, FakeLogTerm, FakeSearchAddon, resetFakes } from "./testFakes";

const ipc = vi.hoisted(() => {
  let next = 0;
  return {
    attachContainerLogs: vi.fn(async (..._args: unknown[]) => String(++next)),
    detachContainerLogs: vi.fn(async (_id: string) => {}),
    openTerminalLink: vi.fn(async () => {}),
  };
});
vi.mock("../ipc", () => ipc);
vi.mock("@tauri-apps/api/core", async () => ({ Channel: (await import("./testFakes")).FakeChannel }));
vi.mock("@xterm/xterm", async () => (await import("./testFakes")).xtermModule);
vi.mock("@xterm/addon-fit", async () => (await import("./testFakes")).fitModule);
vi.mock("@xterm/addon-search", async () => (await import("./testFakes")).searchModule);

import LogView from "./LogView.svelte";

const target: LogTarget = { kind: "container", repo: 1, key: { project: "shop", service: "api", number: 1 } };

beforeEach(() => {
  vi.clearAllMocks();
  resetFakes();
});
afterEach(() => cleanup());

describe("LogView", () => {
  it("attaches_on_mount_and_detaches_on_unmount", async () => {
    const { unmount } = render(LogView, { props: { target } });
    await flush();
    expect(ipc.attachContainerLogs).toHaveBeenCalledTimes(1);
    expect(ipc.attachContainerLogs).toHaveBeenCalledWith(target, "tail", true, FakeChannel.made[0]);
    const id = await ipc.attachContainerLogs.mock.results[0].value;
    const term = FakeLogTerm.made[0];
    expect(term.options.disableStdin).toBe(true);
    unmount();
    await flush();
    expect(ipc.detachContainerLogs).toHaveBeenCalledWith(id);
    expect(term.disposed).toBe(true);
  });

  it("writes_channel_frames", async () => {
    render(LogView, { props: { target } });
    await flush();
    FakeChannel.made[0].onmessage(frame(0, "hello\n"));
    FakeChannel.made[0].onmessage(frame(6, "world\n"));
    await flush();
    expect(FakeLogTerm.made[0].text()).toBe("hello\nworld\n");
  });

  it("changing_range_reattaches", async () => {
    render(LogView, { props: { target } });
    await flush();
    const first = await ipc.attachContainerLogs.mock.results[0].value;
    await fireEvent.change(screen.getByLabelText("Range"), { target: { value: "since10m" } });
    await flush();
    expect(ipc.detachContainerLogs).toHaveBeenCalledWith(first);
    expect(ipc.attachContainerLogs).toHaveBeenCalledTimes(2);
    expect(ipc.attachContainerLogs).toHaveBeenLastCalledWith(target, "since10m", true, FakeChannel.made[1]);
    expect(FakeLogTerm.made[0].log).toContain("reset");
    // Frames of the old stream are dropped.
    FakeChannel.made[0].onmessage(frame(0, "old"));
    await flush();
    expect(FakeLogTerm.made[0].text()).toBe("");
  });

  it("timestamps_toggle_reattaches", async () => {
    render(LogView, { props: { target } });
    await flush();
    await fireEvent.click(screen.getByLabelText("Timestamps"));
    await flush();
    expect(ipc.attachContainerLogs).toHaveBeenLastCalledWith(target, "tail", false, FakeChannel.made[1]);
  });

  it("clear_only_clears_the_view", async () => {
    render(LogView, { props: { target } });
    await flush();
    await fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    expect(FakeLogTerm.made[0].log).toContain("clear");
    expect(ipc.attachContainerLogs).toHaveBeenCalledTimes(1);
    expect(ipc.detachContainerLogs).not.toHaveBeenCalled();
  });

  it("scrolling_up_turns_follow_off", async () => {
    render(LogView, { props: { target } });
    await flush();
    const follow = screen.getByLabelText("Follow") as HTMLInputElement;
    expect(follow.checked).toBe(true);
    FakeLogTerm.made[0].scroll(10, 10);
    await flush();
    expect(follow.checked).toBe(true);
    FakeLogTerm.made[0].scroll(4, 10);
    await flush();
    expect(follow.checked).toBe(false);
  });

  it("search_finds_and_counts", async () => {
    render(LogView, { props: { target } });
    await flush();
    const search = FakeSearchAddon.made[0];
    await fireEvent.input(screen.getByPlaceholderText("Search logs"), { target: { value: "checkout" } });
    expect(search.calls).toContain("next:checkout");
    search.results(0, 3);
    await flush();
    expect(screen.getByText("1 of 3")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Previous match" }));
    expect(search.calls).toContain("prev:checkout");
  });
});
