// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/svelte";

import SettingsApp from "./SettingsApp.svelte";

afterEach(cleanup);

describe("SettingsApp", () => {
  it("renders_sections_in_order", () => {
    render(SettingsApp);

    const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);

    expect(headings).toEqual(["General", "File groups", "Fetch & pull", "GitHub", "Tools"]);
  });
});
