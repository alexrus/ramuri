<script lang="ts">
  import { commandStatus } from "../stores/commandStatus.svelte";

  const shown = $derived(commandStatus.current);
</script>

<footer class="statusbar">
  <div class="left"></div>
  {#if shown}
    <div class="command {shown.state}" title={shown.text}>
      {#if shown.state === "running"}
        <span class="spinner" aria-label="Running"></span>
      {:else if shown.state === "ok"}
        <span class="icon" aria-label="Succeeded">✓</span>
      {:else}
        <span class="icon" aria-label="Failed">✗</span>
      {/if}
      <span class="text">{shown.text}</span>
    </div>
  {/if}
</footer>

<style>
  .statusbar {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    height: 22px;
    padding: 0 10px;
    border-top: 1px solid var(--border);
    background: var(--sidebar);
    color: var(--muted);
    font-size: 11px;
  }
  .left { flex: 1; min-width: 0; }
  .command {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 70%;
  }
  .text {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  }
  .icon { flex: none; font-weight: 600; }
  .ok .icon { color: var(--green); }
  .failed .icon { color: var(--red); }
  .spinner {
    flex: none;
    width: 9px;
    height: 9px;
    border: 1.5px solid var(--border-strong);
    border-top-color: var(--blue);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
</style>
