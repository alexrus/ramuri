<script lang="ts">
  import type { ChecksState } from "../generated/ChecksState";

  let {
    prefix,
    count,
    collapsed,
    worst,
    onToggle,
  }: {
    prefix: string;
    count: number;
    collapsed: boolean;
    worst: ChecksState | null;
    onToggle: () => void;
  } = $props();
</script>

<div
  class="row folder"
  class:closed={collapsed}
  role="button"
  tabindex="0"
  aria-expanded={!collapsed}
  onclick={onToggle}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onToggle()}
>
  <span class="chev"><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m6 9 6 6 6-6" /></svg></span>
  <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
    ><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" /></svg
  >
  <span class="lbl">{prefix}</span>
  <span class="meta">{count}</span>
  {#if collapsed && worst}
    <span class="f-mark {worst}" title="Worst check in folder"></span>
  {/if}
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
    -webkit-user-select: none;
    user-select: none;
  }
  .row:hover {
    background: var(--card-hover);
  }
  .lbl {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    color: var(--muted);
    font-size: 12px;
  }
  .chev {
    color: var(--muted);
    display: inline-flex;
    transition: transform 0.15s;
  }
  .closed .chev {
    transform: rotate(-90deg);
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
  .f-mark {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    display: inline-block;
  }
  .f-mark.failed {
    background: var(--red);
  }
  .f-mark.running {
    background: var(--yellow);
  }
  .f-mark.passed {
    background: var(--green);
  }
</style>
