import { describe, expect, it } from "vitest";
import theme from "./theme.css?raw";
import treeToolbar from "./tree/TreeToolbar.svelte?raw";

describe("global scrollbar", () => {
  it("is 4px wide", () => {
    expect(theme).toMatch(/::-webkit-scrollbar\s*\{[^}]*width:\s*4px/);
  });

  it("uses a discreet theme color for the thumb", () => {
    expect(theme).toMatch(/::-webkit-scrollbar-thumb\s*\{[^}]*var\(--scroll\)/);
  });

  it("darkens the thumb on hover", () => {
    expect(theme).toMatch(/::-webkit-scrollbar-thumb:hover\s*\{[^}]*var\(--scroll-hover\)/);
  });

  it("keeps the tree toolbar focus row scrollbar hidden on WebKit without scrollbar-width support", () => {
    expect(treeToolbar).toMatch(/\.focus::-webkit-scrollbar\s*\{[^}]*display:\s*none/);
  });

  it("does not set scrollbar-width globally (it disables ::-webkit-scrollbar)", () => {
    expect(theme).not.toMatch(/^\s*\*?\s*\{[^}]*scrollbar-width/m);
  });
});
