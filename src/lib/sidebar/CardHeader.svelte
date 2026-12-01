<script lang="ts">
  import { features } from "../features";

  let {
    name,
    collapsed,
    selected = false,
    waiting = 0,
    working = 0,
    onToggleCollapsed,
    onSelect,
    onNewTerminal,
    onNewWorktree,
    newWorktreeBusy = false,
    onDeactivate,
  }: {
    name: string;
    collapsed: boolean;
    selected?: boolean;
    /** Agents waiting for the user / working; shown only while the card is collapsed. */
    waiting?: number;
    working?: number;
    onToggleCollapsed: () => void;
    onSelect: () => void;
    onNewTerminal?: () => void;
    /** Set only for a main checkout that can add a worktree (born HEAD); the button is hidden otherwise. */
    onNewWorktree?: () => void;
    /** A worktree create is running: the button is disabled. */
    newWorktreeBusy?: boolean;
    onDeactivate: () => void;
  } = $props();
</script>

<div class="card-h" class:selected class:collapsed>
  <button
    class="chev"
    class:collapsed
    data-no-drag
    aria-expanded={!collapsed}
    aria-label={collapsed ? "Expand card" : "Collapse card"}
    onclick={onToggleCollapsed}
  >
    <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg>
  </button>
  <svg class="i pkg" viewBox="0 0 24 24" aria-hidden="true"
    ><path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z" /><path d="M12 22V12" /><path d="m3.3 7 7.7 4.7a2 2 0 0 0 2 0L20.7 7" /></svg
  >
  <span class="name" role="link" tabindex="0" title={name} onclick={onSelect} onkeydown={(e) => e.key === "Enter" && onSelect()}
    >{name}</span
  >
  {#if collapsed && (waiting > 0 || working > 0)}
    <span class="hcount">
      {#if waiting > 0}
        <span class="dot o" title="{waiting} waiting for you"
          ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M18 11V6a2 2 0 0 0-4 0v1" /><path d="M14 10V4a2 2 0 0 0-4 0v2" /><path d="M10 10.5V6a2 2 0 0 0-4 0v8" /><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15" /></svg>{waiting}</span
        >
      {/if}
      {#if working > 0}
        <span class="dot b" title="{working} working"
          ><svg class="i spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.22-8.56" /></svg>{working}</span
        >
      {/if}
    </span>
  {/if}
  <span class="acts">
  {#if onNewWorktree}
    <button class="icon-btn wt" data-no-drag aria-label="New worktree" title="New worktree" disabled={newWorktreeBusy} onclick={onNewWorktree}>
      <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
        ><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" /><circle cx="9" cy="11" r="1.5" /><circle cx="9" cy="17" r="1.5" /><circle cx="15" cy="12" r="1.5" /><path d="M9 12.5v3" /><path d="M15 13.5c0 2-6 1-6 2" /></svg
      >
    </button>
  {/if}
  {#if features.terminals}
    <button class="icon-btn" data-no-drag aria-label="New terminal" title="New terminal" onclick={onNewTerminal}>
      <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m4 17 6-6-6-6" /><path d="M12 19h8" /></svg>
    </button>
  {/if}
  <button class="icon-btn" data-no-drag aria-label="Deactivate {name}" title="Deactivate" onclick={onDeactivate}>
    <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2v10" /><path d="M18.4 6.6a9 9 0 1 1-12.77.04" /></svg>
  </button>
  </span>
</div>

<style>
  .card-h {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 26px;
    padding: 0 6px;
    color: var(--text);
    border-radius: 6px;
  }
  .pkg {
    color: var(--faint);
  }
  .card-h.selected .pkg {
    color: var(--blue);
  }
  .name {
    font-weight: 500;
    font-size: 13px;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: pointer;
  }
  .card-h.selected .name,
  :global(.sidebar[data-sidebar-style="blocks"]) .name {
    font-weight: 650;
  }
  .name:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  /* Actions always show on an expanded card. On a collapsed card they show on hover or
     keyboard focus and take the place of the counters. */
  .acts {
    display: none;
    gap: 2px;
    align-items: center;
  }
  .card-h:not(.collapsed) .acts,
  .card-h:hover .acts,
  .card-h:focus-within .acts {
    display: inline-flex;
  }
  .card-h:hover .hcount,
  .card-h:focus-within .hcount {
    display: none;
  }
  .chev,
  .icon-btn {
    all: unset;
    box-sizing: border-box;
    color: var(--muted);
    cursor: pointer;
    display: inline-flex;
    padding: 3px;
    border-radius: 5px;
  }
  .chev {
    padding: 0;
    transition: transform 0.15s;
  }
  .chev.collapsed {
    transform: rotate(-90deg);
  }
  .icon-btn:hover {
    background: var(--sidebar-hover);
    color: var(--text);
  }
  .icon-btn.wt {
    color: var(--wt);
  }
  .icon-btn:disabled {
    opacity: 0.45;
    cursor: default;
    background: none;
  }
  .hcount {
    display: inline-flex;
    gap: 4px;
    align-items: center;
  }
  .dot {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    font-size: 11px;
    font-weight: 650;
  }
  .dot.o {
    color: var(--orange);
  }
  .dot.b {
    color: var(--blue);
  }
  .dot .i {
    width: 12px;
    height: 12px;
  }
  .spin {
    animation: hc-spin 1.4s linear infinite;
  }
  @keyframes hc-spin {
    to {
      transform: rotate(360deg);
    }
  }
  .i {
    width: 14px;
    height: 14px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
