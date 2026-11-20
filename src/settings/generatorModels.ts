/** `<datalist>` suggestions only; the Model field accepts any text. */
export const MODEL_SUGGESTIONS = {
  claude: ["sonnet", "opus", "haiku"],
  // Model ids found in the installed `codex` CLI binary (gpt-5.x-codex family).
  codex: ["gpt-5.3-codex", "gpt-5.2-codex", "gpt-5.1-codex-max"],
} as const;
