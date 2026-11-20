import { patchSettings } from "../lib/stores/settings.svelte";

/** Patches settings; resolves to an inline error line, or `null` on success. */
export async function trySave(patch: unknown): Promise<string | null> {
  try {
    await patchSettings(patch);
    return null;
  } catch (e) {
    const msg = e instanceof Error ? e.message : typeof e === "string" ? e : JSON.stringify(e);
    return `Couldn't save: ${msg}`;
  }
}
