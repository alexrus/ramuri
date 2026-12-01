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

  it("statusbar_lives_in_detail_column", () => {
    const detail = app.match(/\{#snippet detail\(\)\}([\s\S]*?)\{\/snippet\}/)?.[1] ?? "";
    expect(detail).toMatch(/<StatusBar\s*\/>/);
    expect(app.match(/<StatusBar\s*\/>/g)?.length).toBe(1);
    expect(app).not.toMatch(/app-column/);
  });

  it("detail_content_track_is_pinned", () => {
    // The detail content takes what is left above the status bar; long content scrolls inside it.
    const col = app.match(/\.detail-column\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(col).toMatch(/flex-direction:\s*column/);
    expect(col).toMatch(/height:\s*100%/);
    const content = app.match(/\.detail-content\s*\{([^}]*)\}/)?.[1] ?? "";
    expect(content).toMatch(/flex:\s*1/);
    expect(content).toMatch(/min-height:\s*0/);
    expect(content).toMatch(/grid-template-rows:\s*minmax\(0,\s*1fr\)/);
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
