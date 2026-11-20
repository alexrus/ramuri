import type { Theme } from "./generated/Theme";

/** `system` removes `data-theme` (the CSS follows the OS), else sets it. */
export function applyTheme(theme: Theme, root: HTMLElement = document.documentElement): void {
  if (theme === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", theme);
}
