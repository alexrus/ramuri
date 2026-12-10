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
 * Commit one step from `selected` in list order (1 = down / next, -1 = up / previous).
 * No selection, or one no longer listed: the first commit. Past either end: undefined.
 */
export function stepSha(shas: readonly string[], selected: string | null, dir: -1 | 1): string | undefined {
  if (shas.length === 0) return undefined;
  const idx = selected === null ? -1 : shas.indexOf(selected);
  return idx === -1 ? shas[0] : shas[idx + dir];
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
  const next = stepSha(shas, selected, e.key === "ArrowDown" ? 1 : -1);
  if (next === undefined) return;
  e.preventDefault();
  select(next);
}
