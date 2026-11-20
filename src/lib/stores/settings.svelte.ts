import { getSettings, on, updateSettings } from "../ipc";
import type { Settings } from "../generated/Settings";

let current = $state<Settings | null>(null);
let eventCount = 0;

export const settings = {
  get value(): Settings | null {
    return current;
  },
};

let initPromise: Promise<Settings> | null = null;

/** Idempotent: every caller shares one listener and one fetch. */
export function initSettings(): Promise<Settings> {
  initPromise ??= load();
  return initPromise;
}

async function load(): Promise<Settings> {
  await on("settings-changed", (s) => {
    eventCount++;
    current = s;
  });
  const s = await getSettings();
  // a settings-changed event that landed meanwhile is at least as new
  current ??= s;
  return current;
}

/** RFC 7386 merge patch; the result also arrives via `settings-changed`. */
export async function patchSettings(patch: unknown): Promise<void> {
  const before = eventCount;
  const result = await updateSettings(patch);
  // the settings-changed event is authoritative; only assign if none arrived meanwhile
  if (eventCount === before) current = result;
}
