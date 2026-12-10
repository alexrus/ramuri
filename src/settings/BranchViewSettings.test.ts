// @vitest-environment jsdom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  patchSettings: vi.fn(async (_patch: unknown) => {}),
  refreshGenerators: vi.fn(),
  state: { value: null as any },
  // Bumped by a test to make `settings.value` reread (the mock is not a rune store).
  bump: () => {},
}));
vi.mock("../lib/stores/settings.svelte", async () => {
  const { SvelteMap } = await import("svelte/reactivity");
  const version = new SvelteMap<string, number>();
  h.bump = () => version.set("v", (version.get("v") ?? 0) + 1);
  return {
    settings: {
      get value() {
        version.get("v");
        return h.state.value;
      },
    },
    patchSettings: (p: unknown) => h.patchSettings(p),
  };
});
vi.mock("../lib/ipc", () => ({ refreshGenerators: () => h.refreshGenerators() }));

import StagedPosition from "./StagedPosition.svelte";
import DetailsPosition from "./DetailsPosition.svelte";
import FileGroups from "./FileGroups.svelte";
import GeneratorTool from "./GeneratorTool.svelte";

beforeAll(() => {
  if (!("PointerEvent" in globalThis)) {
    (globalThis as any).PointerEvent = class extends MouseEvent {
      pointerId: number;
      constructor(type: string, init: any = {}) {
        super(type, init);
        this.pointerId = init.pointerId ?? 1;
      }
    };
  }
});

const baseSettings = () => ({
  stagedPosition: "below",
  detailsPosition: "right",
  fileGroupsCollapseThreshold: 10,
  fileGroups: [
    { name: "Tests", patterns: ["**/*.test.*", "e2e/**"] },
    { name: "Docs", patterns: ["*.md"] },
    { name: "Source", patterns: [] },
  ],
  generator: "claude",
  generatorModel: { claude: "sonnet", codex: "gpt-5.3-codex" },
});

beforeEach(() => {
  h.patchSettings.mockReset();
  h.refreshGenerators.mockReset();
  h.refreshGenerators.mockResolvedValue({ claude: "/bin/claude", codex: "/bin/codex" });
  h.state.value = baseSettings();
});
afterEach(cleanup);

describe("DetailsPosition", () => {
  it("details_position_patches_setting", async () => {
    render(DetailsPosition);
    await fireEvent.click(screen.getByRole("button", { name: "Bottom" }));
    expect(h.patchSettings).toHaveBeenCalledWith({ detailsPosition: "bottom" });
  });
});

describe("StagedPosition", () => {
  it("staged_position_patches_setting", async () => {
    render(StagedPosition);
    await fireEvent.click(screen.getByRole("button", { name: "Above changes" }));
    expect(h.patchSettings).toHaveBeenCalledWith({ stagedPosition: "above" });
  });
});

