import { getSettings, on, updateSettings } from "../ipc";
import type { Settings } from "../generated/Settings";

let current = $state<Settings | null>(null);

export const settings = {
  get value(): Settings | null {
    return current;
  },
};

export async function initSettings(): Promise<Settings> {
  await on("settings-changed", (s) => (current = s));
  const s = await getSettings();
  // a settings-changed event that landed meanwhile is at least as new
  current ??= s;
  return current;
}

/** RFC 7386 merge patch; the result also arrives via `settings-changed`. */
export async function patchSettings(patch: unknown): Promise<void> {
  current = await updateSettings(patch);
}
