export type TerminalKeyAction = "clear" | "copy" | "selectAll" | "pass" | "none";

/**
 * What a key event in a terminal does. Without ⌘ everything goes to the
 * shell (`pass`). ⌘K clears, ⌘C copies a selection (no selection: nothing),
 * ⌘A selects all; any other ⌘ key is left to the app and its menu (`none`),
 * which also covers ⌘V (paste arrives as a DOM `paste` event).
 */
export function terminalKeyAction(e: KeyboardEvent, hasSelection: boolean): TerminalKeyAction {
  if (!e.metaKey) return "pass";
  switch (e.key.toLowerCase()) {
    case "k":
      return "clear";
    case "c":
      return hasSelection ? "copy" : "none";
    case "a":
      return "selectAll";
    default:
      return "none";
  }
}
