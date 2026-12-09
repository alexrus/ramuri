// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

const patchSettings = vi.fn(async (_patch: unknown) => {});
vi.mock("../lib/stores/settings.svelte", () => ({
  settings: { value: { theme: "system", sidebarStyle: "list", activityWindowDays: 2, lineWrap: true, fontSize: 13 } },
  patchSettings: (p: unknown) => patchSettings(p),
}));

import General from "./General.svelte";

beforeEach(() => patchSettings.mockClear());
afterEach(cleanup);

describe("General", () => {
  it("line_wrap_checkbox_saves_line_wrap", async () => {
    render(General);
    const box = screen.getByLabelText("Line wrapping") as HTMLInputElement;
    expect(box.checked).toBe(true);

    await fireEvent.click(box);

    expect(patchSettings).toHaveBeenCalledWith({ lineWrap: false });
  });

  it("theme_segment_patches_setting", async () => {
    render(General);

    await fireEvent.click(screen.getByRole("button", { name: "Dark" }));

    expect(patchSettings).toHaveBeenCalledWith({ theme: "dark" });
  });

  it("text_size_select_patches_font_size", async () => {
    render(General);
    const sel = screen.getByLabelText("Text size") as HTMLSelectElement;
    expect(sel.value).toBe("13");
    expect(sel.options).toHaveLength(14);
    expect(sel.options[0].text).toBe("7 px");
    expect(sel.options[6].text).toBe("13 px (default)");

    await fireEvent.change(sel, { target: { value: "16" } });

    expect(patchSettings).toHaveBeenCalledWith({ fontSize: 16 });
  });

  it("sidebar_style_segment_patches_setting", async () => {
    render(General);

    await fireEvent.click(screen.getByRole("button", { name: "Blocks" }));

    expect(patchSettings).toHaveBeenCalledWith({ sidebarStyle: "blocks" });
  });

  it("sidebar_style_current_value_pressed", () => {
    render(General);

    expect(screen.getByRole("button", { name: "List" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("activity_window_input_clamped", async () => {
    render(General);
    const input = screen.getByLabelText("Activity window days");

    await fireEvent.change(input, { target: { value: "0" } });
    expect(patchSettings).toHaveBeenLastCalledWith({ activityWindowDays: 1 });

    await fireEvent.change(input, { target: { value: "45" } });
    expect(patchSettings).toHaveBeenLastCalledWith({ activityWindowDays: 30 });
  });

  it("activity_window_input_ignores_non_numeric", async () => {
    render(General);
    const input = screen.getByLabelText("Activity window days") as HTMLInputElement;

    await fireEvent.change(input, { target: { value: "" } });

    expect(patchSettings).not.toHaveBeenCalled();
    expect(input.value).toBe("2");
  });

  it("save_error_shown", async () => {
    patchSettings.mockRejectedValueOnce(new Error("disk full"));
    render(General);

    await fireEvent.click(screen.getByRole("button", { name: "Dark" }));

    expect((await screen.findByRole("alert")).textContent).toContain("disk full");
  });

  it("activity_window_save_error_shown", async () => {
    patchSettings.mockRejectedValueOnce("nope");
    render(General);

    await fireEvent.change(screen.getByLabelText("Activity window days"), { target: { value: "5" } });

    expect((await screen.findByRole("alert")).textContent).toContain("nope");
  });
});
