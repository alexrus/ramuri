<script lang="ts">
  import type { AgentInfo } from "../generated/AgentInfo";
  import { rowParts } from "../agents/logic";

  let {
    agent,
    worktreeName,
    selected = false,
    showCacheTimer,
    now,
    onSelect,
  }: {
    agent: AgentInfo;
    worktreeName: string | null;
    selected?: boolean;
    showCacheTimer: boolean;
    now: Date;
    onSelect: () => void;
  } = $props();

  const p = $derived(rowParts(agent, worktreeName, now));
  const rowClass = $derived(
    { needsYou: "wait", mayNeedYou: "hint", working: "work", done: "done" }[p.status],
  );
  const TAG = {
    needsYou: ["tag-wait", "needs you"],
    mayNeedYou: ["tag-hint", "may need you"],
    working: ["tag-work", "working"],
    done: ["tag-done", "done"],
  } as const;
  const tag = $derived(TAG[p.status]);
  const cache = $derived(showCacheTimer ? p.cache : null);
  const lanes = $derived(p.lanes.main || p.lanes.subs > 0);
</script>

<!-- No buttons on purpose: a row only selects. -->
<div
  class="row ag {rowClass}"
  class:selected
  role="treeitem"
  aria-selected={selected}
  tabindex="0"
  title={agent.title}
  onclick={onSelect}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
>
  <span class="ic">
    <!-- Claude for every agent until AgentInfo carries a provider. -->
    <svg class="logo" data-icon="claude" viewBox="0 0 24 24" aria-hidden="true">
      {#each [0, 30, 60, 90, 120, 150] as a (a)}
        <line x1="12" y1="3" x2="12" y2="21" transform="rotate({a} 12 12)" />
      {/each}
    </svg>
    {#if p.status === "needsYou"}<span class="bang" aria-label="needs your attention">!</span>{/if}
  </span>
  <div class="l1">
    <span class="lbl">{agent.title}</span>
    <span class="tag {tag[0]}">{tag[1]}</span>
  </div>
  <div class="l2">
    {#if p.model}<span class="model">{p.model}</span>{/if}
    {#if p.where}
      {#if p.model}<span class="dot"></span>{/if}
      <span class="where">{p.where}</span>
    {/if}
    {#if p.context}
      {#if p.model || p.where}<span class="dot"></span>{/if}
      <span class="ctx {p.context.level}" title="context used">{p.context.percent}%</span>
    {/if}
    {#if cache !== null}
      {#if p.model || p.where || p.context}<span class="dot"></span>{/if}
      <span class="cache" class:low={cache === "<1m"} class:cold={cache === "cold"} title="prompt cache"
        ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.07-2.14-.22-4.05 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.15.43-2.29 1-3a2.5 2.5 0 0 0 2.5 2.5z" /></svg
        >{cache}</span
      >
    {/if}
  </div>
  {#if lanes}
    <div class="lanes" aria-hidden="true">
      {#if p.lanes.main}<div class="lane"></div>{/if}
      {#each { length: p.lanes.subs } as _, i (i)}<div class="lane sub"></div>{/each}
    </div>
  {/if}
</div>

<style>
  .row {
    display: grid;
    grid-template-columns: 18px minmax(0, 1fr);
    gap: 2px 8px;
    padding: 5px 8px 6px calc(8px + var(--card-inset, 0px));
    border-radius: 6px;
    cursor: pointer;
    font-size: 12.5px;
  }
  .row:hover {
    background: var(--card-hover);
  }
  .row.selected {
    background: var(--selected);
  }
  /* needs you wins over selection: keep the orange, mark selection with a ring */
  .row.wait {
    background: var(--orange-bg);
  }
  .row.wait.selected {
    box-shadow: inset 0 0 0 1.5px var(--blue);
  }
  .ic {
    grid-row: span 2;
    position: relative;
    width: 16px;
    height: 16px;
    margin-top: 2px;
  }
  .logo {
    display: block;
    width: 16px;
    height: 16px;
    stroke: var(--claude, #d97757);
    stroke-width: 2.6;
    stroke-linecap: round;
  }
  .bang {
    position: absolute;
    right: -6px;
    bottom: -6px;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 1.5px solid var(--orange-bg);
    background: var(--orange);
    color: #fff;
    font-size: 9px;
    font-weight: 800;
    line-height: 12px;
    text-align: center;
  }
  .l1 {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .lbl {
    flex: 1;
    min-width: 0;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .done .lbl {
    color: var(--muted);
  }
  .wait .lbl {
    font-weight: 650;
  }
  .tag {
    flex: none;
    font-size: 10.5px;
    font-weight: 600;
    padding: 0 6px;
    border-radius: 9px;
    white-space: nowrap;
  }
  .tag-work {
    background: var(--blue-bg);
    color: var(--blue);
  }
  .tag-hint {
    background: var(--orange-bg);
    color: color-mix(in srgb, var(--orange) 75%, var(--muted));
  }
  .tag-wait {
    background: var(--orange);
    color: #fff;
  }
  .tag-done {
    color: var(--green);
    padding: 0;
  }
  .l2 {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
    font-size: 11px;
    color: var(--muted);
    white-space: nowrap;
  }
  .model,
  .ctx,
  .cache {
    flex: none;
  }
  .where {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dot {
    flex: none;
    width: 3px;
    height: 3px;
    border-radius: 50%;
    background: var(--faint);
  }
  .ctx.warn {
    color: var(--orange);
  }
  .ctx.high {
    color: var(--red);
  }
  .cache {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--orange);
  }
  .cache.low {
    color: var(--red);
  }
  .cache.cold {
    color: var(--faint);
  }
  .i {
    width: 11px;
    height: 11px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .lanes {
    grid-column: 2;
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin-top: 4px;
  }
  .lane {
    position: relative;
    height: 2px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--muted) 14%, transparent);
    overflow: hidden;
  }
  .lane.sub {
    height: 1.5px;
  }
  .lane::after {
    content: "";
    position: absolute;
    inset: 0;
    width: 40%;
    border-radius: inherit;
    background: linear-gradient(90deg, transparent, var(--blue), transparent);
    animation: lane-slide 1.6s ease-in-out infinite;
  }
  .lane.sub::after {
    background: linear-gradient(90deg, transparent, color-mix(in srgb, var(--blue) 55%, transparent), transparent);
  }
  .lane:nth-child(2)::after {
    animation-delay: 0.35s;
  }
  .lane:nth-child(3)::after {
    animation-delay: 0.7s;
  }
  .lane:nth-child(4)::after {
    animation-delay: 1.05s;
  }
  @keyframes lane-slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(250%);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .lane::after {
      animation: none;
      width: 100%;
      opacity: 0.5;
    }
  }
</style>
