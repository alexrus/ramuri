/** Room the detail pane (diff) always keeps next to a resizable list. */
export const MIN_DETAILS_WIDTH = 320;

/** In-memory list width plus its bounds; `value` survives tab/branch/repo switches, not restarts. */
export interface ListWidth {
  value: number;
  readonly default: number;
  readonly min: number;
}

/** Clamps a list width; `containerWidth` 0 means unknown, so only `min` applies. `min` wins over the details room. */
export function clampListWidth(px: number, containerWidth: number, min: number): number {
  const max = containerWidth > 0 ? containerWidth - MIN_DETAILS_WIDTH : Infinity;
  return Math.max(min, Math.min(max, px));
}

/** History tab: commit list next to commit details. */
export const historyListWidth: ListWidth = $state({ value: 300, default: 300, min: 200 });

/** Changes tab: file lists + commit area next to the diff. min 270 (user pick): widest commit row ("Amend last commit" checkbox + "Amend last commit" button) measured ~293px in Chromium incl. 20px padding + 1px border. */
export const changesListWidth: ListWidth = $state({ value: 340, default: 340, min: 270 });
