import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { Theme } from "./generated/Theme";

/** The body text size in `theme.css`; `fontSize` zooms the UI relative to it. */
const BASE_FONT_SIZE = 13;

/** `system` removes `data-theme` (the CSS follows the OS), else sets it. */
export function applyTheme(theme: Theme, root: HTMLElement = document.documentElement): void {
  if (theme === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", theme);
}

/** Zooms the whole window so body text is about `px`; a failure is logged, never thrown. */
export async function applyFontSize(
  px: number,
  webview: { setZoom(f: number): Promise<void> } = getCurrentWebview(),
): Promise<void> {
  try {
    await webview.setZoom(px / BASE_FONT_SIZE);
  } catch (e) {
    console.error("zoom failed", e);
  }
}
