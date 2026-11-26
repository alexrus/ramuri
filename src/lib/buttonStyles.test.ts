import { describe, expect, it } from "vitest";
import theme from "./theme.css?raw";

const sources = import.meta.glob("/src/**/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const FILLED = /\.(danger-fill|primary)\b[^{}]*\{[^}]*background|\.btn\.danger\s*\{[^}]*background/;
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
});
