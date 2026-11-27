// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

const patchSettings = vi.fn(async (_patch: unknown) => {});
vi.mock("../lib/stores/settings.svelte", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../lib/stores/settings.svelte")>()),
  patchSettings: (p: unknown) => patchSettings(p),
}));

import SettingsApp from "./SettingsApp.svelte";

beforeEach(() => patchSettings.mockClear());
afterEach(cleanup);

describe("SettingsApp", () => {
  it("renders_sections_in_order", () => {
    render(SettingsApp);

    const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);

    expect(headings).toEqual(["General", "File groups", "Fetch & pull", "GitHub", "Tools", "Docker"]);
  });

  it("show_compose_files_checked_by_default", () => {
    render(SettingsApp);

    const box = screen.getByRole("checkbox", { name: "Show compose files" }) as HTMLInputElement;

    expect(box.checked).toBe(true);
  });

  it("show_compose_files_toggle_patches_setting", async () => {
    render(SettingsApp);

    await fireEvent.click(screen.getByRole("checkbox", { name: "Show compose files" }));

    expect(patchSettings).toHaveBeenCalledWith({ dockerShowComposeFiles: false });
  });
});
