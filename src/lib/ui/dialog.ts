/** What `Dialog` hands to its children snippet. */
export type DialogApi = {
  /**
   * Internal busy (a `run` in flight) OR the external `busy` prop.
   * A reactive getter: read `api.busy` inside the snippet markup. Do not
   * destructure it (`{ busy } = api`), or the value stops updating.
   */
  readonly busy: boolean;
  /**
   * The error text of the last rejected `run`, or `null`. Render it inside the
   * panel (`{#if d.error}<p class="err" role="alert">{d.error}</p>{/if}`):
   * the `<dialog>` is transparent, so Dialog does not render it itself.
   * A reactive getter, like `busy`.
   */
  readonly error: string | null;
  /**
   * Runs `fn` under the busy guard. A no-op returning `false` while busy;
   * otherwise clears the error line, awaits `fn()`, shows the error line on
   * rejection, and resolves `true` only when `fn` resolved.
   */
  run: (fn: () => unknown) => Promise<boolean>;
};
