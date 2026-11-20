import type { HighlighterCore, ThemedToken } from "shiki/core";

export type Highlighter = HighlighterCore;
export type Token = ThemedToken;

const EXT: Record<string, string> = {
  ts: "typescript",
  tsx: "tsx",
  js: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  jsx: "jsx",
  svelte: "svelte",
  rs: "rust",
  py: "python",
  go: "go",
  json: "json",
  toml: "toml",
  yaml: "yaml",
  yml: "yaml",
  md: "markdown",
  css: "css",
  html: "html",
  sh: "shellscript",
  swift: "swift",
  kt: "kotlin",
  java: "java",
  c: "c",
  h: "c",
  cpp: "cpp",
  rb: "ruby",
};

export function langFromPath(path: string): string | null {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  if (dot < 0) return null;
  return EXT[name.slice(dot + 1).toLowerCase()] ?? null;
}

// Each language is its own dynamic import, so Rollup splits it into a separate chunk.
const LANGS: Record<string, () => Promise<{ default: any }>> = {
  typescript: () => import("shiki/langs/typescript.mjs"),
  tsx: () => import("shiki/langs/tsx.mjs"),
  javascript: () => import("shiki/langs/javascript.mjs"),
  jsx: () => import("shiki/langs/jsx.mjs"),
  svelte: () => import("shiki/langs/svelte.mjs"),
  rust: () => import("shiki/langs/rust.mjs"),
  python: () => import("shiki/langs/python.mjs"),
  go: () => import("shiki/langs/go.mjs"),
  json: () => import("shiki/langs/json.mjs"),
  toml: () => import("shiki/langs/toml.mjs"),
  yaml: () => import("shiki/langs/yaml.mjs"),
  markdown: () => import("shiki/langs/markdown.mjs"),
  css: () => import("shiki/langs/css.mjs"),
  html: () => import("shiki/langs/html.mjs"),
  shellscript: () => import("shiki/langs/shellscript.mjs"),
  swift: () => import("shiki/langs/swift.mjs"),
  kotlin: () => import("shiki/langs/kotlin.mjs"),
  java: () => import("shiki/langs/java.mjs"),
  c: () => import("shiki/langs/c.mjs"),
  cpp: () => import("shiki/langs/cpp.mjs"),
  ruby: () => import("shiki/langs/ruby.mjs"),
};

let memo: Promise<Highlighter> | null = null;

export function loadHighlighter(): Promise<Highlighter> {
  memo ??= (async () => {
    const [{ createHighlighterCore }, { createJavaScriptRegexEngine }, light, dark] =
      await Promise.all([
        import("shiki/core"),
        import("shiki/engine/javascript"),
        import("shiki/themes/github-light.mjs"),
        import("shiki/themes/github-dark.mjs"),
      ]);
    return createHighlighterCore({
      themes: [light.default, dark.default],
      langs: [],
      engine: createJavaScriptRegexEngine(),
    });
  })();
  memo.catch(() => (memo = null));
  return memo;
}

/** Loads the grammar for `lang` on demand; a no-op for unknown ids or injected fakes. */
export async function ensureLang(hl: Highlighter, lang: string): Promise<void> {
  const load = LANGS[lang];
  if (!load || typeof hl.loadLanguage !== "function") return;
  if (hl.getLoadedLanguages?.().includes(lang)) return;
  await hl.loadLanguage((await load()).default);
}

export function highlightHunk(
  hl: Highlighter,
  lines: string[],
  lang: string,
  dark: boolean,
): Token[][] {
  return hl.codeToTokensBase(lines.join("\n"), {
    lang,
    theme: dark ? "github-dark" : "github-light",
  });
}
