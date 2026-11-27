import { describe, expect, it } from "vitest";
import theme from "./theme.css?raw";

const sources = import.meta.glob("/src/**/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const FILLED = /\.(danger-fill|primary)\b[^{}]*\{[^}]*(background|color)|\.btn\.danger\s*\{[^}]*background/;
const styleOf = (src: string) => [...src.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].map((m) => m[1]).join("\n");

describe("button styles", () => {
  it("no_component_defines_filled_button_colors", () => {
    const bad = Object.entries(sources)
      .filter(([, src]) => {
        const css = styleOf(src);
        // Filled variants get their colors and hover only from theme.css.
        return FILLED.test(css);
      })
      .map(([path]) => path);
    expect(bad).toEqual([]);
  });

  it("theme_defines_filled_hovers", () => {
    expect(theme).toContain(".btn.primary:hover:not(:disabled)");
    expect(theme).toContain(".btn.danger-fill:hover:not(:disabled)");
  });

  it("dark_hover_lightens_fills", () => {
    // Dark mode puts dark text on the fill: darkening it on hover would cut contrast below AA.
    const dark = theme.slice(theme.indexOf("prefers-color-scheme: dark"));
    expect(dark).toMatch(/--fill-hover-mix:\s*white/);
    expect(theme).toMatch(/\[data-theme="dark"\][^}]*--fill-hover-mix:\s*white/);
    expect(theme).toContain("color-mix(in srgb, var(--red) 88%, var(--fill-hover-mix))");
  });
});
