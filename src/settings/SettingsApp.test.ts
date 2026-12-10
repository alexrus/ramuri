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

    expect(headings).toEqual(["General", "File groups", "Fetch & pull", "GitHub", "Tools", "Docker", "Agents"]);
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

  it("section_prop_scrolls_to_section", () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;

    render(SettingsApp, { request: { section: "agents" } });

    expect((scroll.mock.instances[0] as HTMLElement).id).toBe("agents");
  });

  it("section_change_scrolls_again", async () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;

    const { rerender } = render(SettingsApp, { request: { section: "general" } });
    await rerender({ request: { section: "github" } });

    expect((scroll.mock.instances.at(-1) as HTMLElement).id).toBe("github");
  });

  it("same_section_requested_again_scrolls_again", async () => {
    // a link clicked twice (user scrolled away between) must not look dead
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;

    const { rerender } = render(SettingsApp, { request: { section: "tools" } });
    await rerender({ request: { section: "tools" } });

    expect(scroll).toHaveBeenCalledTimes(2);
  });
});
