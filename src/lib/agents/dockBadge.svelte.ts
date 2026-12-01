import { getCurrentWindow } from "@tauri-apps/api/window";
import { activeCardRepoIds } from "../sidebar/order";
import { activity } from "../stores/activity.svelte";
import { allAgents } from "../stores/agents.svelte";
import { selection } from "../stores/selection.svelte";
import { settings } from "../stores/settings.svelte";
import { clock } from "../ui/clock.svelte";
import { waitingVisibleCount } from "./logic";

/**
 * Remembers the last count sent. Returns what to send (`undefined` value clears the badge
 * at 0), or `null` when unchanged. The first call always sends, clearing a leftover badge.
 */
export function badgeGate(): (count: number) => { value: number | undefined } | null {
  let last: number | null = null;
  return (count) => {
    if (count === last) return null;
    last = count;
    return { value: count > 0 ? count : undefined };
  };
}

/** Sets the Dock badge on this window; a failure is logged, never thrown. */
export async function pushBadge(value: number | undefined): Promise<void> {
  try {
    await getCurrentWindow().setBadgeCount(value);
  } catch (e) {
    console.error("dock badge failed", e);
  }
}

let stop: (() => void) | null = null;

/**
 * Keeps the Dock badge equal to the orange agent rows the sidebar shows: active cards only
 * (inactive repos have no agent rows), same rule, show settings and defaults as the repo
 * cards, re-counted on the shared clock tick.
 * Idempotent; returns the cleanup.
 */
export function startDockBadge(): () => void {
  if (stop) return stop;
  const gate = badgeGate();
  const cleanup = $effect.root(() => {
    $effect(() => {
      const cfg = settings.value;
      const count = waitingVisibleCount(
        allAgents(),
        activeCardRepoIds(selection.repos, cfg?.ui.repoOrder ?? [], (id) => activity.get(id)),
        {
          cacheWarm: cfg?.agentsShowCacheWarm ?? true,
          open: cfg?.agentsShowOpen ?? true,
          desktop: cfg?.agentsShowDesktop ?? false,
        },
        clock.now,
      );
      const send = gate(count);
      if (send) void pushBadge(send.value);
    });
  });
  stop = () => {
    cleanup();
    stop = null;
  };
  return stop;
}
