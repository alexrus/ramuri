/**
 * Native-style select-all: Cmd/Ctrl+A selects only the `.selectable` area the user last
 * clicked in (diff, commit message, logs…), never the whole window. Text fields keep native
 * behavior. Outside any selectable area the shortcut does nothing.
 */

export function isSelectAll(e: KeyboardEvent): boolean {
  return (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "a";
}

function isTextField(t: EventTarget | null): boolean {
  if (!(t instanceof HTMLElement)) return false;
  return t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t.isContentEditable;
}

/** `"native"`: let the browser handle it; an element: select its contents; `null`: select nothing. */
export function selectAllTarget(target: EventTarget | null, lastDown: Element | null): "native" | Element | null {
  if (isTextField(target)) return "native";
  return lastDown?.closest(".selectable") ?? null;
}

export function installSelectAll(win: Window = window): () => void {
  let lastDown: Element | null = null;
  const onDown = (e: Event) => {
    lastDown = e.target instanceof Element ? e.target : null;
  };
  const onKey = (e: KeyboardEvent) => {
    if (!isSelectAll(e)) return;
    const t = selectAllTarget(e.target, lastDown);
    if (t === "native") return;
    e.preventDefault();
    const sel = win.getSelection();
    if (t) sel?.selectAllChildren(t);
    else sel?.removeAllRanges();
  };
  win.addEventListener("pointerdown", onDown, true);
  win.addEventListener("keydown", onKey, true);
  return () => {
    win.removeEventListener("pointerdown", onDown, true);
    win.removeEventListener("keydown", onKey, true);
  };
}