describe("FileGroups", () => {
  it("threshold_clamped_on_change", async () => {
    render(FileGroups);
    const input = screen.getByLabelText("Auto-collapse threshold");
    await fireEvent.change(input, { target: { value: "0" } });
    expect(h.patchSettings).toHaveBeenLastCalledWith({ fileGroupsCollapseThreshold: 1 });
    await fireEvent.change(input, { target: { value: "5000" } });
    expect(h.patchSettings).toHaveBeenLastCalledWith({ fileGroupsCollapseThreshold: 999 });
  });

  it("add_group_before_source", async () => {
    render(FileGroups);
    await fireEvent.click(screen.getByRole("button", { name: "Add group" }));
    expect(h.patchSettings).toHaveBeenCalledWith({
      fileGroups: [
        baseSettings().fileGroups[0],
        baseSettings().fileGroups[1],
        { name: "New group", patterns: [] },
        { name: "Source", patterns: [] },
      ],
    });
  });

  it("source_not_deletable_but_renamable", async () => {
    render(FileGroups);
    expect(screen.queryByRole("button", { name: "Delete group Source" })).toBeNull();
    expect(screen.getByRole("button", { name: "Delete group Docs" })).toBeTruthy();
    await fireEvent.change(screen.getByLabelText("Group name Source"), {
      target: { value: "Everything else" },
    });
    expect(h.patchSettings).toHaveBeenCalledWith({
      fileGroups: [
        baseSettings().fileGroups[0],
        baseSettings().fileGroups[1],
        { name: "Everything else", patterns: [] },
      ],
    });
  });

  it("reorder_patches_list", async () => {
    const { container } = render(FileGroups);
    const rows = container.querySelectorAll<HTMLElement>("[data-repo-id]");
    expect(rows.length).toBe(2); // Source is not draggable
    rows.forEach((r, i) => {
      r.getBoundingClientRect = () =>
        ({ top: i * 40, height: 40, bottom: (i + 1) * 40, left: 0, right: 100, width: 100 }) as DOMRect;
    });
    const ptr = (type: string, y: number) =>
      new PointerEvent(type, { clientY: y, bubbles: true, button: 0 });
    rows[0].dispatchEvent(ptr("pointerdown", 10));
    window.dispatchEvent(ptr("pointermove", 100));
    window.dispatchEvent(ptr("pointerup", 100));
    const g = baseSettings().fileGroups;
    expect(h.patchSettings).toHaveBeenCalledWith({ fileGroups: [g[1], g[0], g[2]] });
  });

  it("arrow_down_moves_group_and_keeps_focus", async () => {
    h.state.value = {
      ...baseSettings(),
      fileGroups: [
        { name: "A", patterns: [] },
        { name: "B", patterns: [] },
        { name: "Source", patterns: [] },
      ],
    };
    const { container } = render(FileGroups);
    const grip = screen.getByRole("button", { name: "Move A" });
    grip.focus();
    await fireEvent.keyDown(grip, { key: "ArrowDown" });
    expect(h.patchSettings).toHaveBeenCalledWith({
      fileGroups: [
        { name: "B", patterns: [] },
        { name: "A", patterns: [] },
        { name: "Source", patterns: [] },
      ],
    });
    await waitFor(() => expect(document.activeElement).toBe(container.querySelectorAll(".grip")[1]));
    expect(container.querySelector("[aria-live='polite']")?.textContent).toBe("Moved A to position 2");
  });

  it("arrow_moves_are_serialized", async () => {
    const [A, B, C, S] = ["A", "B", "C", "Source"].map((name) => ({ name, patterns: [] }));
    h.state.value = { ...baseSettings(), fileGroups: [A, B, C, S] };
    let resolve!: () => void;
    h.patchSettings.mockImplementation(
      (p: any) =>
        new Promise<void>((r) => {
          resolve = () => {
            h.state.value = { ...h.state.value, fileGroups: p.fileGroups };
            h.bump();
            r();
          };
        }),
    );
    const { container } = render(FileGroups);
    const live = () => container.querySelector("[aria-live='polite']")?.textContent;
    const grip = screen.getByRole("button", { name: "Move A" });
    void fireEvent.keyDown(grip, { key: "ArrowDown" });
    void fireEvent.keyDown(grip, { key: "ArrowDown" });
    expect(h.patchSettings).toHaveBeenCalledTimes(1);
    expect(h.patchSettings).toHaveBeenLastCalledWith({ fileGroups: [B, A, C, S] });
    expect(live()).toBe("");
    resolve();
    await waitFor(() => expect(live()).toBe("Moved A to position 2"));
    await waitFor(() => expect(document.activeElement).toBe(container.querySelectorAll(".grip")[1]));
    await fireEvent.keyDown(screen.getByRole("button", { name: "Move A" }), { key: "ArrowDown" });
    expect(h.patchSettings).toHaveBeenCalledTimes(2);
    expect(h.patchSettings).toHaveBeenLastCalledWith({ fileGroups: [B, C, A, S] });
    resolve();
    await waitFor(() => expect(live()).toBe("Moved A to position 3"));
  });

  it("failed_move_is_not_announced", async () => {
    h.state.value = {
      ...baseSettings(),
      fileGroups: [
        { name: "A", patterns: [] },
        { name: "B", patterns: [] },
        { name: "Source", patterns: [] },
      ],
    };
    h.patchSettings.mockRejectedValueOnce(new Error("disk full"));
    const { container } = render(FileGroups);
    await fireEvent.keyDown(screen.getByRole("button", { name: "Move A" }), { key: "ArrowDown" });
    await waitFor(() => expect(container.textContent).toContain("Couldn't save: disk full"));
    expect(container.querySelector("[aria-live='polite']")?.textContent).toBe("");
  });

  it("arrow_keys_stop_at_edges", async () => {
    h.state.value = {
      ...baseSettings(),
      fileGroups: [
        { name: "A", patterns: [] },
        { name: "B", patterns: [] },
        { name: "Source", patterns: [] },
      ],
    };
    render(FileGroups);
    await fireEvent.keyDown(screen.getByRole("button", { name: "Move A" }), { key: "ArrowUp" });
    await fireEvent.keyDown(screen.getByRole("button", { name: "Move B" }), { key: "ArrowDown" });
    expect(h.patchSettings).not.toHaveBeenCalled();
  });

  it("catch_all_has_no_move_button", () => {
    render(FileGroups);
    expect(screen.queryByRole("button", { name: "Move Source" })).toBeNull();
    expect(screen.getAllByRole("button", { name: /^Move / }).length).toBe(2);
  });

  it("pattern_chip_add_remove", async () => {
    render(FileGroups);
    await fireEvent.click(screen.getByRole("button", { name: "Remove pattern e2e/** from Tests" }));
    expect(h.patchSettings).toHaveBeenLastCalledWith({
      fileGroups: [{ name: "Tests", patterns: ["**/*.test.*"] }, ...baseSettings().fileGroups.slice(1)],
    });

    const add = screen.getByLabelText("Add pattern to Docs");
    await fireEvent.input(add, { target: { value: "docs/**" } });
    await fireEvent.keyDown(add, { key: "Enter" });
    expect(h.patchSettings).toHaveBeenLastCalledWith({
      fileGroups: [
        baseSettings().fileGroups[0],
        { name: "Docs", patterns: ["*.md", "docs/**"] },
        baseSettings().fileGroups[2],
      ],
    });
  });

  it("delete_group_patches_list", async () => {
    render(FileGroups);
    await fireEvent.click(screen.getByRole("button", { name: "Delete group Docs" }));
    expect(h.patchSettings).toHaveBeenCalledWith({
      fileGroups: [baseSettings().fileGroups[0], baseSettings().fileGroups[2]],
    });
  });
});

