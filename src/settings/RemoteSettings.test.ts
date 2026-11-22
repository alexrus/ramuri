// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const patchSettings = vi.fn(async (_patch: unknown) => {});
vi.mock("../lib/stores/settings.svelte", () => ({
  settings: { value: { autoFetchIntervalMin: 5, pullMode: "merge", externalEditor: null, generator: "none", generatorModel: {} } },
  patchSettings: (p: unknown) => patchSettings(p),
}));

let focusHandler: ((p: { section: string }) => void) | null = null;
vi.mock("../lib/ipc", () => ({
  detectEditors: vi.fn(async () => [
    { id: "vscode", name: "Visual Studio Code", found: true },
    { id: "zed", name: "Zed", found: false },
  ]),
  detectGenerators: vi.fn(async () => ({ claude: null, codex: null })),
  on: vi.fn(async (_e: string, h: (p: { section: string }) => void) => {
    focusHandler = h;
    return () => {};
  }),
}));

import FetchPull from "./FetchPull.svelte";
import ExternalEditor from "./ExternalEditor.svelte";
import SettingsApp from "./SettingsApp.svelte";

beforeEach(() => {
  patchSettings.mockClear();
  focusHandler = null;
});
afterEach(cleanup);

describe("FetchPull", () => {
  it("interval_select_patches_settings", async () => {
    render(FetchPull);
    await fireEvent.change(screen.getByLabelText("Auto-fetch interval"), { target: { value: "15" } });
    expect(patchSettings).toHaveBeenCalledWith({ autoFetchIntervalMin: 15 });
    await fireEvent.change(screen.getByLabelText("Auto-fetch interval"), { target: { value: "0" } });
    expect(patchSettings).toHaveBeenLastCalledWith({ autoFetchIntervalMin: 0 });
  });

  it("pull_mode_patches_settings", async () => {
    render(FetchPull);
    await fireEvent.click(screen.getByRole("radio", { name: "Rebase" }));
    expect(patchSettings).toHaveBeenCalledWith({ pullMode: "rebase" });
  });
});

describe("ExternalEditor", () => {
  it("custom_editor_patches_command", async () => {
    render(ExternalEditor);
    await fireEvent.click(screen.getByRole("radio", { name: "Custom command…" }));
    const input = screen.getByLabelText("Custom editor command");
    await fireEvent.change(input, { target: { value: "code -g {file}" } });
    expect(patchSettings).toHaveBeenLastCalledWith({ externalEditor: { kind: "custom", command: "code -g {file}" } });
  });

  it("undetected_editor_disabled", async () => {
    render(ExternalEditor);
    const zed = (await screen.findByRole("radio", { name: /Zed/ })) as HTMLInputElement;
    expect(zed.disabled).toBe(true);
    expect(screen.getByText("Not found")).toBeTruthy();
    const code = screen.getByRole("radio", { name: /Visual Studio Code/ }) as HTMLInputElement;
    expect(code.disabled).toBe(false);
    await fireEvent.click(code);
    expect(patchSettings).toHaveBeenCalledWith({ externalEditor: { kind: "known", id: "vscode" } });
  });
});

describe("SettingsApp focus", () => {
  it("focus_section_scrolls_to_tools", async () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    render(SettingsApp);
    await waitFor(() => expect(focusHandler).not.toBeNull());
    scroll.mockClear();
    focusHandler!({ section: "tools" });
    expect(scroll).toHaveBeenCalledTimes(1);
    expect((scroll.mock.contexts[0] as HTMLElement).id).toBe("tools");
  });

  it("hash_scrolls_at_mount", async () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    location.hash = "#fetch-pull";
    render(SettingsApp);
    await waitFor(() => expect(scroll).toHaveBeenCalled());
    expect((scroll.mock.contexts[0] as HTMLElement).id).toBe("fetch-pull");
    location.hash = "";
  });
});
