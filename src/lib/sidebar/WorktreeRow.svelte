<script lang="ts">
  import { features } from "../features";
  import type { WorktreeRow } from "./worktreeRows";

  let {
    row,
    selected = false,
    onSelect,
    onNewTerminal,
    onContextMenu,
  }: {
    row: WorktreeRow;
    selected?: boolean;
    onSelect: () => void;
    onNewTerminal: () => void;
    onContextMenu: (e: MouseEvent) => void;
  } = $props();

  const plural = (n: number) => `${n} commit${n === 1 ? "" : "s"}`;
  const canOpen = $derived(row.repoId !== null && !row.missing);
</script>

<div
  class="row wt"
  class:selected
  class:gone={row.missing}
  role="button"
  tabindex="0"
  aria-label="{row.label} ({row.folder})"
  title={row.root}
  onclick={onSelect}
  oncontextmenu={onContextMenu}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
>
  {#if row.missing}
    <svg class="i warn" viewBox="0 0 24 24" aria-hidden="true"
      ><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3" /><path d="M12 9v4" /><path d="M12 17h.01" /></svg
    >
  {:else}
    <svg class="i wt-ico" viewBox="0 0 24 24" aria-hidden="true"
      ><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" /><circle cx="9" cy="11" r="1.5" /><circle cx="9" cy="17" r="1.5" /><circle cx="15" cy="12" r="1.5" /><path d="M9 12.5v3" /><path d="M15 13.5c0 2-6 1-6 2" /></svg
    >
  {/if}
  <span class="lbl"><span class="name">{row.label}</span><span class="path">{row.folder}</span></span>
  <span class="meta">
    {#if row.missing}
      <span class="badge">folder missing</span>
    {:else}
      {#if row.added > 0}<span class="add">+{row.added}</span>{/if}
      {#if row.removed > 0}<span class="del">&minus;{row.removed}</span>{/if}
      {#if row.ahead > 0}<span title="{plural(row.ahead)} to push">&uarr;{row.ahead}</span>{/if}
      {#if row.behind > 0}<span title="{plural(row.behind)} to pull">&darr;{row.behind}</span>{/if}
      {#if row.checks === "running"}<span class="ci" title="Checks running"></span>{/if}
      {#if row.checks === "passed"}<span class="add" title="Checks passed">&#10003;</span>{/if}
      {#if row.checks === "failed"}<span class="del" title="Checks failed">&#10007;</span>{/if}
    {/if}
  </span>
  {#if features.terminals && canOpen}
    <button
      class="hov"
      data-no-drag
      aria-label="New terminal in {row.label}"
      title="New terminal in this worktree"
      onclick={(e) => {
        e.stopPropagation();
        onNewTerminal();
      }}
      onkeydown={(e) => e.stopPropagation()}
    >
      <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m4 17 6-6-6-6" /><path d="M12 19h8" /></svg>
    </button>
  {/if}
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 8px;
    border: 1px solid transparent;
    border-radius: 6px;
    min-height: 28px;
    box-sizing: border-box;
    cursor: pointer;
    -webkit-user-select: none;
    user-select: none;
  }
  .row:hover {
    background: var(--card-hover);
  }
  .row.selected {
    border-color: var(--wt);
    background: var(--wt-bg);
  }
  .row.gone {
    opacity: 0.6;
  }
  .row.gone .name {
    text-decoration: line-through;
  }
  .lbl {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .path {
    margin-left: 4px;
    color: var(--faint);
    font-size: 11px;
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
  }
  .meta {
    display: flex;
    gap: 6px;
    flex: none;
    align-items: center;
    color: var(--muted);
    font-size: 12px;
  }
  .add {
    color: var(--green);
  }
  .del {
    color: var(--red);
  }
  .ci {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    display: inline-block;
    background: var(--yellow);
    animation: pulse 1.4s ease-in-out infinite;
  }
  .badge {
    font-size: 10.5px;
    font-weight: 500;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--badge);
    color: var(--muted);
    border: 1px solid var(--border);
  }
  .wt-ico {
    color: var(--wt);
  }
  .warn {
    color: var(--yellow);
  }
  /* opacity, not display: the button stays reachable by keyboard and shows on focus */
  .hov {
    all: unset;
    box-sizing: border-box;
    flex: none;
    display: inline-flex;
    padding: 2px;
    border-radius: 4px;
    color: var(--muted);
    cursor: pointer;
    opacity: 0;
  }
  .row:hover .hov,
  .row:focus-within .hov {
    opacity: 1;
  }
  .hov:hover {
    background: var(--badge);
    color: var(--text);
  }
  .hov:focus-visible {
    outline: 2px solid var(--wt);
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
  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }
</style>
