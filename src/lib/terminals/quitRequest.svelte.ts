import type { RunningProcess } from "../generated/RunningProcess";

let current = $state<RunningProcess[] | null>(null);
let unsaved = $state(false);

/** The running processes listed by the "Quit Ramuri?" confirmation, if open. */
export const quitRequest = {
  get value(): RunningProcess[] | null {
    return current;
  },
  /** Files has unsaved edits the quit would drop. */
  get unsaved(): boolean {
    return unsaved;
  },
  open(processes: RunningProcess[], hasUnsaved = false) {
    current = processes;
    unsaved = hasUnsaved;
  },
  clear() {
    current = null;
    unsaved = false;
  },
};
