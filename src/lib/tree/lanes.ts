export type Slot = string | null;

export interface LaneRow {
  sha: string;
  lane: number;
  before: Slot[];
  after: Slot[];
  parents: string[];
}

export interface LaneState {
  slots: Slot[];
}

export const emptyLanes: LaneState = { slots: [] };

function takeFree(slots: Slot[], sha: string): void {
  const free = slots.indexOf(null);
  if (free === -1) slots.push(sha);
  else slots[free] = sha;
}

export function layoutPage(
  commits: { sha: string; parents: string[] }[],
  state: LaneState,
): { rows: LaneRow[]; state: LaneState } {
  const slots: Slot[] = [...state.slots];
  const rows: LaneRow[] = [];

  for (const { sha, parents } of commits) {
    const before = [...slots];

    let lane = slots.indexOf(sha);
    if (lane === -1) {
      lane = slots.indexOf(null);
      if (lane === -1) {
        slots.push(null);
        lane = slots.length - 1;
      }
    }
    for (let i = 0; i < slots.length; i++) {
      if (i !== lane && slots[i] === sha) slots[i] = null;
    }

    slots[lane] = parents[0] ?? null;
    for (const p of parents.slice(1)) {
      if (!slots.includes(p)) takeFree(slots, p);
    }

    while (slots.length > 0 && slots[slots.length - 1] === null) slots.pop();

    rows.push({ sha, lane, before, after: [...slots], parents: [...parents] });
  }

  return { rows, state: { slots } };
}

export function laneCount(rows: LaneRow[]): number {
  let max = 0;
  for (const r of rows) {
    max = Math.max(max, r.before.length, r.after.length, r.lane + 1);
  }
  return max;
}
