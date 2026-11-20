import type { ChecksState } from "../generated/ChecksState";

const SEVERITY: ChecksState[] = ["none", "passed", "running", "failed"];

/** The worst of the given checks states (failed > running > passed > none). */
export function worstChecks(states: ChecksState[]): ChecksState {
  let worst: ChecksState = "none";
  for (const s of states) if (SEVERITY.indexOf(s) > SEVERITY.indexOf(worst)) worst = s;
  return worst;
}
