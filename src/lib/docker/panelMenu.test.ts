// @vitest-environment jsdom
import { describe, expect, it, vi } from "vitest";
import { closeOnOutside } from "./panelMenu";

describe("closeOnOutside", () => {
  it("closes_on_window_click_and_escape_until_removed", () => {
    const close = vi.fn();
    const stop = closeOnOutside(close);
    window.dispatchEvent(new MouseEvent("click"));
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(close).toHaveBeenCalledTimes(2);
    stop();
    window.dispatchEvent(new MouseEvent("click"));
    expect(close).toHaveBeenCalledTimes(2);
  });
});
