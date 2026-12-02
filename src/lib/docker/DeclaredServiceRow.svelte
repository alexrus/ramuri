<script lang="ts">
  let {
    name,
    onSelect,
  }: {
    name: string;
    /** There is no container to show: the card selects the group. */
    onSelect: () => void;
  } = $props();
</script>

<!-- A service declared in a compose file that never ran: no menu, no state. -->
<div
  class="row dk child"
  role="treeitem"
  aria-selected="false"
  tabindex="0"
  title={name}
  onclick={onSelect}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
>
  <svg class="i ico" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="8" /></svg>
  <span class="lbl">{name}</span>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 8px 4px calc(26px + var(--card-inset, 0px));
    border-radius: 6px;
    min-height: 28px;
    box-sizing: border-box;
    cursor: pointer;
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 12px;
  }
  .row:hover {
    background: var(--card-hover);
  }
  .ico {
    color: var(--faint);
  }
  .lbl {
    flex: 1;
    min-width: 0;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .i {
    flex: none;
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
