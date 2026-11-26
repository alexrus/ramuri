<script lang="ts">
  /**
   * Collapsible "Action output" strip at the top of a docker panel; the panel keeps it until it unmounts.
   * `open` is bound so the panel can expand it when a long action starts or an action fails.
   */
  let { lines, open = $bindable(false) }: { lines: string[]; open?: boolean } = $props();
  let pre = $state<HTMLPreElement>();

  // Keeps the newest output in view while open.
  $effect(() => {
    void lines.length;
    if (open && pre) pre.scrollTop = pre.scrollHeight;
  });
</script>

<div class="strip">
  <button class="head" aria-expanded={open} onclick={() => (open = !open)}>
    <svg class="i chev" class:open viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
    <span>Action output</span>
  </button>
  {#if open}<pre bind:this={pre}>{lines.join("\n")}</pre>{/if}
</div>

<style>
  .strip {
    flex: none;
    border-bottom: 1px solid var(--border);
    background: var(--card);
  }
  .head {
    all: unset;
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    box-sizing: border-box;
    padding: 5px 16px;
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    font-weight: 600;
    color: var(--muted);
    cursor: pointer;
  }
  .head:hover {
    color: var(--text);
  }
  .chev {
    transform: rotate(-90deg);
    transition: transform 0.1s;
  }
  .chev.open {
    transform: none;
  }
  pre {
    margin: 0;
    padding: 6px 16px 10px;
    max-height: 180px;
    overflow: auto;
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 11.5px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
    color: var(--text);
  }
  .i {
    width: 12px;
    height: 12px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
