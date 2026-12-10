function isEditableTarget(target: EventTarget | null): boolean {
  if (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement
  ) {
    return true;
  }
  if (target instanceof HTMLElement) {
    return target.isContentEditable || target.closest("[contenteditable]") !== null;
  }
  return false;
}

/**
 * Keyboard navigation for commit lists: ArrowUp/ArrowDown move the selection,
 * Escape closes the details drawer. Never acts while the user is typing.
 */
export function commitKeydown(
  e: KeyboardEvent,
  shas: readonly string[],
  selected: string | null,
  select: (sha: string) => void,
  close: () => void,
): void {
  if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return;
  if (isEditableTarget(e.target)) return;

  if (e.key === "Escape") {
    if (selected === null) return;
    e.preventDefault();
    close();
    return;
  }

  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
  if (shas.length === 0) return;

  const idx = selected === null ? -1 : shas.indexOf(selected);
  let next: string | undefined;
  if (idx === -1) {
    next = shas[0];
  } else if (e.key === "ArrowDown") {
    next = shas[idx + 1];
  } else {
    next = shas[idx - 1];
  }
  if (next === undefined) return;
  e.preventDefault();
  select(next);
}
