// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const state = vi.hoisted(() => ({ value: { agentsKeepFinished: "cacheWarm", agentsKeepMinutes: 30, agentsShowCacheTimer: true } as Record<string, unknown> }));
const patchSettings = vi.fn(async (_patch: unknown) => {});
vi.mock("../lib/stores/settings.svelte", () => ({
  settings: state,
  patchSettings: (p: unknown) => patchSettings(p),
}));

const agentHooksStatus = vi.fn(async () => "notInstalled");
const agentHooksPreview = vi.fn(async () => "PREVIEW-JSON");
const installAgentHooks = vi.fn(async () => {});
const removeAgentHooks = vi.fn(async () => {});
vi.mock("../lib/ipc", () => ({
  agentHooksStatus: () => agentHooksStatus(),
  agentHooksPreview: () => agentHooksPreview(),
  installAgentHooks: () => installAgentHooks(),
  removeAgentHooks: () => removeAgentHooks(),
}));

import AgentsSettings from "./AgentsSettings.svelte";

beforeEach(() => {
  state.value = { agentsKeepFinished: "cacheWarm", agentsKeepMinutes: 30, agentsShowCacheTimer: true };
  for (const m of [patchSettings, agentHooksStatus, agentHooksPreview, installAgentHooks, removeAgentHooks]) m.mockClear();
  agentHooksStatus.mockResolvedValue("notInstalled");
});
afterEach(cleanup);

describe("AgentsSettings", () => {
  it("radio_saves_keep_finished_patch", async () => {
    render(AgentsSettings);
    await fireEvent.click(screen.getByRole("radio", { name: "Until I hide them" }));
    expect(patchSettings).toHaveBeenCalledWith({ agentsKeepFinished: "untilHidden" });
    await fireEvent.click(screen.getByRole("radio", { name: "For N minutes" }));
    expect(patchSettings).toHaveBeenLastCalledWith({ agentsKeepFinished: "minutes" });
  });

  it("minutes_input_shows_clamped_value_from_core", async () => {
    patchSettings.mockImplementationOnce(async () => {
      state.value = { ...state.value, agentsKeepMinutes: 240 };
    });
    render(AgentsSettings);
    const input = screen.getByLabelText("Keep minutes") as HTMLInputElement;
    await fireEvent.change(input, { target: { value: "500" } });
    expect(patchSettings).toHaveBeenCalledWith({ agentsKeepFinished: "minutes", agentsKeepMinutes: 500 });
    await waitFor(() => expect(input.value).toBe("240"));
  });

  it("minutes_input_selects_for_n_minutes", async () => {
    render(AgentsSettings);
    const input = screen.getByLabelText("Keep minutes") as HTMLInputElement;
    await fireEvent.change(input, { target: { value: "45" } });
    expect(patchSettings).toHaveBeenCalledWith({ agentsKeepFinished: "minutes", agentsKeepMinutes: 45 });
    expect((screen.getByRole("radio", { name: "For N minutes" }) as HTMLInputElement).checked).toBe(true);
  });

  it("cache_timer_checkbox_saves", async () => {
    render(AgentsSettings);
    await fireEvent.click(screen.getByRole("checkbox", { name: "Show cache timer" }));
    expect(patchSettings).toHaveBeenCalledWith({ agentsShowCacheTimer: false });
  });

  it("install_calls_ipc_only_after_confirm", async () => {
    render(AgentsSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Install…" }));
    expect(await screen.findByText("PREVIEW-JSON")).toBeTruthy();
    expect(screen.getByText(/~\/\.claude\/settings\.json/, { selector: "dialog *, [role=dialog] *" })).toBeTruthy();
    expect(installAgentHooks).not.toHaveBeenCalled();
    agentHooksStatus.mockResolvedValue("installed");
    await fireEvent.click(screen.getByRole("button", { name: "Install" }));
    await waitFor(() => expect(installAgentHooks).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.getByText("Installed")).toBeTruthy());
    expect(screen.queryByText("PREVIEW-JSON")).toBeNull();
  });

  it("cancel_calls_nothing", async () => {
    render(AgentsSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Install…" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(installAgentHooks).not.toHaveBeenCalled();
    expect(screen.queryByText("PREVIEW-JSON")).toBeNull();
  });

  it("remove_visible_only_when_installed", async () => {
    render(AgentsSettings);
    await screen.findByText("Not installed");
    expect(screen.queryByRole("button", { name: "Remove" })).toBeNull();
    cleanup();
    agentHooksStatus.mockResolvedValue("installed");
    render(AgentsSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Remove" }));
    await waitFor(() => expect(removeAgentHooks).toHaveBeenCalledTimes(1));
  });

  it("outdated_shows_update_and_remove", async () => {
    agentHooksStatus.mockResolvedValue("outdated");
    render(AgentsSettings);
    expect(await screen.findByText("Outdated")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Update…" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(removeAgentHooks).toHaveBeenCalledTimes(1));
  });

  it("unreadable_shows_message_and_no_install", async () => {
    agentHooksStatus.mockResolvedValue("unreadable");
    render(AgentsSettings);
    expect(await screen.findByText("settings.json is not plain JSON")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Install|Update/ })).toBeNull();
  });

  it("install_error_is_shown", async () => {
    installAgentHooks.mockRejectedValueOnce("boom");
    render(AgentsSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Install…" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Install" }));
    expect((await screen.findByRole("alert")).textContent).toContain("boom");
  });

  it("escape_cancels_dialog_and_returns_focus", async () => {
    render(AgentsSettings);
    const open = await screen.findByRole("button", { name: "Install…" });
    await fireEvent.click(open);
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));

    await fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });

    expect(installAgentHooks).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("button", { name: "Install…" })));
  });

  it("tab_stays_inside_dialog", async () => {
    render(AgentsSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Install…" }));
    const dialog = await screen.findByRole("dialog");
    const install = screen.getByRole("button", { name: "Install" });
    install.focus();

    await fireEvent.keyDown(install, { key: "Tab" });
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));

    await fireEvent.keyDown(document.activeElement as Element, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(install);
    expect(dialog.contains(document.activeElement)).toBe(true);
  });

  it("tab_with_focus_outside_moves_into_dialog", async () => {
    render(AgentsSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Install…" }));
    const dialog = await screen.findByRole("dialog");
    (document.activeElement as HTMLElement | null)?.blur();
    expect(dialog.contains(document.activeElement)).toBe(false);

    await fireEvent.keyDown(document.body, { key: "Tab" });

    expect(dialog.contains(document.activeElement)).toBe(true);
  });
});
