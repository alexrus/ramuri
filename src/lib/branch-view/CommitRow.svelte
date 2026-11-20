<script lang="ts">
  import type { Snippet } from "svelte";
  import type { HistoryCommit } from "../generated/HistoryCommit";
  import { relativeTime } from "./history";

  let {
    commit,
    incoming = false,
    selected = false,
    compact = false,
    now,
    check,
    onSelect,
  }: {
    commit: HistoryCommit;
    incoming?: boolean;
    selected?: boolean;
    compact?: boolean;
    now: number;
    check?: Snippet<[string]>;
    onSelect: () => void;
  } = $props();
</script>

<div
  class="cm"
  class:incoming
  class:selected
  class:compact
  role="button"
  tabindex="0"
  onclick={onSelect}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), onSelect())}
>
  {#if check}
    {@render check(commit.sha)}
  {:else}
    <span class="dot none"></span>
  {/if}
  <span class="t" title={commit.subject}>{commit.subject}</span>
  {#if !compact}<span class="who">{commit.authorName}</span>{/if}
  <span class="when">{relativeTime(commit.authorTime, now)}</span>
  {#if !compact}<span class="h mono">{commit.sha.slice(0, 7)}</span>{/if}
</div>

<style>
  .cm { display: grid; grid-template-columns: 18px 1fr 130px 90px 70px; gap: 10px; align-items: center; height: 100%; padding: 0 8px; box-sizing: border-box; cursor: default; font-size: 13px; }
  .cm.compact { grid-template-columns: 18px 1fr 70px; }
  .cm:hover { background: var(--card-hover, rgba(128, 128, 128, 0.1)); }
  .cm.selected { background: var(--selected, rgba(128, 128, 128, 0.2)); }
  .t, .who, .when { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dot { width: 9px; height: 9px; border-radius: 50%; justify-self: center; background: var(--faint, #999); }
  .incoming .t, .incoming .who, .incoming .when { opacity: 0.6; }
  .who, .when { color: var(--muted, #777); font-size: 12px; }
  .h { color: var(--faint, #999); font-size: 11.5px; }
  .mono { font-family: ui-monospace, monospace; }
</style>
