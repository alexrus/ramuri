// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const patchSettings = vi.fn(async (_patch: unknown) => {});
vi.mock("../lib/stores/settings.svelte", () => ({
  settings: { value: { autoFetchIntervalMin: 5, pullMode: "merge", externalEditor: null, generator: "none", generatorModel: {} } },
  patchSettings: (p: unknown) => patchSettings(p),
}));

vi.mock("../lib/ipc", () => ({
  detectEditors: vi.fn(async () => [
    { id: "vscode", name: "Visual Studio Code", found: true },
    { id: "zed", name: "Zed", found: false },
  ]),
  refreshGenerators: vi.fn(async () => ({ claude: null, codex: null })),
  on: vi.fn(async () => () => {}),
}));

import FetchPull from "./FetchPull.svelte";
import ExternalEditor from "./ExternalEditor.svelte";
import SettingsApp from "./SettingsApp.svelte";

beforeEach(() => {
  patchSettings.mockClear();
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
  it("section_title_scrolls_to_its_id", () => {
    const scroll = vi.fn();
    Element.prototype.scrollIntoView = scroll;
    render(SettingsApp, { request: { section: "Fetch & pull" } });
    expect((scroll.mock.contexts[0] as HTMLElement).id).toBe("fetch-pull");
  });
});
