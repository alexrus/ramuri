/** Insertion index for client `y`: how many `rows` have their vertical midpoint above it. */
export function indexAt(rows: HTMLElement[], y: number): number {
  let idx = 0;
  for (const row of rows) {
    const r = row.getBoundingClientRect();
    if (y > r.top + r.height / 2) idx++;
  }
  return idx;
}

/**
 * Show the blue insertion line inside `node` (which must be `position: relative`): at the top of
 * `rows[k]`, or at the bottom of the last row when `k` is past the end. Reuses one element.
 */
export function showMarker(node: HTMLElement, rows: HTMLElement[], k: number): void {
  let marker = node.querySelector<HTMLElement>(":scope > .drop-marker");
  if (!marker) {
    marker = document.createElement("div");
    marker.className = "drop-marker";
    marker.style.cssText = "position:absolute;left:0;right:0;height:2px;background:var(--blue);pointer-events:none;";
    node.appendChild(marker);
  }
  const base = node.getBoundingClientRect().top;
  let y = 0;
  if (rows.length > 0) {
    const ref = k < rows.length ? rows[k] : rows[rows.length - 1];
    const r = ref.getBoundingClientRect();
    y = (k < rows.length ? r.top : r.bottom) - base;
  }
  marker.style.top = `${y - 1}px`;
}

/** Remove `node`'s insertion line, if any. */
export function hideMarker(node: HTMLElement): void {
  node.querySelector(":scope > .drop-marker")?.remove();
}
