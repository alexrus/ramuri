import type { TerminalInfo } from "../generated/TerminalInfo";

let current = $state<TerminalInfo | null>(null);

/** The terminal waiting for the "Stop <label>?" confirmation, if any. */
export const closeRequest = {
  get value(): TerminalInfo | null {
    return current;
  },
  open(t: TerminalInfo) {
    current = t;
  },
  clear() {
    current = null;
  },
};
