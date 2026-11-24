import type { Selection } from "../stores/selection-logic";

/**
 * The terminal the user is looking at: selected in the main window, the
 * window visible and the app frontmost (focused); otherwise `null`.
 */
export function shownTerminal(sel: Selection, visible: boolean, focused: boolean): string | null {
  return sel.kind === "terminal" && visible && focused ? sel.terminalId : null;
}
