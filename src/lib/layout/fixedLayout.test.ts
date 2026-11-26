import { describe, expect, it } from "vitest";
import app from "../../App.svelte?raw";
import theme from "../theme.css?raw";
import sidebar from "../sidebar/Sidebar.svelte?raw";

describe("fixed layout", () => {
  it("app_panes_track_is_pinned", () => {
    const rule = app.match(/\.app-panes\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(rule).toMatch(/grid-template-rows:\s*minmax\(0,\s*1fr\)/);
    expect(rule).toMatch(/grid-template-columns:\s*minmax\(0,\s*1fr\)/);
  });

  it("sidebar_children_never_shrink", () => {
    // In the scrolling flex column, a child with `overflow: hidden` (InactiveCard) would be squashed
    // to nothing instead of making the sidebar scroll.
    expect(sidebar).toMatch(/\.sidebar\s*>\s*:global\(\*\)\s*\{[^}]*flex-shrink:\s*0/);
  });

  it("window_never_scrolls", () => {
    expect(theme).toMatch(/html,\s*body\s*\{[^}]*overflow:\s*hidden/);
  });
});
