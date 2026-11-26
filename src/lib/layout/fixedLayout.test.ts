import { describe, expect, it } from "vitest";
import app from "../../App.svelte?raw";
import theme from "../theme.css?raw";

describe("fixed layout", () => {
  it("app_panes_track_is_pinned", () => {
    const rule = app.match(/\.app-panes\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(rule).toMatch(/grid-template-rows:\s*minmax\(0,\s*1fr\)/);
    expect(rule).toMatch(/grid-template-columns:\s*minmax\(0,\s*1fr\)/);
  });

  it("window_never_scrolls", () => {
    expect(theme).toMatch(/html,\s*body\s*\{[^}]*overflow:\s*hidden/);
  });
});
