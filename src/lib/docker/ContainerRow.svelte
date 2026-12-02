<script lang="ts">
  import type { ContainerInfo } from "../generated/ContainerInfo";
  import { containerRowView } from "./rowView";

  let {
    container,
    selected = false,
    onSelect,
    onContextMenu,
  }: {
    container: ContainerInfo;
    selected?: boolean;
    onSelect: () => void;
    /** Right click: the card opens the row menu (reversible actions only). */
    onContextMenu: (e: MouseEvent) => void;
  } = $props();

  const view = $derived(containerRowView(container));
</script>

<!-- No buttons on purpose: actions live in the right-click menu and the panel. -->
<div
  class="row dk child {view.tone}"
  class:selected
  role="treeitem"
  aria-selected={selected}
  tabindex="0"
  title={view.title}
  onclick={onSelect}
  oncontextmenu={(e) => {
    e.preventDefault();
    onContextMenu(e);
  }}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
>
  <svg class="i ico" viewBox="0 0 24 24" aria-hidden="true">
    {#if view.icon === "box"}
      <path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z" /><path d="m3.3 7 8.7 5 8.7-5" /><path d="M12 22V12" />
    {:else if view.icon === "boxX"}
      <circle cx="12" cy="12" r="9" /><path d="m15 9-6 6" /><path d="m9 9 6 6" />
    {:else if view.icon === "warn"}
      <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3" /><path d="M12 9v4" /><path d="M12 17h.01" />
    {:else if view.icon === "spin"}
      <path d="M21 12a9 9 0 1 1-6.22-8.56" />
    {:else}
      <rect x="6" y="5" width="4" height="14" rx="1" /><rect x="14" y="5" width="4" height="14" rx="1" />
    {/if}
  </svg>
  <span class="lbl">{view.text}</span>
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
    color: var(--muted);
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 12px;
  }
  .row:hover {
    background: var(--card-hover);
  }
  .row.selected {
    background: var(--selected);
  }
  .lbl {
    flex: 1;
    min-width: 0;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .running .ico,
  .running .lbl {
    color: var(--green);
  }
  .running .lbl {
    font-weight: 600;
  }
  .stopped .ico {
    color: var(--faint);
  }
  .stopped .lbl,
  .muted .lbl {
    color: var(--muted);
  }
  .muted .ico {
    color: var(--muted);
  }
  .error .ico,
  .error .lbl {
    color: var(--red);
  }
  .warn .ico,
  .warn .lbl {
    color: var(--yellow);
  }
  .warn .lbl {
    font-weight: 600;
  }
  .busy .ico {
    color: var(--yellow);
    animation: dk-spin 1.2s linear infinite;
  }
  .busy .lbl {
    color: var(--yellow);
  }
  @keyframes dk-spin {
    to {
      transform: rotate(360deg);
    }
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
