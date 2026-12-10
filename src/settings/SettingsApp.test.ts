// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";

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

    expect(headings).toEqual(["Appearance", "Git views", "Sync", "Tools", "Agents", "Notifications", "Docker"]);
  });

  it("renders_sub_groups", () => {
    render(SettingsApp);

    const subs = screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent);

    expect(subs).toEqual([
      "Layout", "Diffs", "File groups", "Repositories", "GitHub",
      "Editor", "Commit messages", "Agent list", "Claude Code", "Notify me when",
    ]);
  });

  it("settings_sit_in_their_new_group", () => {
    render(SettingsApp);
    const section = (id: string) => within(document.getElementById(id)!);

    section("appearance").getByLabelText("Text size");
    expect(section("appearance").queryByLabelText("Activity window days")).toBeNull();
    section("git-views").getByRole("checkbox", { name: "Line wrapping" });
    section("git-views").getByLabelText("Auto-collapse threshold");
    section("sync").getByLabelText("Activity window days");
    section("sync").getByLabelText("Auto-fetch interval");
    section("notifications").getByRole("checkbox", { name: "Notify when an agent asks a question" });
    section("notifications").getByRole("checkbox", { name: "Notify when cache is about to expire" });
    expect(section("agents").queryByRole("checkbox", { name: "Notify when an agent asks a question" })).toBeNull();
    section("agents").getByRole("checkbox", { name: "Show cache timer" });
    section("docker").getByRole("checkbox", { name: "Show compose files" });
  });

  it("contents_links_scroll_to_their_section", async () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    render(SettingsApp);
    const nav = screen.getByRole("navigation", { name: "On this page" });

    expect(within(nav).getAllByRole("link")).toHaveLength(7);
    await fireEvent.click(within(nav).getByRole("link", { name: "Sync" }));

    expect((scroll.mock.instances.at(-1) as HTMLElement).id).toBe("sync");
  });

  it("deep_link_github_scrolls_to_sub_group", () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;

    render(SettingsApp, { request: { section: "github" } });

    expect((scroll.mock.instances[0] as HTMLElement).id).toBe("github");
  });

  it("on_off_settings_are_switches", () => {
    render(SettingsApp);

    for (const name of ["Line wrapping", "Show cache timer", "Notify when an agent asks a question", "Show compose files"]) {
      expect(screen.getByRole("checkbox", { name }).classList.contains("switch")).toBe(true);
    }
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
