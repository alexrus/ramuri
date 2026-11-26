/** Insertion index for client `y`: how many `rows` have their vertical midpoint above it. */
export function indexAt(rows: HTMLElement[], y: number): number {
  let idx = 0;
  for (const row of rows) {
    const r = row.getBoundingClientRect();
    if (y > r.top + r.height / 2) idx++;
  }
  return idx;
}

/** Thickness of the insertion line, px. */
const HEIGHT = 4;
/** Distance from the first row's top / last row's bottom: half the sidebar's 8px card gap. */
const EDGE = 4;

/**
 * Show the blue insertion line inside `node` (which must be `position: relative`), centred in the
 * gap before `rows[k]` (above the first row for k = 0, below the last when `k` is past the end), so
 * it reads as a separate bar rather than a card border. Reuses one element.
 */
export function showMarker(node: HTMLElement, rows: HTMLElement[], k: number): void {
  let marker = node.querySelector<HTMLElement>(":scope > .drop-marker");
  if (!marker) {
    marker = document.createElement("div");
    marker.className = "drop-marker";
    marker.style.cssText =
      "position:absolute;left:4px;right:4px;background:var(--blue);pointer-events:none;z-index:2;" +
      "box-shadow:0 0 0 2px color-mix(in srgb, var(--blue) 25%, transparent);";
    marker.style.height = `${HEIGHT}px`;
    marker.style.borderRadius = `${HEIGHT / 2}px`;
    node.appendChild(marker);
  }
  const base = node.getBoundingClientRect().top;
  let y = 0;
  if (rows.length > 0) {
    if (k >= rows.length) y = rows[rows.length - 1].getBoundingClientRect().bottom + EDGE;
    else if (k === 0) y = rows[0].getBoundingClientRect().top - EDGE;
    else y = (rows[k - 1].getBoundingClientRect().bottom + rows[k].getBoundingClientRect().top) / 2;
    y -= base;
  }
  marker.style.top = `${y - HEIGHT / 2}px`;
}

/** Remove `node`'s insertion line, if any. */
export function hideMarker(node: HTMLElement): void {
  node.querySelector(":scope > .drop-marker")?.remove();
}
