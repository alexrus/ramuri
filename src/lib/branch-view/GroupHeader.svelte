<script lang="ts">
  import type { Side } from "./changes";
  import Icon from "../ui/Icon.svelte";

  let {
    name,
    count,
    collapsed,
    onToggle,
    side = "changes",
    checkDisabled = false,
    onCheck,
  }: {
    name: string;
    count: number;
    collapsed: boolean;
    onToggle: () => void;
    /** With `onCheck`, a stage / unstage checkbox for the whole group sits before the chevron. */
    side?: Side;
    checkDisabled?: boolean;
    onCheck?: () => void;
  } = $props();

  const verb = $derived(side === "changes" ? "Stage" : "Unstage");
</script>

<div class="gh-row" class:check={!!onCheck}>
  {#if onCheck}
    <input
      type="checkbox"
      aria-label="{verb} group {name}"
      checked={side === "staged"}
      disabled={checkDisabled}
      onclick={(e) => {
        // the files move lists when the next snapshot lands; never flip the box by hand
        e.preventDefault();
        e.stopPropagation();
        onCheck();
      }}
    />
  {/if}
  <button class="gh" aria-expanded={!collapsed} onclick={onToggle}>
    <Icon name="chev" class={collapsed ? "chev shut" : "chev"} />
    {name} · {count}
  </button>
</div>

<style>
  .gh-row { display: flex; align-items: center; }
  .gh-row.check { padding-left: 14px; }
  input { margin: 0; }
  .gh {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: 1;
    min-width: 0;
    border: 0;
    background: transparent;
    color: var(--muted, #888);
    font: inherit;
    font-size: 11px;
    font-weight: 600;
    padding: 3px 10px;
    text-align: left;
    cursor: pointer;
  }
  .check .gh { padding-left: 6px; }
  .gh :global(.chev) { transition: transform 0.1s; }
  .gh :global(.chev.shut) { transform: rotate(-90deg); }
</style>
