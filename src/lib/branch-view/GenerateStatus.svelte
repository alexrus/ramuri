<script lang="ts">
  import { cliLabel } from "./changes";

  let {
    cli,
    running,
    stagedCount = 0,
    startedAt = 0,
    error = null,
    retryDisabled = false,
    onCancel,
    onRetry,
  }: {
    cli: "claude" | "codex";
    running: boolean;
    stagedCount?: number;
    startedAt?: number;
    error?: { text: string; stderr: string } | null;
    retryDisabled?: boolean;
    onCancel: () => void;
    onRetry: () => void;
  } = $props();

  let now = $state(Date.now());
  $effect(() => {
    if (!running) return;
    now = Date.now();
    const t = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(t);
  });
  const secs = $derived(Math.max(0, Math.floor((now - startedAt) / 1000)));
  const files = $derived(`${stagedCount} staged ${stagedCount === 1 ? "file" : "files"}`);
  // last non-empty stderr line, as a short reason
  const reason = $derived(
    error?.stderr
      .split("\n")
      .map((l) => l.trim())
      .filter(Boolean)
      .pop() ?? "",
  );
</script>

{#if running}
  <div class="gen-state" role="status">
    <span class="spin" aria-hidden="true"></span>
    <span>Generating with {cliLabel(cli)} from {files}… {secs} s</span>
    <span class="spacer"></span>
    <button class="btn" onclick={onCancel}>Cancel</button>
  </div>
{:else if error}
  <div class="gen-state err">
    <span>{cliLabel(cli)} failed{reason ? `: ${reason}` : ""}.</span>
    <span>{error.text}</span>
    <span class="spacer"></span>
    <button class="btn" disabled={retryDisabled} onclick={onRetry}>Retry</button>
  </div>
{/if}

<style>
  .gen-state {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    font-size: 11.5px;
    border-top: 1px solid var(--border, #ddd);
    background: var(--card, transparent);
  }
  .gen-state.err { color: var(--red, #c0392b); flex-wrap: wrap; }
  .spacer { flex: 1; }
  .spin {
    width: 10px;
    height: 10px;
    border: 2px solid var(--blue, #2b6cb0);
    border-right-color: transparent;
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  .btn {
    font: inherit;
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 5px;
    border: 1px solid var(--border-strong, #ccc);
    background: var(--card, transparent);
    color: var(--text, inherit);
    cursor: pointer;
  }
</style>
