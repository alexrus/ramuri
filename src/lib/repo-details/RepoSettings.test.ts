// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

const h = vi.hoisted(() => ({
  data: null as any,
  state: { baseOverride: null, autoFetchEnabled: true, lastFetch: null } as any,
  interval: 5,
  patch: vi.fn(async (..._a: unknown[]) => {}),
}));

vi.mock("../stores/snapshots.svelte", () => ({ snapshots: { get: () => ({ data: h.data, status: { kind: "fresh" } }) } }));
vi.mock("../stores/repoStates.svelte", () => ({
  repoStates: { get: () => h.state },
  patchRepoState: (...a: unknown[]) => h.patch(...a),
}));
vi.mock("../stores/settings.svelte", () => ({
  settings: { get value() { return { autoFetchIntervalMin: h.interval }; } },
}));

import RepoSettings from "./RepoSettings.svelte";

const data = (base: any) => ({ base, localBranches: [{ name: "main" }, { name: "develop" }] });
const select = () => screen.getByRole("combobox", { name: "Base branch" }) as HTMLSelectElement;

beforeEach(() => {
  h.data = data({ name: "main", source: { kind: "auto" } });
  h.state = { baseOverride: null, autoFetchEnabled: true, lastFetch: null };
  h.interval = 5;
  h.patch.mockClear();
});
afterEach(cleanup);

describe("repo settings", () => {
  it("base_dropdown_writes_override", async () => {
    render(RepoSettings, { repoId: 1 });
    await fireEvent.change(select(), { target: { value: "develop" } });
    expect(h.patch).toHaveBeenCalledWith(1, { baseOverride: "develop" });
  });

  it("auto_option_clears_override", async () => {
    h.data = data({ name: "develop", source: { kind: "override" } });
    render(RepoSettings, { repoId: 1 });
    expect(select().value).toBe("develop");
    expect(Array.from(select().options)[0].textContent).toBe("Auto");
    await fireEvent.change(select(), { target: { value: "auto" } });
    expect(h.patch).toHaveBeenCalledWith(1, { baseOverride: null });
  });

  it("auto_label_names_detected_base", () => {
    render(RepoSettings, { repoId: 1 });
    expect(Array.from(select().options).map((o) => o.textContent)).toEqual(["Auto (main)", "main", "develop"]);
  });

  it("auto_none_found_without_base", () => {
    h.data = data(null);
    render(RepoSettings, { repoId: 1 });
    expect(Array.from(select().options)[0].textContent).toBe("Auto (none found)");
  });

  it("auto_fetch_toggle_writes_state", async () => {
    render(RepoSettings, { repoId: 1 });
    expect(screen.getByText("Every 5 min while active (from Settings)")).toBeTruthy();
    await fireEvent.click(screen.getByRole("checkbox", { name: "Auto-fetch" }));
    expect(h.patch).toHaveBeenCalledWith(1, { autoFetchEnabled: false });
  });

  it("auto_fetch_disabled_when_interval_off", () => {
    h.interval = 0;
    render(RepoSettings, { repoId: 1 });
    expect((screen.getByRole("checkbox", { name: "Auto-fetch" }) as HTMLInputElement).disabled).toBe(true);
    expect(screen.getByText("Auto-fetch is off in Settings")).toBeTruthy();
  });
});
