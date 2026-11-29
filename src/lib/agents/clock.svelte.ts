/** Shared "now", refreshed every 30 s so relative labels and cache timers re-render. */
export const clock = $state<{ now: Date }>({ now: new Date() });

let handle: ReturnType<typeof setInterval> | null = null;

/** Starts the ticker on first use; later calls do nothing. */
export function startClock(): void {
  if (handle !== null) return;
  clock.now = new Date();
  handle = setInterval(() => {
    clock.now = new Date();
  }, 30_000);
}

export function stopClock(): void {
  if (handle !== null) clearInterval(handle);
  handle = null;
}

export function clockRunning(): boolean {
  return handle !== null;
}
