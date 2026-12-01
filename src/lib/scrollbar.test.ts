import { describe, expect, it } from "vitest";
import theme from "./theme.css?raw";

describe("global scrollbar", () => {
  it("is 4px wide", () => {
    expect(theme).toMatch(/::-webkit-scrollbar\s*\{[^}]*width:\s*4px/);
  });

  it("uses a discreet theme color for the thumb", () => {
    expect(theme).toMatch(/::-webkit-scrollbar-thumb\s*\{[^}]*var\(--border-strong\)/);
  });

  it("darkens the thumb on hover", () => {
    expect(theme).toMatch(/::-webkit-scrollbar-thumb:hover\s*\{[^}]*var\(--faint\)/);
  });

  it("does not set scrollbar-width globally (it disables ::-webkit-scrollbar)", () => {
    expect(theme).not.toMatch(/^\s*\*?\s*\{[^}]*scrollbar-width/m);
  });
});
