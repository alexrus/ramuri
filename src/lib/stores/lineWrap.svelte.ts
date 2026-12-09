import { settings } from "./settings.svelte";

// Option+Z flips this for the app session only; never saved, so a restart falls back to the setting.
let override = $state<boolean | null>(null);

export const lineWrap = {
  get value(): boolean {
    return override ?? settings.value?.lineWrap ?? true;
  },
};

export function toggleLineWrap(): void {
  override = !lineWrap.value;
}

/** Test-only: drop the session override. */
export function resetLineWrapOverride(): void {
  override = null;
}
