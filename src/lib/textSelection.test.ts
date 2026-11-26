import { describe, expect, it } from "vitest";
import theme from "./theme.css?raw";

const sources = import.meta.glob("/src/**/*.svelte", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const styleOf = (src: string) => [...src.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)].map((m) => m[1]).join("\n");

describe("text selection", () => {
  it("body_is_not_selectable", () => {
    expect(theme).toMatch(/body\s*\{[^}]*user-select:\s*none/);
    expect(theme).toMatch(/\.selectable\s*\{[^}]*user-select:\s*text/);
  });

  it("only_theme_opts_into_selection", () => {
    // Content areas opt in with the shared `.selectable` class, which also scopes Cmd/Ctrl+A.
    const bad = Object.entries(sources)
      .filter(([, src]) => /user-select:\s*text/.test(styleOf(src)))
      .map(([p]) => p);
    expect(bad).toEqual([]);
  });

  it("content_areas_are_selectable", () => {
    for (const p of [
      "/src/lib/diff/DiffViewer.svelte",
      "/src/lib/branch-view/CommitDetails.svelte",
      "/src/lib/merge/ConflictDiff.svelte",
      // Commit / hook errors and the fatal "install git" hint must stay copyable.
      "/src/lib/branch-view/CommitArea.svelte",
      "/src/lib/merge/MergeCommitArea.svelte",
      "/src/lib/merge/RebaseContinueArea.svelte",
      "/src/lib/FatalError.svelte",
    ])
      expect(sources[p], p).toMatch(/class="[^"]*\bselectable\b/);
  });

  it("none_rules_are_webkit_prefixed", () => {
    // WKWebView needs the prefix; without it line numbers / markers inherit `.selectable`.
    const bad = Object.entries(sources)
      .filter(([, src]) => {
        const css = styleOf(src);
        const plain = css.match(/(?<!-webkit-)user-select:\s*none/g)?.length ?? 0;
        const prefixed = css.match(/-webkit-user-select:\s*none/g)?.length ?? 0;
        return plain !== prefixed;
      })
      .map(([p]) => p);
    expect(bad).toEqual([]);
  });
});
