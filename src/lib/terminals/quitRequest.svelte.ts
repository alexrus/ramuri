import type { RunningProcess } from "../generated/RunningProcess";

let current = $state<RunningProcess[] | null>(null);

/** The running processes listed by the "Quit Ramuri?" confirmation, if open. */
export const quitRequest = {
  get value(): RunningProcess[] | null {
    return current;
  },
  open(processes: RunningProcess[]) {
    current = processes;
  },
  clear() {
    current = null;
  },
};
