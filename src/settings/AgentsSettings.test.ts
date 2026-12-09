// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

const BASE = { agentsShowCacheWarm: true, agentsShowOpen: true, agentsShowDesktop: false, agentsShowCacheTimer: true, agentsNotifyCacheExpiring: true, agentsNotifyWaiting: false, agentsClaudeDirs: [] as string[], agentsCodexDirs: [] as string[] };
const state = vi.hoisted(() => ({ value: {} as Record<string, unknown> }));
const patchSettings = vi.fn(async (_patch: unknown) => {});
vi.mock("../lib/stores/settings.svelte", () => ({
  settings: state,
  patchSettings: (p: unknown) => patchSettings(p),
}));

type Row = { dir: string; configPath: string; instructionsPath: string; status: string; hasSessions: boolean; tool: "claude" | "codex" };
const row = (dir: string, status = "notInstalled", hasSessions = true): Row => ({
  dir,
  configPath: `${dir}/settings.json`,
  instructionsPath: `${dir}/CLAUDE.md`,
  status,
  hasSessions,
  tool: "claude",
});
/** Rows of the default dir only, with this status. */
const crow = (dir: string, status = "notInstalled", hasSessions = true): Row => ({
  dir,
  configPath: `${dir}/config.toml`,
  instructionsPath: `${dir}/AGENTS.md`,
  status,
  hasSessions,
  tool: "codex",
});
const only = (status: string) => [row("/h/.claude", status)];
const agentHooksStatus = vi.fn(async (): Promise<Row[]> => only("notInstalled"));
const agentHooksPreview = vi.fn(async (_dir: string) => ({ config: "PREVIEW-JSON", instructions: "PREVIEW-MD" }));
const installAgentHooks = vi.fn(async (_dir: string) => {});
const removeAgentHooks = vi.fn(async (_dir: string) => {});
vi.mock("../lib/ipc", () => ({
  agentHooksStatus: () => agentHooksStatus(),
  agentHooksPreview: (dir: string) => agentHooksPreview(dir),
  installAgentHooks: (dir: string) => installAgentHooks(dir),
  removeAgentHooks: (dir: string) => removeAgentHooks(dir),
}));

import AgentsSettings from "./AgentsSettings.svelte";

beforeEach(() => {
  state.value = { ...BASE };
  for (const m of [patchSettings, agentHooksStatus, agentHooksPreview, installAgentHooks, removeAgentHooks]) m.mockReset();
  agentHooksStatus.mockResolvedValue(only("notInstalled"));
  agentHooksPreview.mockResolvedValue({ config: "PREVIEW-JSON", instructions: "PREVIEW-MD" });
  patchSettings.mockImplementation(async (p: unknown) => {
    state.value = { ...state.value, ...(p as Record<string, unknown>) };
  });
});
afterEach(cleanup);

