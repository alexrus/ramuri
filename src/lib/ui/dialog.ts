/** What `Dialog` hands to its children snippet. */
export type DialogApi = {
  /**
   * Internal busy (a `run` in flight) OR the external `busy` prop.
   * A reactive getter: read `api.busy` inside the snippet markup. Do not
   * destructure it (`{ busy } = api`), or the value stops updating.
   */
  readonly busy: boolean;
  /**
   * Runs `fn` under the busy guard. A no-op returning `false` while busy;
   * otherwise clears the error line, awaits `fn()`, shows the error line on
   * rejection, and resolves `true` only when `fn` resolved.
   */
  run: (fn: () => unknown) => Promise<boolean>;
};
