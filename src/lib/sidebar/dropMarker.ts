/** Height of the placeholder card, px. */
const HEIGHT = 16;
/** Gap between sidebar cards, px (matches `.active { gap: 8px }`). */
const GAP = 8;
/** How far rows at and after the drop slot move down to make room for the placeholder. */
const SHIFT = HEIGHT + GAP;

/** Row rect without the temporary shift `showMarker` applied, so hit-testing does not chase it. */
function rectOf(row: HTMLElement): { top: number; bottom: number; height: number } {
  const r = row.getBoundingClientRect();
  const shift = Number(row.dataset.dropShift ?? 0);
  return { top: r.top - shift, bottom: r.bottom - shift, height: r.height };
}

/** Insertion index for client `y`: how many `rows` have their (unshifted) vertical midpoint above it. */
export function indexAt(rows: HTMLElement[], y: number): number {
  let idx = 0;
  for (const row of rows) {
    const r = rectOf(row);
    if (y > r.top + r.height / 2) idx++;
  }
  return idx;
}

function setShift(row: HTMLElement, on: boolean) {
  if (on) {
    row.dataset.dropShift = String(SHIFT);
    row.style.transform = `translateY(${SHIFT}px)`;
  } else {
    delete row.dataset.dropShift;
    row.style.transform = "";
  }
}

/**
 * Show an empty dashed blue card inside `node` (which must be `position: relative`) in the slot of
 * `rows[k]` (after the last row when `k` is past the end), and push `rows[k..]` down to make room.
 * Reuses one element. `hideMarker` undoes all of it.
 */
export function showMarker(node: HTMLElement, rows: HTMLElement[], k: number): void {
  let marker = node.querySelector<HTMLElement>(":scope > .drop-marker");
  if (!marker) {
    marker = document.createElement("div");
    marker.className = "drop-marker";
    marker.style.cssText =
      "position:absolute;left:0;right:0;box-sizing:border-box;pointer-events:none;" +
      "border:2px dashed var(--blue);background:color-mix(in srgb, var(--blue) 10%, transparent);";
    marker.style.height = `${HEIGHT}px`;
    marker.style.borderRadius = "9px";
    node.appendChild(marker);
  }
  const base = node.getBoundingClientRect().top;
  let y = 0;
  if (rows.length > 0) y = k < rows.length ? rectOf(rows[k]).top : rectOf(rows[rows.length - 1]).bottom + GAP;
  marker.style.top = `${y - base}px`;
  rows.forEach((row, i) => setShift(row, i >= k));
  node.style.paddingBottom = `${SHIFT}px`;
}

/** Remove the placeholder and put every shifted row back. */
export function hideMarker(node: HTMLElement): void {
  node.querySelector(":scope > .drop-marker")?.remove();
  node.querySelectorAll<HTMLElement>("[data-drop-shift]").forEach((row) => setShift(row, false));
  node.style.paddingBottom = "";
}
