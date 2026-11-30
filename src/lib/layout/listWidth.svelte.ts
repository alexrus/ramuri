/** Room the detail pane (diff) always keeps next to a resizable list. */
export const MIN_DETAILS_WIDTH = 320;

/** In-memory list width plus its bounds; `value` survives tab/branch/repo switches, not restarts. */
export interface ListWidth {
  value: number;
  readonly default: number;
  readonly min: number;
}

/** Clamps a list width; `containerWidth` 0 means unknown, so only `min` applies. `min` wins over the details room. */
export function clampListWidth(px: number, containerWidth: number, min: number, detailsMin: number = MIN_DETAILS_WIDTH): number {
  const max = containerWidth > 0 ? containerWidth - detailsMin : Infinity;
  return Math.max(min, Math.min(max, px));
}

/** History tab: commit list next to commit details. */
export const historyListWidth: ListWidth = $state({ value: 300, default: 300, min: 200 });

/** History tab: commit details + file list next to the diff (middle column). min 335: picked by the user. */
export const historyDetailsWidth: ListWidth = $state({ value: 335, default: 335, min: 335 });

/** Changes tab: file lists + commit area next to the diff. min 270: picked by the user after trying 265-320 in the app; keeps the "Amend last commit" row on one line. */
export const changesListWidth: ListWidth = $state({ value: 340, default: 340, min: 270 });

/** Tree tab: graph list next to commit details. */
export const treeListWidth: ListWidth = $state({ value: 520, default: 520, min: 320 });

/** Tree tab: commit details + file list next to the diff (middle column). */
export const treeDetailsWidth: ListWidth = $state({ value: 335, default: 335, min: 335 });
