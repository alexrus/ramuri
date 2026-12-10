<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    title,
    count,
    collapsed,
    onToggle,
    indicator,
    trailing,
  }: {
    title: string;
    count: number;
    collapsed: boolean;
    onToggle: () => void;
    /** Shown only while collapsed. */
    indicator?: Snippet;
    trailing?: Snippet;
  } = $props();
</script>

<div class="sub-h">
  <button
    class="chev"
    class:collapsed
    data-no-drag
    aria-expanded={!collapsed}
    aria-label="{collapsed ? 'Expand' : 'Collapse'} {title}"
    onclick={onToggle}
  >
    <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
  </button>
  <span class="t">{title} &middot; {count}</span>
  {#if collapsed && indicator}{@render indicator()}{/if}
  <span class="sp"></span>
  {@render trailing?.()}
</div>

<style>
  .sub-h {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 10px 8px 2px calc(4px + var(--card-inset, 0px));
    font-size: 10.5px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    font-weight: 600;
  }
  .sp {
    flex: 1;
  }
  .chev {
    all: unset;
    box-sizing: border-box;
    color: var(--muted);
    cursor: pointer;
    display: inline-flex;
    border-radius: 4px;
    transition: transform 0.15s;
  }
  .chev:hover {
    color: var(--text);
  }
  .chev:focus-visible {
    outline: 1px solid var(--blue);
  }
  .chev.collapsed {
    transform: rotate(-90deg);
  }
  .i {
    width: 12px;
    height: 12px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
