// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import DialogHarness from "./DialogHarness.test.svelte";

afterEach(() => cleanup());

function deferred() {
  let resolve!: () => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<void>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const flush = async () => {
  for (let i = 0; i < 5; i++) {
    await Promise.resolve();
    await tick();
  }
};

function fireCancel(dialog: HTMLElement) {
  const ev = new Event("cancel", { cancelable: true });
  fireEvent(dialog, ev);
  return ev;
}

describe("Dialog", () => {
  it("dialog_opens_modal_with_label", () => {
    render(DialogHarness, { onCancel: vi.fn(), fn: vi.fn() });
    const dialog = screen.getByRole("dialog", { name: "Remove shop" });
    expect(dialog.hasAttribute("open")).toBe(true);
    expect(dialog.hasAttribute("data-no-drag")).toBe(true);
  });

  it("cancel_event_calls_onCancel", () => {
    const onCancel = vi.fn();
    render(DialogHarness, { onCancel, fn: vi.fn() });
    const ev = fireCancel(screen.getByRole("dialog", { name: "Remove shop" }));
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(ev.defaultPrevented).toBe(true);
  });

  it("cancel_ignored_while_busy", async () => {
    const onCancel = vi.fn();
    render(DialogHarness, { onCancel, fn: () => new Promise(() => {}) });
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await flush();
    const ev = fireCancel(screen.getByRole("dialog", { name: "Remove shop" }));
    expect(ev.defaultPrevented).toBe(true);
    expect(onCancel).not.toHaveBeenCalled();
    expect((screen.getByRole("button", { name: "Confirm" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("external_busy_blocks_cancel_and_run", async () => {
    const onCancel = vi.fn();
    const onResult = vi.fn();
    const fn = vi.fn();
    render(DialogHarness, { onCancel, fn, busy: true, onResult });
    const ev = fireCancel(screen.getByRole("dialog", { name: "Remove shop" }));
    expect(ev.defaultPrevented).toBe(true);
    expect(onCancel).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Run anyway" }));
    await flush();
    expect(onResult).toHaveBeenCalledWith(false);
    expect(fn).not.toHaveBeenCalled();
  });

  it("double_click_runs_once", async () => {
    const d = deferred();
    const fn = vi.fn(() => d.promise);
    render(DialogHarness, { onCancel: vi.fn(), fn });
    const confirm = screen.getByRole("button", { name: "Confirm" });
    // Both clicks land before Svelte re-renders the disabled state: the run guard must hold.
    const a = fireEvent.click(confirm);
    const b = fireEvent.click(confirm);
    await Promise.all([a, b]);
    expect(fn).toHaveBeenCalledTimes(1);
    d.resolve();
    await flush();
  });

  it("rejection_shows_error_and_unlocks", async () => {
    const fn = vi.fn(() => Promise.reject({ kind: "other", message: "boom", stderr: "", remote: null }));
    render(DialogHarness, { onCancel: vi.fn(), fn });
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await flush();
    expect(screen.getByRole("alert").textContent).toBe("boom");
    expect((screen.getByRole("button", { name: "Confirm" }) as HTMLButtonElement).disabled).toBe(false);
    expect((screen.getByRole("button", { name: "Cancel" }) as HTMLButtonElement).disabled).toBe(false);

    fn.mockImplementation(() => Promise.reject(new Error("x")));
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await flush();
    expect(screen.getByRole("alert").textContent).toBe("Error: x");
  });

  it("native_close_while_busy_reopens", async () => {
    const onCancel = vi.fn();
    render(DialogHarness, { onCancel, fn: () => new Promise(() => {}) });
    await fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
    await flush();
    const dialog = screen.getByRole("dialog", { name: "Remove shop" });
    // Browser-initiated close with no `cancel` event (Chromium double Escape).
    dialog.removeAttribute("open");
    fireEvent(dialog, new Event("close"));
    expect(dialog.hasAttribute("open")).toBe(true);
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("native_close_when_idle_calls_onCancel", () => {
    const onCancel = vi.fn();
    render(DialogHarness, { onCancel, fn: vi.fn() });
    const dialog = screen.getByRole("dialog", { name: "Remove shop" });
    dialog.removeAttribute("open");
    fireEvent(dialog, new Event("close"));
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("native_close_while_menu_open_reopens", () => {
    const onCancel = vi.fn();
    render(DialogHarness, { onCancel, fn: vi.fn(), withMenu: true });
    const dialog = screen.getByRole("dialog", { name: "Remove shop" });
    dialog.removeAttribute("open");
    fireEvent(dialog, new Event("close"));
    expect(dialog.hasAttribute("open")).toBe(true);
    expect(onCancel).not.toHaveBeenCalled();
  });

  it("cancel_ignored_while_menu_open", () => {
    const onCancel = vi.fn();
    render(DialogHarness, { onCancel, fn: vi.fn(), withMenu: true });
    const ev = fireCancel(screen.getByRole("dialog", { name: "Remove shop" }));
    expect(ev.defaultPrevented).toBe(true);
    expect(onCancel).not.toHaveBeenCalled();
  });
});
