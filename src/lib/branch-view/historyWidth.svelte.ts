export const DEFAULT_HISTORY_LIST_WIDTH = 300;
export const MIN_HISTORY_LIST_WIDTH = 200;
/** Room the commit details/diff always keep next to the list. */
export const MIN_DETAILS_WIDTH = 320;

/** Clamps the commit list width; `containerWidth` 0 means unknown, so only the min applies. */
export function clampHistoryListWidth(px: number, containerWidth: number): number {
  const max = containerWidth > 0 ? containerWidth - MIN_DETAILS_WIDTH : Infinity;
  return Math.max(MIN_HISTORY_LIST_WIDTH, Math.min(max, px));
}

/** In-memory only: shared by every repo/branch while the app runs, back to the default on restart. */
export const historyListWidth = $state({ value: DEFAULT_HISTORY_LIST_WIDTH });
