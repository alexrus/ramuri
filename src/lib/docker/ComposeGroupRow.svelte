<script lang="ts">
  import type { ComposeGroup } from "../generated/ComposeGroup";
  import { DOCKER_PATH } from "./dockerIcon";
  import { configErrorSummary, groupRowView } from "./rowView";

  let {
    group,
    collapsed,
    selected = false,
    onToggle,
    onSelect,
    onContextMenu,
  }: {
    group: ComposeGroup;
    collapsed: boolean;
    selected?: boolean;
    onToggle: () => void;
    onSelect: () => void;
    /** Right click: the card opens the row menu (reversible actions only). */
    onContextMenu: (e: MouseEvent) => void;
  } = $props();

  const view = $derived(groupRowView(group));
</script>

<!-- The chevron is the only button; actions live in the right-click menu and the panel. -->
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
  oncontextmenu={(e) => {
    e.preventDefault();
    onContextMenu(e);
  }}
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
  <svg class="i gico docker {view.tone}" data-icon="docker" viewBox="0 0 24 24" aria-hidden="true"><path d={DOCKER_PATH} /></svg
  >
  <span class="lbl">{group.project}</span>
  <span class="cnt" title={group.configError ? configErrorSummary(group.configError) : undefined}>{view.count}</span>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 8px 4px calc(6px + var(--card-inset, 0px));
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
  .gico.docker {
    fill: currentColor;
    stroke: none;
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
  .gico.notCreated {
    color: var(--faint);
    opacity: 0.55;
  }
  .gico.invalid {
    color: var(--yellow);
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
