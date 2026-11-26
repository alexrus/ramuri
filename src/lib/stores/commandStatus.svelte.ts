import { on } from "../ipc";
import type { CommandEvent } from "../generated/CommandEvent";

/** How long a finished command stays on the status bar. */
export const HOLD_MS = 60_000;

export type Shown = { id: number; text: string; state: "running" | "ok" | "failed" };

let current = $state<Shown | null>(null);
let timer: ReturnType<typeof setTimeout> | null = null;

export const commandStatus = {
  /** The newest user command, or `null` when nothing is shown. */
  get current(): Shown | null {
    return current;
  },
};

/** `program args…`, quoting args that hold whitespace (or are empty) so the line reads as a command. */
export function commandText(program: string, args: string[]): string {
  const quote = (a: string) => (a === "" || /\s/.test(a) ? `'${a}'` : a);
  return [program, ...args.map(quote)].join(" ");
}

function clearTimer(): void {
  if (timer !== null) clearTimeout(timer);
  timer = null;
}

/** A newer command replaces the shown one; a finish of any other command is ignored. */
export function onCommand(e: CommandEvent): void {
  if (e.phase.kind === "started") {
    clearTimer();
    current = { id: e.id, text: commandText(e.program, e.args), state: "running" };
    return;
  }
  if (current?.id !== e.id) return;
  current = { ...current, state: e.phase.ok ? "ok" : "failed" };
  clearTimer();
  timer = setTimeout(() => {
    timer = null;
    current = null;
  }, HOLD_MS);
}

/** Test helper: back to the initial state. */
export function resetCommandStatus(): void {
  clearTimer();
  current = null;
}

export async function initCommandStatus(): Promise<void> {
  await on("command", onCommand);
}
