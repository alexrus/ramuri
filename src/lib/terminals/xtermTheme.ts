import type { ITheme } from "@xterm/xterm";

const ANSI = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"] as const;
const cap = (s: string) => s[0].toUpperCase() + s.slice(1);

/** xterm.js colors from the app's theme tokens; `css` reads a custom property. */
export function xtermTheme(css: (name: string) => string): ITheme {
  const theme: Record<string, string> = {
    background: css("--window"),
    foreground: css("--text"),
    cursor: css("--text"),
    cursorAccent: css("--window"),
    selectionBackground: css("--selected"),
  };
  for (const c of ANSI) {
    theme[c] = css(`--term-${c}`);
    theme[`bright${cap(c)}`] = css(`--term-bright-${c}`);
  }
  return theme as ITheme;
}

/** Reads custom properties of the document root as currently computed. */
export function rootCss(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}