describe("AgentsSettings", () => {
  it("show_rule_checkboxes_save", async () => {
    render(AgentsSettings);
    await fireEvent.click(screen.getByRole("checkbox", { name: "While active in Claude Desktop (not archived)" }));
    expect(patchSettings).toHaveBeenCalledWith({ agentsShowDesktop: true });
    await fireEvent.click(screen.getByRole("checkbox", { name: "While the prompt cache is warm" }));
    expect(patchSettings).toHaveBeenLastCalledWith({ agentsShowCacheWarm: false });
    await fireEvent.click(screen.getByRole("checkbox", { name: "While still open in a terminal or editor" }));
    expect(patchSettings).toHaveBeenLastCalledWith({ agentsShowOpen: false });
    expect(screen.queryByLabelText("Keep minutes")).toBeNull();
    expect(screen.getByText("Show finished and waiting agents")).toBeTruthy();
  });

  it("cache_timer_checkbox_saves", async () => {
    render(AgentsSettings);
    await fireEvent.click(screen.getByRole("checkbox", { name: "Show cache timer" }));
    expect(patchSettings).toHaveBeenCalledWith({ agentsShowCacheTimer: false });
  });

  it("notify_checkbox_saves", async () => {
    render(AgentsSettings);
    await fireEvent.click(screen.getByRole("checkbox", { name: "Notify when cache is about to expire" }));
    expect(patchSettings).toHaveBeenCalledWith({ agentsNotifyCacheExpiring: false });
  });

  it("notify_waiting_checkbox_saves", async () => {
    render(AgentsSettings);
    const box = screen.getByRole("checkbox", { name: "Notify when an agent asks a question" }) as HTMLInputElement;
    expect(box.checked).toBe(false);
    await fireEvent.click(box);
    expect(patchSettings).toHaveBeenCalledWith({ agentsNotifyWaiting: true });
  });

  it("install_calls_ipc_only_after_confirm", async () => {
    render(AgentsSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Install…" }));
    expect(await screen.findByText("PREVIEW-JSON")).toBeTruthy();
    expect(screen.getByText("PREVIEW-MD")).toBeTruthy();
    expect(screen.getByText("/h/.claude/CLAUDE.md")).toBeTruthy();
    expect(screen.getByText("/h/.claude/settings.json", { selector: "[role=dialog] *" })).toBeTruthy();
    expect(agentHooksPreview).toHaveBeenCalledWith("/h/.claude");
    expect(installAgentHooks).not.toHaveBeenCalled();
    agentHooksStatus.mockResolvedValue(only("installed"));
    await fireEvent.click(screen.getByRole("button", { name: "Install" }));
    await waitFor(() => expect(installAgentHooks).toHaveBeenCalledWith("/h/.claude"));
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
    agentHooksStatus.mockResolvedValue(only("installed"));
    render(AgentsSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Remove" }));
    await waitFor(() => expect(removeAgentHooks).toHaveBeenCalledWith("/h/.claude"));
  });

  it("outdated_shows_update_and_remove", async () => {
    agentHooksStatus.mockResolvedValue(only("outdated"));
    render(AgentsSettings);
    expect(await screen.findByText("Outdated")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Update…" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(removeAgentHooks).toHaveBeenCalledTimes(1));
  });

  it("unreadable_shows_message_and_no_install", async () => {
    agentHooksStatus.mockResolvedValue(only("unreadable"));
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

  it("folders_show_default_read_only_and_extras_with_remove", async () => {
    state.value = { ...BASE, agentsClaudeDirs: ["~/.claude-two"] };
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), row("/h/.claude-two")]);
    render(AgentsSettings);
    const list = await screen.findByRole("list", { name: "Claude Code folders" });
    await within(list).findByText("/h/.claude");
    expect(within(list).getByText("default")).toBeTruthy();
    expect(within(list).getAllByRole("button")).toHaveLength(1);
    await fireEvent.click(within(list).getByRole("button", { name: "Remove folder ~/.claude-two" }));
    expect(patchSettings).toHaveBeenCalledWith({ agentsClaudeDirs: [] });
  });

  it("add_folder_saves_trimmed_path", async () => {
    state.value = { ...BASE, agentsClaudeDirs: ["/a"] };
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), row("/a")]);
    render(AgentsSettings);
    await screen.findAllByText("/h/.claude");
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), row("/a"), row("/x/c")]);
    await fireEvent.input(screen.getByLabelText("Claude Code folder"), { target: { value: "  /x/c  " } });
    await fireEvent.click(screen.getByRole("button", { name: "Add" }));
    expect(patchSettings).toHaveBeenCalledWith({ agentsClaudeDirs: ["/a", "/x/c"] });
    await waitFor(() => expect((screen.getByLabelText("Claude Code folder") as HTMLInputElement).value).toBe(""));
    expect(screen.queryByText("No Claude Code sessions found there yet")).toBeNull();
  });

  it("add_folder_rejects_empty_relative_and_duplicate", async () => {
    state.value = { ...BASE, agentsClaudeDirs: ["~/two"] };
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), row("/h/two")]);
    render(AgentsSettings);
    await screen.findAllByText("/h/.claude");
    const input = screen.getByLabelText("Claude Code folder");
    const add = screen.getByRole("button", { name: "Add" });
    for (const [value, text] of [
      ["   ", "Enter a folder path"],
      ["rel/dir", "Use a full path, starting with / or ~/"],
      ["~/two", "Already listed"],
      ["/h/.claude", "Already listed"],
    ]) {
      await fireEvent.input(input, { target: { value } });
      await fireEvent.click(add);
      expect((await screen.findByRole("alert")).textContent).toContain(text);
    }
    expect(patchSettings).not.toHaveBeenCalled();
  });

  it("add_folder_same_as_listed_one_is_undone", async () => {
    render(AgentsSettings);
    await screen.findAllByText("/h/.claude");
    // The core drops it (same canonical folder): no new row.
    await fireEvent.input(screen.getByLabelText("Claude Code folder"), { target: { value: "~/.claude" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Same folder as one already listed");
    expect(patchSettings).toHaveBeenNthCalledWith(1, { agentsClaudeDirs: ["~/.claude"] });
    expect(patchSettings).toHaveBeenLastCalledWith({ agentsClaudeDirs: [] });
  });

  it("add_folder_keeps_it_when_refresh_fails", async () => {
    render(AgentsSettings);
    await screen.findAllByText("/h/.claude");
    agentHooksStatus.mockRejectedValueOnce(new Error("status down"));
    await fireEvent.input(screen.getByLabelText("Claude Code folder"), { target: { value: "/new" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add" }));
    expect((await screen.findByRole("alert")).textContent).toContain("status down");
    expect(screen.queryByText("Same folder as one already listed")).toBeNull();
    expect(patchSettings).toHaveBeenCalledTimes(1);
    expect(patchSettings).toHaveBeenCalledWith({ agentsClaudeDirs: ["/new"] });
  });

  it("add_folder_without_sessions_warns_but_adds", async () => {
    render(AgentsSettings);
    await screen.findAllByText("/h/.claude");
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), row("/new", "notInstalled", false)]);
    await fireEvent.input(screen.getByLabelText("Claude Code folder"), { target: { value: "/new" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add" }));
    expect(await screen.findByText("No Claude Code sessions found there yet")).toBeTruthy();
    expect(patchSettings).toHaveBeenCalledWith({ agentsClaudeDirs: ["/new"] });
    expect(patchSettings).toHaveBeenCalledTimes(1);
  });

  it("hooks_rows_per_dir_act_on_their_dir", async () => {
    state.value = { ...BASE, agentsClaudeDirs: ["/h/two"] };
    agentHooksStatus.mockResolvedValue([row("/h/.claude", "installed"), row("/h/two", "notInstalled")]);
    render(AgentsSettings);
    const first = await screen.findByRole("group", { name: "Hooks in /h/.claude" });
    const second = screen.getByRole("group", { name: "Hooks in /h/two" });
    expect(within(first).getByText("Installed")).toBeTruthy();
    expect(within(first).queryByRole("button", { name: "Install…" })).toBeNull();
    expect(within(second).getByText("Not installed")).toBeTruthy();
    expect(within(second).queryByRole("button", { name: "Remove" })).toBeNull();

    await fireEvent.click(within(second).getByRole("button", { name: "Install…" }));
    expect(await screen.findByText("/h/two/settings.json", { selector: "[role=dialog] *" })).toBeTruthy();
    expect(agentHooksPreview).toHaveBeenCalledWith("/h/two");
    await fireEvent.click(screen.getByRole("button", { name: "Install" }));
    await waitFor(() => expect(installAgentHooks).toHaveBeenCalledWith("/h/two"));
    expect(installAgentHooks).toHaveBeenCalledTimes(1);

    await fireEvent.click(within(first).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(removeAgentHooks).toHaveBeenCalledWith("/h/.claude"));
  });

  it("escape_returns_focus_to_the_rows_opener", async () => {
    state.value = { ...BASE, agentsClaudeDirs: ["/h/two"] };
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), row("/h/two")]);
    render(AgentsSettings);
    const second = await screen.findByRole("group", { name: "Hooks in /h/two" });
    const open = within(second).getByRole("button", { name: "Install…" });
    await fireEvent.click(open);
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
    await fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(open));
  });

  it("codex_homes_list_shows_default_and_extras_with_remove", async () => {
    state.value = { ...BASE, agentsCodexDirs: ["/h/codex-two"] };
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), crow("/h/.codex", "notInstalled", false), crow("/h/codex-two")]);
    render(AgentsSettings);
    const list = await screen.findByRole("list", { name: "Codex homes" });
    await within(list).findByText("/h/.codex");
    expect(within(list).getByText("default")).toBeTruthy();
    expect(within(list).getAllByRole("button")).toHaveLength(1);
    await fireEvent.click(within(list).getByRole("button", { name: "Remove folder /h/codex-two" }));
    expect(patchSettings).toHaveBeenCalledWith({ agentsCodexDirs: [] });
    expect(patchSettings).not.toHaveBeenCalledWith(expect.objectContaining({ agentsClaudeDirs: expect.anything() }));
  });

  it("add_codex_home_saves_codex_dirs", async () => {
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), crow("/h/.codex")]);
    render(AgentsSettings);
    await screen.findAllByText("/h/.codex");
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), crow("/h/.codex"), crow("/x/cx")]);
    await fireEvent.input(screen.getByLabelText("Codex home"), { target: { value: " /x/cx " } });
    await fireEvent.click(screen.getByRole("button", { name: "Add Codex home" }));
    await waitFor(() => expect(patchSettings).toHaveBeenCalledWith({ agentsCodexDirs: ["/x/cx"] }));
    expect(screen.queryByText("No Codex sessions found there yet")).toBeNull();
  });

  it("add_codex_home_without_sessions_warns", async () => {
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), crow("/h/.codex")]);
    render(AgentsSettings);
    await screen.findAllByText("/h/.codex");
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), crow("/h/.codex"), crow("/new", "notInstalled", false)]);
    await fireEvent.input(screen.getByLabelText("Codex home"), { target: { value: "/new" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add Codex home" }));
    expect(await screen.findByText("No Codex sessions found there yet")).toBeTruthy();
    expect(patchSettings).toHaveBeenCalledWith({ agentsCodexDirs: ["/new"] });
  });

  it("missing_default_codex_home_is_listed_with_warning", async () => {
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), crow("/h/.codex", "notInstalled", false)]);
    render(AgentsSettings);
    const list = await screen.findByRole("list", { name: "Codex homes" });
    expect(await within(list).findByText("/h/.codex")).toBeTruthy();
    expect(within(list).getByText("No Codex sessions found there yet")).toBeTruthy();
  });

  it("add_codex_home_same_as_listed_is_undone", async () => {
    agentHooksStatus.mockResolvedValue([row("/h/.claude"), crow("/h/.codex")]);
    render(AgentsSettings);
    await screen.findAllByText("/h/.codex");
    await fireEvent.input(screen.getByLabelText("Codex home"), { target: { value: "~/.codex" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add Codex home" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Same folder as one already listed");
    expect(patchSettings).toHaveBeenLastCalledWith({ agentsCodexDirs: [] });
  });

  it("codex_hooks_row_and_dialog_use_codex_wording", async () => {
    agentHooksStatus.mockResolvedValue([row("/h/.claude", "installed"), crow("/h/.codex")]);
    render(AgentsSettings);
    const g = await screen.findByRole("group", { name: "Hooks in /h/.codex" });
    expect(within(g).getByText("Codex")).toBeTruthy();
    await fireEvent.click(within(g).getByRole("button", { name: "Install…" }));
    const dialog = await screen.findByRole("dialog", { name: "Install Codex hooks" });
    expect(within(dialog).getByText("/h/.codex/config.toml")).toBeTruthy();
    expect(within(dialog).getByText("/h/.codex/AGENTS.md")).toBeTruthy();
    expect(within(dialog).getByText("PREVIEW-JSON")).toBeTruthy();
    expect(within(dialog).getByText("Codex may ask you once to trust the new hooks.")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Install" }));
    await waitFor(() => expect(installAgentHooks).toHaveBeenCalledWith("/h/.codex"));
  });

  it("claude_dialog_has_no_codex_trust_line", async () => {
    render(AgentsSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Install…" }));
    const dialog = await screen.findByRole("dialog", { name: "Install Claude Code hooks" });
    expect(within(dialog).queryByText(/Codex/)).toBeNull();
  });
});
