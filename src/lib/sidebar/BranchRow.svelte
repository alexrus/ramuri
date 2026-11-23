<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ChecksState } from "../generated/ChecksState";
  import { features } from "../features";

  type Badge = "merging" | "detached";
  const BADGE_TEXT: Record<Badge, string> = {
    merging: "merging",
    detached: "detached",
  };

  let {
    label,
    title,
    variant = "list",
    indent = 0,
    selected = false,
    badges = [],
    isBase = false,
    added = 0,
    removed = 0,
    ahead = 0,
    behind = 0,
    checks = "none",
    iconTone = "none",
    onSelect,
    onOpen,
    onContextMenu,
    onPush,
    onPull,
    pullDisabled = null,
    stale = false,
    trailing,
  }: {
    label: string;
    title: string;
    variant?: "base" | "active" | "list";
    indent?: 0 | 1 | 2;
    selected?: boolean;
    badges?: Badge[];
    /** Base branch: shows a house icon instead of the branch icon. */
    isBase?: boolean;
    added?: number;
    removed?: number;
    ahead?: number;
    behind?: number;
    checks?: ChecksState;
    /** Branch icon colour; defaults to the checks state for list rows. */
    iconTone?: ChecksState | "none";
    onSelect: () => void;
    /** Hook for Task 9 (double click = switch). */
    onOpen?: () => void;
    /** Hook for Task 9 (context menu). */
    onContextMenu?: (e: MouseEvent) => void;
    /** When set, the ↑ counter is a button. */
    onPush?: () => void;
    /** When set, the ↓ counter is a button. */
    onPull?: () => void;
    /** When set, the ↓ button is disabled with this tooltip. */
    pullDisabled?: string | null;
    /** Last fetch failed: the counters may be out of date. */
    stale?: boolean;
    /** Hook for Task 9 (new-branch button on the active row). */
    trailing?: Snippet;
  } = $props();

  // The active row's icon is always blue; a tone class there would override it.
  const tone = $derived(variant === "active" ? "blue" : variant === "list" && iconTone === "none" ? checks : iconTone);
  const remoteInteractive = features.remote;
  const plural = (n: number) => `${n} commit${n === 1 ? "" : "s"}`;
</script>

<div
  class="row branch {variant}"
  class:selected
  class:indent={indent === 1}
  class:indent2={indent === 2}
  {title}
  role="button"
  tabindex="0"
  onclick={onSelect}
  ondblclick={onOpen}
  oncontextmenu={onContextMenu}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
>
  {#if isBase}
    <svg class="i b-ico {tone}" data-icon="base" viewBox="0 0 24 24" aria-hidden="true"
      ><path d="M3 10.5 12 3l9 7.5" /><path d="M5 9.5V21h14V9.5" /><path d="M10 21v-6h4v6" /></svg
    >
  {:else}
  <svg class="i b-ico {tone}" data-icon="branch" viewBox="0 0 24 24" aria-hidden="true"
    ><circle cx="6" cy="6" r="2.5" /><circle cx="6" cy="18" r="2.5" /><circle cx="18" cy="8" r="2.5" /><path d="M6 8.5v7" /><path d="M18 10.5c0 4-12 2-12 5" /></svg
  >
  {/if}
  <span class="lbl">{label}</span>
  {#each badges as b (b)}
    <span class="badge">{BADGE_TEXT[b]}</span>
  {/each}
  <span class="meta">
    {#if added > 0}<span class="add">+{added}</span>{/if}
    {#if removed > 0}<span class="del">&minus;{removed}</span>{/if}
    {#if ahead > 0}
      {#if onPush}
        <button
          class="ab"
          data-interactive={remoteInteractive}
          data-no-drag
          aria-label="Push {plural(ahead)}"
          title="Push {plural(ahead)}"
          onclick={(e) => {
            e.stopPropagation();
            onPush();
          }}
          ondblclick={(e) => e.stopPropagation()}
          onkeydown={(e) => e.stopPropagation()}>&uarr;{ahead}</button
        >
      {:else}<span class="ab" data-interactive={remoteInteractive}>&uarr;{ahead}</span>{/if}
    {/if}
    {#if behind > 0}
      {#if onPull}
        <button
          class="ab"
          data-interactive={remoteInteractive}
          data-no-drag
          aria-label="Pull {plural(behind)}"
          title={pullDisabled ?? `Pull ${plural(behind)}`}
          disabled={pullDisabled !== null}
          onclick={(e) => {
            e.stopPropagation();
            if (pullDisabled === null) onPull();
          }}
          ondblclick={(e) => e.stopPropagation()}
          onkeydown={(e) => e.stopPropagation()}>&darr;{behind}</button
        >
      {:else}<span class="ab" data-interactive={remoteInteractive}>&darr;{behind}</span>{/if}
    {/if}
    {#if stale}<span class="stale" title="Last fetch failed: values may be stale">&#9888;</span>{/if}
    {#if checks === "running"}<span class="ci yellow" title="Checks running"></span>{/if}
    {#if checks === "passed"}<span class="ci-ok" title="Checks passed">&#10003;</span>{/if}
    {#if checks === "failed"}<span class="ci-bad" title="Checks failed">&#10007;</span>{/if}
    {@render trailing?.()}
  </span>
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 8px;
    border-radius: 6px;
    min-height: 28px;
    box-sizing: border-box;
    cursor: pointer;
    user-select: none;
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
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meta {
    display: flex;
    gap: 6px;
    flex: none;
    flex-wrap: wrap;
    justify-content: flex-end;
    align-items: center;
    color: var(--muted);
    font-size: 12px;
  }
  .row.base {
    border: 1px solid var(--border);
    margin: 2px 0;
  }
  .row.active {
    border: 1px solid var(--blue);
    background: var(--blue-bg);
    margin: 2px 0;
    font-weight: 600;
    /* a long name keeps priority; the counters wrap to a second line */
    flex-wrap: wrap;
  }
  .row.active .lbl {
    flex: 1 1 auto;
    min-width: 0;
  }
  .row.active .meta {
    margin-left: auto;
  }
  .row.active.selected {
    box-shadow: inset 3px 0 0 var(--blue);
  }
  .indent {
    padding-left: 22px;
  }
  .indent2 {
    padding-left: 40px;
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
  .b-ico.blue {
    color: var(--blue);
  }
  .b-ico.passed {
    color: var(--green);
  }
  .b-ico.failed {
    color: var(--red);
  }
  .b-ico.running {
    color: var(--yellow);
    animation: pulse 1.4s ease-in-out infinite;
  }
  .b-ico.none {
    color: var(--faint);
  }
  .badge {
    font-size: 10.5px;
    font-weight: 500;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--badge);
    color: var(--muted);
    border: 1px solid var(--border);
    flex: none;
  }
  button.ab {
    all: unset;
    cursor: pointer;
    border-radius: 4px;
    padding: 0 2px;
  }
  button.ab:hover:not(:disabled) {
    background: var(--card-hover);
    color: var(--text);
  }
  button.ab:disabled {
    cursor: default;
    opacity: 0.5;
  }
  .stale {
    color: var(--yellow);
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
  }
  .ci.yellow {
    background: var(--yellow);
    animation: pulse 1.4s ease-in-out infinite;
  }
  .ci-ok {
    color: var(--green);
  }
  .ci-bad {
    color: var(--red);
  }
  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }
</style>
