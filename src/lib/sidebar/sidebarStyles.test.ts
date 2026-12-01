import { describe, expect, it } from "vitest";
import sidebar from "./Sidebar.svelte?raw";
import toast from "./CardToast.svelte?raw";
import repoCard from "./RepoCard.svelte?raw";

const styleOf = (src: string) => [...src.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].map((m) => m[1]).join("\n");
const markupOf = (src: string) => src.replace(/<style[^>]*>[\s\S]*?<\/style>/g, "").replace(/<script[^>]*>[\s\S]*?<\/script>/g, "");

describe("sidebar selection pill", () => {
  it("selected_row_every_descendant_white", () => {
    // Row components colour their own labels (running terminal green, agent orange…); on the
    // accent pill all of them must turn white, with specificity above any scoped `.row.x .lbl`.
    expect(styleOf(sidebar)).toMatch(
      /\.sidebar\[data-sidebar-style\]\s*:global\(\.row\.selected\)\s*:global\(\*\)\s*\{[^}]*color:\s*#fff/,
    );
  });

  it("selected_row_badge_translucent_chip", () => {
    expect(styleOf(sidebar)).toMatch(
      /:global\(\.row\.selected \.badge\)\s*\{[^}]*background:\s*rgba\(255,\s*255,\s*255,\s*0?\.2\)[^}]*border-color:\s*transparent/,
    );
  });

  it("selected_row_new_branch_button_hover_translucent", () => {
    expect(styleOf(repoCard)).toMatch(/:global\(\.row\.selected\) \.newb-btn:hover\s*\{[^}]*rgba\(255,\s*255,\s*255/);
  });

  it("card_toast_not_restyled_as_row", () => {
    // The sidebar-wide `.row` rules would otherwise reshape the floating error toast.
    expect(markupOf(toast)).not.toMatch(/class="(?:[^"]*\s)?row(?:\s[^"]*)?"/);
  });
});