describe("GeneratorTool", () => {
  it("missing_cli_option_disabled", async () => {
    h.refreshGenerators.mockResolvedValue({ claude: "/bin/claude", codex: null });
    render(GeneratorTool);
    await waitFor(() => expect(screen.getByText("Not found on PATH")).toBeTruthy());
    expect((screen.getByRole("radio", { name: "Codex CLI" }) as HTMLInputElement).disabled).toBe(true);
    expect((screen.getByRole("radio", { name: "Claude CLI" }) as HTMLInputElement).disabled).toBe(false);
    expect(screen.getByText("Found at /bin/claude")).toBeTruthy();
    await fireEvent.click(screen.getByRole("radio", { name: "None" }));
    expect(h.patchSettings).toHaveBeenCalledWith({ generator: "none" });
  });

  it("model_field_per_cli_hidden_for_none", async () => {
    render(GeneratorTool);
    const model = () => screen.queryByLabelText("Model") as HTMLInputElement | null;
    expect(model()!.value).toBe("sonnet");
    await fireEvent.change(model()!, { target: { value: "opus" } });
    expect(h.patchSettings).toHaveBeenLastCalledWith({ generatorModel: { claude: "opus" } });

    cleanup();
    h.state.value = { ...baseSettings(), generator: "codex" };
    render(GeneratorTool);
    await waitFor(() => expect(model()!.value).toBe("gpt-5.3-codex"));
    await fireEvent.change(model()!, { target: { value: "gpt-5.2-codex" } });
    expect(h.patchSettings).toHaveBeenLastCalledWith({ generatorModel: { codex: "gpt-5.2-codex" } });

    cleanup();
    h.state.value = { ...baseSettings(), generator: "none" };
    render(GeneratorTool);
    expect(model()).toBeNull();
  });
});

describe("errors and unloaded settings", () => {
  it("detect_failure_shows_message", async () => {
    h.refreshGenerators.mockRejectedValue(new Error("boom"));
    render(GeneratorTool);
    await waitFor(() => expect(screen.getByText("Detection failed")).toBeTruthy());
    expect((screen.getByRole("radio", { name: "Claude CLI" }) as HTMLInputElement).disabled).toBe(false);
  });

  it("save_failure_shows_error_and_resets_input", async () => {
    h.patchSettings.mockRejectedValueOnce(new Error("disk full"));
    render(FileGroups);
    const input = screen.getByLabelText("Auto-collapse threshold") as HTMLInputElement;
    await fireEvent.change(input, { target: { value: "50" } });
    await waitFor(() => expect(screen.getByText("Couldn't save: disk full")).toBeTruthy());
    expect(input.value).toBe("10");
  });

  it("controls_disabled_until_settings_loaded", async () => {
    h.state.value = null;
    render(FileGroups);
    render(StagedPosition);
    render(GeneratorTool);
    const add = screen.getByRole("button", { name: "Add group" }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);
    await fireEvent.click(add);
    expect((screen.getByRole("button", { name: "Above changes" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("radio", { name: "None" }) as HTMLInputElement).disabled).toBe(true);
    expect((screen.getByLabelText("Auto-collapse threshold") as HTMLInputElement).disabled).toBe(true);
    expect(h.patchSettings).not.toHaveBeenCalled();
  });

  it("generator_radio_resets_after_failed_save", async () => {
    h.patchSettings.mockRejectedValueOnce(new Error("disk full"));
    render(GeneratorTool);
    const claude = screen.getByRole("radio", { name: "Claude CLI" }) as HTMLInputElement;
    const codex = screen.getByRole("radio", { name: "Codex CLI" }) as HTMLInputElement;
    await waitFor(() => expect(codex.disabled).toBe(false));
    await fireEvent.click(codex);
    await waitFor(() => expect(screen.getByText("Couldn't save: disk full")).toBeTruthy());
    expect(claude.checked).toBe(true);
    expect(codex.checked).toBe(false);
  });
});

describe("GeneratorTool detection refresh", () => {
  it("redetects_on_window_focus", async () => {
    h.refreshGenerators.mockResolvedValue({ claude: null, codex: null });
    render(GeneratorTool);
    await waitFor(() => expect(screen.getAllByText("Not found on PATH")).toHaveLength(2));
    h.refreshGenerators.mockResolvedValue({ claude: "/bin/claude", codex: null });
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => expect(screen.getByText("Found at /bin/claude")).toBeTruthy());
    expect(h.refreshGenerators).toHaveBeenCalledTimes(2);
  });
});
