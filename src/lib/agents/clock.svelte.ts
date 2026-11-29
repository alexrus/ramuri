/** Shared "now", refreshed every 30 s so relative labels and cache timers re-render. */
export const clock = $state<{ now: Date }>({ now: new Date() });

setInterval(() => {
  clock.now = new Date();
}, 30_000);
