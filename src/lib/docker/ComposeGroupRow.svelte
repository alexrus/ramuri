<script lang="ts">
  import type { ComposeGroup } from "../generated/ComposeGroup";
  import { groupRowView } from "./rowView";

  let {
    group,
    collapsed,
    selected = false,
    onToggle,
    onSelect,
  }: {
    group: ComposeGroup;
    collapsed: boolean;
    selected?: boolean;
    onToggle: () => void;
    onSelect: () => void;
  } = $props();

  const view = $derived(groupRowView(group));
</script>

<!-- The chevron is the only button; no context menu on purpose. -->
<div
  class="row grp"
  class:closed={collapsed}
  class:selected
  role="treeitem"
  aria-selected={selected}
  aria-expanded={!collapsed}
  tabindex="0"
  title={group.project}
  onclick={onSelect}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
>
  <button
    class="chev"
    data-no-drag
    aria-label="{collapsed ? 'Expand' : 'Collapse'} {group.project}"
    onclick={(e) => {
      e.stopPropagation();
      onToggle();
    }}
    onkeydown={(e) => e.stopPropagation()}
    ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg></button
  >
  <svg class="i gico {view.tone}" viewBox="0 0 24 24" aria-hidden="true"
    ><path d="m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z" /><path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65" /><path d="m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65" /></svg
  >
  <span class="lbl">{group.project}</span>
  <span class="cnt">{view.count}</span>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 8px 4px 6px;
    border-radius: 6px;
    min-height: 28px;
    box-sizing: border-box;
    cursor: pointer;
    font-size: 12.5px;
    color: var(--text);
  }
  .row:hover {
    background: var(--card-hover);
  }
  .row.selected {
    background: var(--selected);
  }
  .chev {
    display: inline-grid;
    place-items: center;
    padding: 0;
    border: none;
    background: none;
    color: var(--muted);
    cursor: pointer;
    transition: transform 0.12s;
  }
  .chev .i {
    width: 13px;
    height: 13px;
  }
  .closed .chev {
    transform: rotate(-90deg);
  }
  .lbl {
    flex: 1;
    min-width: 0;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cnt {
    font-size: 11.5px;
    color: var(--muted);
  }
  .gico.green {
    color: var(--green);
  }
  .gico.red {
    color: var(--red);
  }
  .gico.yellow {
    color: var(--yellow);
  }
  .gico.grey {
    color: var(--faint);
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
