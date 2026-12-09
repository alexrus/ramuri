import { getCurrentWebview } from "@tauri-apps/api/webview";
import type { Theme } from "./generated/Theme";

/** `system` removes `data-theme` (the CSS follows the OS), else sets it. */
export function applyTheme(theme: Theme, root: HTMLElement = document.documentElement): void {
  if (theme === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", theme);
}

/** Zooms the whole window to `percent`; a failure is logged, never thrown. */
export async function applyZoom(
  percent: number,
  webview: { setZoom(f: number): Promise<void> } = getCurrentWebview(),
): Promise<void> {
  try {
    await webview.setZoom(percent / 100);
  } catch (e) {
    console.error("zoom failed", e);
  }
}
